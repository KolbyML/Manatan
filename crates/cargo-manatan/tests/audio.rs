use rusqlite::{Connection, params};
use std::{fs, path::Path, process::Command};

const FIXTURES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../manatan-audio-sdk/tests/fixtures"
);

fn audio(dir: &Path, args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_cargo-manatan"))
        .args(["manatan", "audio"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    let text = [out.stdout, out.stderr].concat();
    (out.status.success(), String::from_utf8(text).unwrap())
}

fn ok(dir: &Path, args: &[&str]) -> String {
    let (success, text) = audio(dir, args);
    assert!(success, "{args:?}: {text}");
    text
}

#[test]
fn upgrade_inspect_lookup_and_extract() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let fixture = |name: &str| format!("{FIXTURES}/{name}");
    ok(
        dir,
        &[
            "upgrade",
            &fixture("legacy.manatanaudio"),
            "new.manatanaudio",
        ],
    );
    ok(dir, &["validate", "new.manatanaudio"]);
    ok(dir, &["validate", &fixture("indexed.manatanaudio")]);
    let info = ok(dir, &["inspect", "new.manatanaudio"]);
    assert!(
        info.contains(" v2 (2 clips)") && info.contains("Willow"),
        "{info}"
    );
    for args in [&["空", "そら"][..], &["空"][..]] {
        let json = ok(dir, &[&["lookup", "new.manatanaudio"], args].concat());
        serde_json::from_str::<serde_json::Value>(&json).unwrap();
    }
    let json = ok(dir, &["lookup", "new.manatanaudio", "空", "そら"]);
    let found: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(found["default"], 0);
    assert_eq!(found["recordings"].as_array().unwrap().len(), 2);

    ok(dir, &["extract", "new.manatanaudio", "1", "clip.webm"]);
    let original = fs::read(fixture("b.webm")).unwrap();
    assert_eq!(fs::read(dir.join("clip.webm")).unwrap(), original);
    // Existing files are never overwritten.
    assert!(!audio(dir, &["extract", "new.manatanaudio", "0", "clip.webm"]).0);
    assert_eq!(fs::read(dir.join("clip.webm")).unwrap(), original);
    assert!(!audio(dir, &["extract", "new.manatanaudio", "9", "none.webm"]).0);
    assert!(!dir.join("none.webm").exists());
}

#[test]
fn convert_sqlite_library() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let clip = fs::read(format!("{FIXTURES}/a.webm")).unwrap();
    let db = Connection::open(dir.join("library.db")).unwrap();
    db.execute_batch(
        "CREATE TABLE android(file TEXT, source TEXT, data BLOB);
         CREATE TABLE entries(expression TEXT, reading TEXT, source TEXT, speaker TEXT, display TEXT, file TEXT);
         INSERT INTO entries VALUES('空','そら','Birch','One',NULL,'a.webm');",
    )
    .unwrap();
    db.execute(
        "INSERT INTO android VALUES('a.webm','Birch',?)",
        params![clip],
    )
    .unwrap();
    drop(db);
    ok(dir, &["convert", "library.db", "voices.manatanaudio"]);
    ok(dir, &["validate", "voices.manatanaudio"]);
    ok(dir, &["extract", "voices.manatanaudio", "0", "clip.webm"]);
    assert_eq!(fs::read(dir.join("clip.webm")).unwrap(), clip);
    assert!(!audio(dir, &["convert", "library.db", "voices.zip"]).0);
}
