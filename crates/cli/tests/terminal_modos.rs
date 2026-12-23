//! Lo que la terminal promete en cada modo: que no calle lo que calculó, que
//! mire el repositorio de la configuración y que rechace lo que no lee.

use std::path::Path;
use std::process::Command;

mod common;
use common::*;

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(["-c", "user.email=dev@example.com", "-c", "user.name=dev"])
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git runs");
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

/// `n` cadenas de cinco funciones que no se llaman entre sí.
fn cadenas(n: usize) -> String {
    let mut s = String::new();
    for c in 0..n {
        for i in 0..4 {
            s.push_str(&format!("def c{c}_{i}():\n    return c{c}_{}()\n\n", i + 1));
        }
        s.push_str(&format!("def c{c}_4():\n    return {c}\n\n"));
    }
    s
}

#[test]
fn islands_dice_donde_cortar() {
    let dir = Dir(fixture("islas"));
    write(&dir.0, "mcview.toml", "language = \"python\"\n");
    write(&dir.0, "app/varias.py", &cadenas(4));
    let (code, out, err) = run(&dir.0, &["--islands"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("SPLIT along the islands (4)"), "{out}");
    let corte = out.split("Where to cut app/varias.py").nth(1).unwrap_or_else(|| panic!("{out}"));
    assert!(corte.contains("[ 5] c0_0, c0_1, c0_2, c0_3, c0_4"), "{out}");
}

/// Un repositorio con el proyecto en `sub/`, tres archivos y un commit que
/// cambia dos de ellos juntos.
fn repo_con_historia(dir: &Path) {
    git(dir, &["init", "-q"]);
    write(dir, ".gitignore", ".mcview/\n");
    write(dir, "mcview.toml", "[project]\nname = \"p\"\nroot = \"sub\"\n");
    for m in ["uno", "dos", "tres"] {
        write(dir, &format!("sub/{m}.py"), &format!("def {m}_a():\n    return 1\n"));
        git(dir, &["add", "."]);
        git(dir, &["commit", "-qm", m]);
    }
    for m in ["uno", "dos"] {
        write(dir, &format!("sub/{m}.py"), &format!("def {m}_a():\n    return {m}_b()\n\ndef {m}_b():\n    return 1\n"));
    }
    git(dir, &["commit", "-qam", "juntos"]);
}

#[test]
fn diff_y_views_miran_el_repositorio_de_la_configuracion() {
    let base = Dir(fixture("repo-config"));
    let (repo, fuera) = (base.0.join("repo"), base.0.join("fuera"));
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::create_dir_all(&fuera).unwrap();
    repo_con_historia(&repo);
    let dentro_diff = json(&repo, &["--diff", "HEAD~1"]);
    assert_eq!(dentro_diff["net_total"], 2, "{dentro_diff}");
    let dentro_views = json(&repo, &["--views"]);
    assert!(dentro_views["nnz"]["evolutiva"].as_u64() > Some(0), "{dentro_views}");

    let cfg = "../repo/mcview.toml";
    let sin_repo = |args: &[&str]| run(&fuera, &[&["--config", cfg], args].concat());
    let (code, _, err) = sin_repo(&["--diff", "HEAD~1"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(json(&fuera, &["--config", cfg, "--diff", "HEAD~1"]), dentro_diff);
    assert_eq!(json(&fuera, &["--config", cfg, "--views"]), dentro_views);

    // Desde otro repositorio tampoco se mira el de quien escribe la orden.
    git(&fuera, &["init", "-q"]);
    assert_eq!(json(&fuera, &["--config", cfg, "--diff", "HEAD~1"]), dentro_diff);
    assert_eq!(json(&fuera, &["--config", cfg, "--views"]), dentro_views);
}

#[test]
fn sin_repositorio_se_nombra_el_directorio_de_la_configuracion() {
    let dir = Dir(fixture("sin-repo"));
    write(&dir.0, "mcview.toml", "language = \"python\"\n");
    write(&dir.0, "a.py", "def a():\n    return 1\n");
    for args in [&["--diff", "HEAD"][..], &["--views"]] {
        let (code, _, err) = run(&dir.0, args);
        assert_eq!(code, 1, "{args:?}: {err}");
        assert!(err.contains("not inside a git repository"), "{args:?}: {err}");
        assert!(err.contains("sin-repo"), "{args:?}: {err}");
    }
}

#[test]
fn check_dead_ensena_la_evidencia_de_cada_veredicto() {
    let dir = Dir(fixture("evidencia"));
    write(&dir.0, "a.py", "def viva():\n    pass\n\ndef muerta():\n    pass\n\nviva()\n");
    write(&dir.0, "b.py", "s = \"en_texto\"\n");
    write(&dir.0, "leeme.md", "habla de citada\n");
    let (code, out, err) = run(
        &dir.0,
        &["--check-dead", "--root", ".", "--symbols", "viva,en_texto,citada,muerta"],
    );
    assert_eq!(code, 0, "{err}");
    let evidencia: Vec<&str> =
        out.lines().filter_map(|l| l.trim().strip_prefix("↳ ")).collect();
    assert_eq!(evidencia, ["./a.py:7", "./b.py:1", "./leeme.md:1"], "{out}");
}

#[test]
fn check_dead_git_da_el_primer_commit_del_repositorio_de_root() {
    let base = Dir(fixture("nacio"));
    let (repo, fuera) = (base.0.join("repo"), base.0.join("fuera"));
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::create_dir_all(&fuera).unwrap();
    git(&repo, &["init", "-q"]);
    write(&repo, "src/a.py", "def muerta():\n    pass\n");
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "nace"]);
    write(&repo, "src/a.py", "def muerta():\n    pass\n\n# muerta otra vez\n");
    git(&repo, &["commit", "-qam", "la nombra de nuevo"]);

    let v = json(&fuera, &["--check-dead", "--root", "../repo/src", "--symbols", "muerta,jamas", "--git"]);
    let nacio = |i: usize| v["symbols"][i]["nacio_en"].as_str().unwrap().to_owned();
    assert_eq!(v["symbols"][1]["name"], "muerta", "{v}");
    assert!(nacio(1).ends_with(" nace"), "{v}");
    assert_eq!(nacio(0), "", "{v}");

    // Sin repositorio se dice, y la verificación sigue.
    write(&fuera, "a.py", "def muerta():\n    pass\n");
    let (code, _, err) =
        run(&fuera, &["--check-dead", "--root", ".", "--symbols", "muerta", "--git"]);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("not inside a git repository"), "{err}");
}

#[test]
fn check_dead_git_fecha_cada_simbolo_en_el_texto() {
    let dir = Dir(fixture("fecha"));
    write(&dir.0, "a.py", "def muerta():\n    pass\n");
    git(&dir.0, &["init", "-q"]);
    git(&dir.0, &["add", "."]);
    let out = Command::new("git")
        .args(["-c", "user.email=dev@example.com", "-c", "user.name=dev", "commit", "-qm", "nace"])
        .env("GIT_COMMITTER_DATE", "2020-02-03T12:00:00Z")
        .current_dir(&dir.0)
        .output()
        .unwrap();
    assert!(out.status.success());
    let (code, out, err) =
        run(&dir.0, &["--check-dead", "--root", ".", "--symbols", "muerta,jamas", "--git"]);
    assert_eq!(code, 0, "{err}");
    let fechas: Vec<&str> =
        out.lines().map(str::trim).filter(|l| l.starts_with("born")).collect();
    assert_eq!(fechas.len(), 2, "{out}");
    assert_eq!(fechas[0], "born: no commit names it", "{out}");
    assert!(fechas[1].starts_with("born 2020-02-03 in "), "{out}");
    assert!(fechas[1].ends_with(" nace"), "{out}");
}

#[test]
fn la_vista_evolutiva_cuenta_los_archivos_de_cualquier_lenguaje() {
    let dir = Dir(fixture("evolutiva"));
    git(&dir.0, &["init", "-q"]);
    write(&dir.0, "mcview.toml", "[project]\nname = \"p\"\nlanguage = \"rust\"\n");
    // Juntos en un commit que además toca un archivo fuera del índice.
    write(&dir.0, "leeme.md", "hola\n");
    write(&dir.0, "src/uno.rs", "pub fn uno() -> i32 {\n    uno_b()\n}\n\nfn uno_b() -> i32 {\n    1\n}\n");
    write(&dir.0, "src/dos.rs", "pub fn dos() -> i32 {\n    dos_b()\n}\n\nfn dos_b() -> i32 {\n    2\n}\n");
    git(&dir.0, &["add", "."]);
    git(&dir.0, &["commit", "-qm", "juntos"]);
    let v = json(&dir.0, &["--views"]);
    // Quedan tres de los cuatro: el de más grado se quita como hub. El que
    // está solo en su archivo coincide con los dos del otro, en ambos sentidos.
    assert_eq!(v["symbols"], 3, "{v}");
    assert_eq!(v["nnz"]["evolutiva"], 4, "{v}");
}

fn proyecto_sin_camino(dir: &Path) {
    write(dir, "mcview.toml", "language = \"python\"\n");
    write(dir, "a.py", "def entrada():\n    return medio()\n\ndef medio():\n    return 1\n\ndef suelta():\n    return 2\n");
}

#[test]
fn un_objetivo_que_no_resuelve_sale_2_por_stderr() {
    let dir = Dir(fixture("no-resuelve"));
    proyecto_sin_camino(&dir.0);
    for args in [
        &["--duplicates", "nada"][..],
        &["--propose", "nada", "entrada"],
        &["--propose", "entrada", "nada"],
        &["--sequence", "nada"],
        &["--sequence", "nada", "--all"],
        &["--sequence", "nada", "--html"],
        &["--sequence", "nada", "--mermaid"],
        &["--sequence", "entrada", "--to", "nada"],
        &["--sequence", "principal▸nada"],
        &["--sequence", "principal▸nada", "--all"],
        &["--sequence", "principal▸entrada", "--to", "principal▸nada"],
        &["--sequence", "principal▸entrada", "--to", "principal▸nada", "--decisions"],
    ] {
        let (code, out, err) = run(&dir.0, args);
        assert_eq!(code, 2, "{args:?}: {out}{err}");
        assert_eq!(out, "", "{args:?}");
        assert!(err.contains("did not resolve: nada"), "{args:?}: {err}");
    }
}

#[test]
fn con_json_un_objetivo_que_no_resuelve_conserva_la_forma_y_sale_2() {
    let dir = Dir(fixture("no-resuelve-json"));
    proyecto_sin_camino(&dir.0);
    for (args, claves) in [
        (&["--propose", "nada", "entrada", "--json"][..], &["error"][..]),
        (&["--sequence", "nada", "--json"], &["error"]),
        (&["--sequence", "nada", "--all", "--json"], &["error"]),
        (
            &["--sequence", "principal▸entrada", "--to", "principal▸nada", "--decisions", "--json"],
            &["error"],
        ),
    ] {
        let (code, out, err) = run(&dir.0, args);
        assert_eq!(code, 2, "{args:?}: {out}{err}");
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["error"], "did not resolve: nada", "{args:?}");
        let mut tiene: Vec<&String> = v.as_object().unwrap().keys().collect();
        tiene.sort();
        assert_eq!(tiene, claves, "{args:?}");
    }
}

#[test]
fn dos_extremos_que_resuelven_sin_camino_siguen_siendo_una_respuesta() {
    let dir = Dir(fixture("sin-camino"));
    proyecto_sin_camino(&dir.0);
    for args in [
        &["--propose", "entrada", "suelta"][..],
        &["--sequence", "entrada", "--to", "suelta"],
        &["--sequence", "principal▸entrada", "--to", "principal▸suelta"],
        &["--sequence", "principal▸entrada", "--to", "principal▸suelta", "--decisions"],
    ] {
        for json in [&[][..], &["--json"]] {
            let args = [args, json].concat();
            let (code, out, err) = run(&dir.0, &args);
            assert_eq!(code, 0, "{args:?}: {out}{err}");
            assert_ne!(out, "", "{args:?}");
        }
    }
}

#[test]
fn solo_el_resumen_paga_los_duplicados() {
    let dir = Dir(fixture("duplicados"));
    proyecto_sin_camino(&dir.0);
    let calcula = |args: &[&str]| {
        let out = Command::new(bin())
            .args(args)
            .env("MCVIEW_TIMINGS", "1")
            .env("MCVIEW_EXTRACT_NO_CACHE", "1")
            .current_dir(&dir.0)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stderr).contains("mcview_timing duplicates")
    };
    assert!(calcula(&[]), "el resumen sí los pide");
    for modo in [
        &["--no-duplicates"][..],
        &["--status", "DEAD_CANDIDATE"],
        &["--risk"],
        &["--islands"],
        &["--locks"],
        &["--atlas"],
        &["--reach"],
    ] {
        assert!(!calcula(modo), "{modo:?}");
    }
}

#[test]
fn un_modificador_que_el_modo_no_lee_es_error_de_uso() {
    let dir = Dir(fixture("modificadores"));
    proyecto_sin_camino(&dir.0);
    for (args, flag) in [
        (&["--workshop"][..], "--workshop"),
        (&["--from", "x"], "--from"),
        (&["--atlas", "--workshop", "--from", "x"], "--from"),
        (&["--atlas", "--html"], "--html"),
        (&["--sequence", "entrada", "--all", "--to", "medio"], "--to"),
        (&["--sequence", "entrada", "--weak"], "--weak"),
        (&["--sequence", "entrada", "--full"], "--full"),
        (&["--sequence", "entrada", "--all", "--html"], "--html"),
        (&["--sequence", "entrada", "--json", "--mermaid"], "--mermaid"),
        (&["--sequence", "entrada", "--no-collapse"], "--no-collapse"),
        (&["--orient", "entrada", "--cross"], "--cross"),
        (&["--orient", "entrada", "--html"], "--html"),
        (&["--orient", "entrada", "--mermaid", "map"], "--mermaid"),
        (&["--orient", "entrada", "--flow", "--html", "--json"], "--json"),
        (&["--orient", "entrada", "--depth", "4"], "--depth"),
        (&["--map", "--flow"], "--flow"),
        (&["--map", "--runtime"], "--runtime"),
        (&["--map", "--limit", "3"], "--limit"),
        (&["--map", "--no-duplicates"], "--no-duplicates"),
        (&["--risk", "--limit", "3"], "--limit"),
        (&["--diff", "HEAD", "--limit", "2"], "--limit"),
        (&["--locks", "--weights", "1,1,1"], "--weights"),
        (&["--k", "--inflation", "2"], "--inflation"),
        (&["--map", "--fan-in", "2"], "--fan-in"),
        (&["--map", "--lang", "python"], "--lang"),
        (&["--map", "--png", "x.png"], "--png"),
        (&["--map", "--force"], "--force"),
        (&["--map", "--procedencia"], "--procedencia"),
        (&["--map", "--root", "."], "--root"),
        (&["--reindex", "--json"], "--json"),
        (&["--version", "--json"], "--json"),
        (&["--check-dead", "--root", ".", "--config", "mcview.toml"], "--config"),
        (&["--mcp", "--config", "mcview.toml"], "--config"),
        (&["--mcp", "--project", "x"], "--project"),
        (&["--map", "--config", "mcview.toml", "--project", "x"], "--project"),
    ] {
        let (code, out, err) = run(&dir.0, args);
        assert_eq!(code, 2, "{args:?}: {out}{err}");
        assert_eq!(out, "", "{args:?}");
        assert!(
            err.starts_with(&format!("mcview: {flag} has no effect in this command")),
            "{args:?}: {err}"
        );
    }
    let (_, _, err) = run(&dir.0, &["--config", "mcview.toml", "--mcp"]);
    assert!(err.contains("with --mcp each call picks its own with projectPath"), "{err}");
}

#[test]
fn los_modificadores_que_el_modo_lee_pasan() {
    let dir = Dir(fixture("modificadores-ok"));
    proyecto_sin_camino(&dir.0);
    write(&dir.0, "mcview.toml", "[surfaces]\npuerta = \"entrada\"\n");
    for args in [
        &["--config", "mcview.toml", "--json", "--no-duplicates"][..],
        &["--duplicates", "--all", "--json"],
        &["--orient", "entrada", "--no-twins", "--flow", "--cross", "--html"],
        &["--orient", "entrada", "--flow", "--mermaid", "map"],
        &["--sequence", "entrada", "--all", "--weak", "--full", "--depth", "2", "--runtime", "--json"],
        &["--sequence", "entrada", "--to", "medio", "--html"],
        &["--sequence", "principal▸entrada", "--to", "principal▸medio", "--decisions", "--no-collapse", "--html"],
        &["--status", "DEAD_CANDIDATE", "--limit", "1", "--json"],
        &["--risk", "--limit", "1", "--json"],
        &["--reach", "--limit", "1"],
        &["--bridges", "--html"],
        &["--blueprint", "--runtime", "--json"],
        &["--atlas", "--from", "puerta", "--json"],
        &["--atlas", "--workshop"],
        &["--modules", "--inflation", "1.5"],
        &["--check-dead", "--root", ".", "--symbols", "medio", "--git", "--json"],
    ] {
        let (code, _, err) = run(&dir.0, args);
        assert_eq!(code, 0, "{args:?}: {err}");
    }
}

#[test]
fn un_limite_negativo_es_error_de_uso() {
    let dir = Dir(fixture("limite"));
    proyecto_sin_camino(&dir.0);
    for modo in [&["--risk", "--json"][..], &["--status", "DEAD_CANDIDATE"], &["--reach"]] {
        let (code, out, err) = run(&dir.0, &[modo, &["--limit", "-1"]].concat());
        assert_eq!(code, 2, "{modo:?}: {out}");
        assert!(err.contains("--limit needs an integer, 0 or more"), "{modo:?}: {err}");
    }
    assert_eq!(run(&dir.0, &["--status", "DEAD_CANDIDATE", "--limit", "0"]).0, 0);
}

#[test]
fn con_seams_declarado_se_ve_la_costura_y_no_se_culpa_a_la_declaracion() {
    let dir = Dir(fixture("costuras"));
    write(&dir.0, "a.py", "def tool(name):\n    pass\n\n@tool(name=\"buscar\")\ndef buscar():\n    pass\n");
    let sin = "[project]\nname = \"p\"\n";
    let con = format!("{sin}\n[seams]\nexports_tool = [\"tool\"]\n");
    let aviso = "this version does not detect seam literals yet";
    let culpa = ["is [seams] declared?", "is undeclared on one side", "nothing declared to detect"];
    // `--bridges` no lista costuras: con un solo proyecto no hay con quién unir.
    for (modo, dice, dato) in [
        ("--seams", "1×  buscar", "\"buscar\""),
        ("--reach", "1 exported literals", "\"buscar\""),
        ("--bridges", "p is the only project here", "[]"),
    ] {
        write(&dir.0, "mcview.toml", &con);
        let (code, out, err) = run(&dir.0, &[modo]);
        assert_eq!(code, 0, "{modo}: {err}");
        assert!(!out.contains(aviso) && out.contains(dice), "{modo}: {out}");
        assert!(!culpa.iter().any(|c| out.contains(c)), "{modo}: {out}");
        let (code, out, err) = run(&dir.0, &[modo, "--json"]);
        assert_eq!(code, 0, "{modo}: {err}");
        serde_json::from_str::<serde_json::Value>(&out).unwrap_or_else(|e| panic!("{modo}: {e}"));
        assert!(!err.contains(aviso) && out.contains(dato), "{modo}: {out}{err}");

        write(&dir.0, "mcview.toml", sin);
        let (_, out, err) = run(&dir.0, &[modo]);
        assert!(!(out + &err).contains(aviso), "{modo}");
    }
}
