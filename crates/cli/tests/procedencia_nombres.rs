//! `--procedencia` finds the history of a name with punctuation in it.

mod common;
use common::*;

#[test]
fn a_name_with_punctuation_has_its_history() {
    let d = fixture("procedencia-nombres");
    let save = |msg: &str| {
        git_en(&d.0, &["add", "-A"]);
        git_en(&d.0, &["-c", "user.name=dev", "-c", "user.email=dev@example.com", "commit", "-q", "-m", msg]);
    };
    write(&d.0, "mcview.toml", "[project]\nname = \"t\"\nroot = \".\"\nlanguage = \"typescript\"\n");
    write(&d.0, "a.ts", "const {'x.-lijar': y} = () => 1;\n");
    git_en(&d.0, &["init", "-q"]);
    save("uno");
    let first = git_en(&d.0, &["rev-parse", "HEAD"]);
    write(&d.0, "nota.txt", &format!("{first}\n"));
    save("dos");
    let (code, out, err) = run(&d.0, &["--status", "DEAD_CANDIDATE", "--procedencia", "--json"]);
    assert_eq!(code, 0, "{err}");
    let answer: serde_json::Value = serde_json::from_str(&out).unwrap();
    let history = &answer[0]["procedencia"];
    assert_eq!(history["clase"], "nació sin uso", "{answer:#}");
    assert_eq!(history["asunto"], "uno", "{answer:#}");
}
