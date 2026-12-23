//! Candados de T-ONB-03: `--init` en una carpeta sin código, en una
//! subcarpeta y `.mcview/` fuera de git, más `--map` con 0 archivos.
//! Helpers solo de `tests/common/` (candado `helpers_de_test_solo_en_common`).

mod common;
use common::*;
use std::fs;
use std::path::{Path, PathBuf};

fn slash(p: &Path) -> String {
    p.display()
        .to_string()
        .trim_start_matches(r"\\?\")
        .replace('\\', "/")
}

/// Raíz git simulada: una carpeta `.git/` basta (sin invocar a git).
fn repo_git(tag: &str) -> PathBuf {
    let root = fixture(tag);
    fs::create_dir_all(root.join(".git")).unwrap();
    root
}

#[test]
fn init_sin_archivos_no_escribe_nada_dice_lenguajes_y_sale_1() {
    let dir = fixture("onb03-vacia");
    write(&dir, "README.md", "# nada que medir\n");

    let (code, out, err) = run(&dir, &["--init"]);
    assert_eq!(code, 1, "--init sin código sale 1: {out} {err}");
    assert!(
        !dir.join("mcview.toml").exists(),
        "sin código no se escribe mcview.toml"
    );
    let todo = format!("{out}{err}");
    for lenguaje in ["Python", "TypeScript", "Rust", "Go", ".py", ".rs", ".go"] {
        assert!(todo.contains(lenguaje), "el aviso nombra {lenguaje}: {todo}");
    }

    // Con --json la forma se conserva: sale 0 y el mismo JSON de siempre.
    let (code, out, _err) = run(&dir, &["--init", "--json"]);
    assert_eq!(code, 0, "--init --json conserva su salida: {out}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("json válido");
    assert_eq!(v["language"], "python", "json language: {v}");
    assert_eq!(v["n_py"], 0, "json n_py: {v}");
    assert_eq!(v["n_ts"], 0, "json n_ts: {v}");
    assert_eq!(v["n_rs"], 0, "json n_rs: {v}");
    assert_eq!(v["n_go"], 0, "json n_go: {v}");
    assert!(
        !dir.join("mcview.toml").exists(),
        "--json tampoco escribe el toml"
    );
}

#[test]
fn init_en_subcarpeta_escribe_donde_se_pidio_y_avisa_la_raiz() {
    // (a) Arriba hay mcview.toml y manifiesto, en la raíz git.
    let root = repo_git("onb03-repo-toml");
    write(&root, "mcview.toml", "[project]\nname = \"repo\"\n");
    let sub = root.join("packages/uno");
    write(&sub, "a.py", "X = 1\n");
    write(&sub, "b.py", "Y = 2\n");

    let (code, out, err) = run(&sub, &["--init"]);
    assert_eq!(code, 0, "--init en subcarpeta escribe y sale 0: {out} {err}");
    assert!(
        sub.join("mcview.toml").exists(),
        "escribió donde se pidió"
    );
    let raiz = slash(&fs::canonicalize(&root).unwrap());
    let salida = slash(Path::new(&out));
    assert!(
        salida.contains(&raiz),
        "el aviso nombra la raíz git {raiz}: {out}"
    );
    assert!(
        out.contains("mcview.toml already exists above you"),
        "el aviso nombra lo que ya hay arriba: {out}"
    );
    assert!(
        out.contains("mcview --init --force"),
        "con mcview.toml arriba, configurar la raíz pide --force: {out}"
    );

    // (b) Arriba solo hay un manifiesto (sin mcview.toml): también avisa,
    // y el comando para configurar la raíz no lleva --force.
    let root = repo_git("onb03-repo-manifiesto");
    write(&root, "package.json", "{\"name\": \"repo\"}\n");
    let sub = root.join("packages/dos");
    write(&sub, "a.py", "X = 1\n");
    write(&sub, "b.py", "Y = 2\n");

    let (code, out, err) = run(&sub, &["--init"]);
    assert_eq!(code, 0, "--init en subcarpeta sale 0: {out} {err}");
    assert!(sub.join("mcview.toml").exists(), "escribió donde se pidió");
    assert!(
        out.contains("package.json"),
        "el aviso nombra el manifiesto de arriba: {out}"
    );
    assert!(
        out.contains(&format!("cd {} && mcview --init", slash(&fs::canonicalize(&root).unwrap()).replace('\\', "/"))),
        "el aviso da el comando para configurar la raíz: {out}"
    );

    // (c) En la raíz misma no hay aviso de subcarpeta.
    let root = repo_git("onb03-raiz");
    write(&root, "a.py", "X = 1\n");
    write(&root, "b.py", "Y = 2\n");
    let (code, out, err) = run(&root, &["--init"]);
    assert_eq!(code, 0, "--init en la raíz sale 0: {out} {err}");
    assert!(
        !out.contains("subdirectory of the git repository"),
        "en la raíz no se avisa de subcarpeta: {out}"
    );
}

#[test]
fn mcview_gitignore_se_crea_no_toca_el_del_usuario_y_no_invalida_la_cache() {
    let dir = fixture("onb03-cache");
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"mini\"\nlanguage = \"python\"\n\n\
         [roots]\ndirs = [\"a.py\"]\nproduct_dirs = [\"a.py\"]\n",
    );
    write(
        &dir,
        "a.py",
        "def main():\n    pass\n\nif __name__ == '__main__':\n    main()\n",
    );
    write(&dir, ".gitignore", "user-content\n");

    let (code, out, err) = run(&dir, &["--map", "--json"]);
    assert_eq!(code, 0, "la corrida sale 0: {out} {err}");
    let gitignore = dir.join(".mcview/.gitignore");
    assert!(gitignore.is_file(), "al crear .mcview/ va su .gitignore");
    assert_eq!(
        fs::read_to_string(&gitignore).unwrap().trim(),
        "*",
        ".mcview/.gitignore contiene *"
    );
    assert_eq!(
        fs::read_to_string(dir.join(".gitignore")).unwrap(),
        "user-content\n",
        "el .gitignore del usuario no se toca"
    );

    // Candado: `.mcview/.gitignore` no cuenta como caché ni la invalida:
    // la segunda corrida responde igual y la huella queda intacta.
    #[cfg(unix)]
    let meta_antes = fs::read(dir.join(".mcview/tree.meta")).unwrap();
    let (code, out2, err) = run(&dir, &["--map", "--json"]);
    assert_eq!(code, 0, "la segunda corrida sale 0: {out2} {err}");
    assert_eq!(out2, out, "la segunda corrida responde igual");
    #[cfg(unix)]
    assert_eq!(
        fs::read(dir.join(".mcview/tree.meta")).unwrap(),
        meta_antes,
        "la huella no cambió con .mcview/.gitignore presente"
    );

    // Un `.mcview/.gitignore` ya presente (del usuario) no se pisa.
    let dir = fixture("onb03-cache-propio");
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"mini\"\nlanguage = \"python\"\n\n\
         [roots]\ndirs = [\"a.py\"]\nproduct_dirs = [\"a.py\"]\n",
    );
    write(&dir, "a.py", "X = 1\n");
    write(&dir, ".mcview/.gitignore", "custom\n");
    let (code, _out, err) = run(&dir, &["--map", "--json"]);
    assert_eq!(code, 0, "la corrida sale 0: {err}");
    assert_eq!(
        fs::read_to_string(dir.join(".mcview/.gitignore")).unwrap(),
        "custom\n",
        "un .gitignore de .mcview/ ya presente no se reescribe"
    );
}

#[test]
fn map_con_cero_archivos_lo_dice_en_una_frase_y_sin_none() {
    let dir = fixture("onb03-map0");
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"vacia\"\nlanguage = \"python\"\n",
    );

    let (code, out, err) = run(&dir, &["--map"]);
    assert_eq!(code, 0, "--map sale 0: {out} {err}");
    assert!(
        out.contains("no files were measured"),
        "lo dice en una frase: {out}"
    );
    assert!(
        !out.contains("None files concentrate"),
        "sin la línea «None files concentrate»: {out}"
    );
    assert!(!out.contains("None"), "sin «None» en ninguna parte: {out}");
}

#[test]
fn agent_hooks_ya_no_dice_que_git_ignora_mcview() {
    let doc = fs::read_to_string(repo_root().join("docs/agent-hooks.md"))
        .expect("docs/agent-hooks.md se lee");
    assert!(
        !doc.contains("`.mcview/` is ignored by git"),
        "agent-hooks.md ya no afirma que git ignora .mcview/"
    );
    assert!(
        doc.contains(".mcview/.gitignore"),
        "agent-hooks.md explica el .gitignore dentro de .mcview/: {doc}"
    );
}
