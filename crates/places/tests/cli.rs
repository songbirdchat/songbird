use std::{path::Path, process::Command};
const HEADER: &str = r#"{"type":"NominatimDumpFile","content":{"version":"0.1.0"}}"#;
const ROW: &str = r#"{"type":"Place","content":{"place_id":31,"rank_address":16,"name":{"name":"Köln"},"centroid":[6.96,50.94]}}"#;
fn run(root: &Path, cmd: &str, body: &str) -> bool {
    let path = root.join("input.jsonl");
    std::fs::write(&path, body).unwrap();
    Command::new(env!("CARGO_BIN_EXE_songbird-places"))
        .arg(cmd)
        .arg("-data-dir")
        .arg(root)
        .arg("-import-file")
        .arg(path)
        .args(["-j", "1"])
        .output()
        .unwrap()
        .status
        .success()
}
#[test]
fn cli_preserves_previous_index_on_failure() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let input = format!("{HEADER}\n{ROW}\n");
    assert!(run(dir, "import", &input));
    let current = || std::fs::read_to_string(dir.join("CURRENT")).unwrap();
    let first = current();
    let open = || songbird_places::Index::open(&dir.join(current())).unwrap();
    assert_eq!(open().len(), 1);
    for cmd in ["import", "update"] {
        assert!(!run(dir, cmd, &format!("{input}bad")));
        assert_eq!(current(), first);
        assert_eq!(open().len(), 1);
    }
    let reader = open();
    assert!(run(
        dir,
        "update",
        &format!("{HEADER}\n{}", r#"{"type":"songbird:Delete","content":31}"#)
    ));
    assert_eq!(reader.len(), 1);
    assert_eq!(open().len(), 0);
    assert!(run(dir, "import", &input));
    assert_ne!(current(), first);
    assert_eq!(open().len(), 1);
}

#[cfg(unix)]
#[test]
fn usage_ignores_caller_supplied_program_name() {
    use std::os::unix::process::CommandExt;
    let out = Command::new(env!("CARGO_BIN_EXE_songbird-places"))
        .arg0("-data-dir")
        .arg("--help")
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("Usage: songbird-places "));
}
