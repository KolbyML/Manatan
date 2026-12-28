use super::*;
use rusqlite::{Connection, params};
use std::fs;

const CLIP: &[u8] = b"\x1a\x45\xdf\xa3data";

fn database(path: &Path) -> Result<Connection> {
    let db = Connection::open(path)?;
    db.execute_batch(
        "CREATE TABLE android(file,source,data);
        CREATE TABLE entries(expression,reading,source,speaker,display,file);
        INSERT INTO entries VALUES ('空','そら','Birch','One',NULL,'a.webm'),
                                   ('空','そら','Willow',NULL,'Two','b.webm'),
                                   ('空','から','Birch',NULL,NULL,'a.webm');",
    )?;
    db.execute(
        "INSERT INTO android VALUES ('a.webm','Birch',?),('b.webm','Willow',?)",
        params![CLIP, CLIP],
    )?;
    Ok(db)
}

#[test]
fn priority_and_reading_fallback() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("in.db");
    let out = dir.path().join("out.manatanaudio");
    database(&input)?;
    assert_eq!(convert_with_priority(&input, &out, &["Willow"])?, 2);
    let pack = AudioPack::open(&out)?.unwrap();
    pack.validate()?;
    assert_eq!(pack.lookup("空", "そら")?, Some(1));
    assert_eq!(pack.lookup("空", "から")?, Some(0));
    assert_eq!(pack.indexed_clips("空", "から")?.unwrap().len(), 1);
    let clips = pack.indexed_clips("", "そら")?.unwrap();
    assert_eq!(clips.len(), 2);
    assert_eq!(clips[0].speaker.as_deref(), Some("One"));
    assert_eq!(clips[1].label.as_deref(), Some("Two"));
    assert!(convert_sqlite(&input, &out).is_err());
    Ok(())
}

#[test]
fn upgrade_preserves_v1_bytes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("in.db");
    database(&input)?;
    let old = dir.path().join("v1.manatanaudio");
    let new = dir.path().join("v2.manatanaudio");
    convert::convert_sqlite_v1(&input, &old)?;
    let original = fs::read(&old)?;
    let v1 = AudioPack::open(&old)?.unwrap();
    v1.validate()?;
    assert!(v1.indexed_sources()?.is_none());
    assert_eq!(upgrade_v1(&old, &new)?, 2);
    assert_eq!(fs::read(&old)?, original);
    assert_eq!(&fs::read(&new)?[8..original.len()], &original[8..]);
    let v2 = AudioPack::open(&new)?.unwrap();
    v2.validate()?;
    assert_eq!(v2.id(), v1.id());
    assert_eq!(v2.version(), 2);
    assert_eq!(v2.clip(1)?.unwrap(), CLIP);
    assert!(upgrade_v1(&new, &dir.path().join("other.manatanaudio")).is_err());
    Ok(())
}

#[test]
fn aliases_and_corruption() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let out = dir.path().join("pack.manatanaudio");
    let records: Vec<Recording> = serde_json::from_str(
        r#"[{"expression":"day","source":"Oak","file":"day.webm"},{"expression":"日","source":"Oak","file":"day.webm"}]"#,
    )?;
    fs::write(dir.path().join("day.webm"), CLIP)?;
    assert_eq!(write_pack(dir.path(), &records, &out)?, 1);
    let pack = AudioPack::open(&out)?.unwrap();
    pack.validate()?;
    assert_eq!(pack.lookup("日", "")?, Some(0));
    assert_eq!(pack.lookup("day", "")?, Some(0));
    assert_eq!(pack.lookup("night", "")?, None);
    let bytes = fs::read(&out)?;
    for offset in [
        pack.archive_end,
        pack.payload.start,
        pack.index.start,
        pack.choices.as_ref().unwrap().start,
    ] {
        let mut broken = bytes.clone();
        broken[offset as usize] ^= 0xff;
        let path = dir.path().join("bad.manatanaudio");
        fs::write(&path, broken)?;
        assert!(AudioPack::open(&path)?.unwrap().validate().is_err());
    }
    let truncated = dir.path().join("truncated.manatanaudio");
    fs::write(&truncated, &bytes[..bytes.len() - 1])?;
    assert!(AudioPack::open(&truncated).is_err());
    Ok(())
}

#[test]
fn compressed_clips_and_multiple_blocks() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("in.db");
    let db = database(&input)?;
    let mut bytes = CLIP.to_vec();
    bytes.resize(4096, 42);
    for i in 0..100 {
        bytes[20] = i;
        db.execute(
            "INSERT INTO android VALUES (?,'Birch',?)",
            params![format!("{i}.webm"), bytes],
        )?;
    }
    db.execute_batch(
        "WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<4000)
        INSERT INTO entries SELECT 'word'||n,'read'||n,'Birch',NULL,NULL,'99.webm' FROM seq;",
    )?;
    drop(db);
    let out = dir.path().join("pack.manatanaudio");
    convert_sqlite(&input, &out)?;
    let pack = AudioPack::open(&out)?.unwrap();
    pack.validate()?;
    assert!(!pack.dictionary.is_empty());
    assert_eq!(pack.indexed_clips("word3999", "")?.unwrap()[0].id, 101);
    assert_eq!(pack.clip(101)?.unwrap(), bytes);
    Ok(())
}

#[test]
fn invalid_inputs_leave_no_pack() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let out = dir.path().join("out.manatanaudio");
    let records: Vec<Recording> =
        serde_json::from_str(r#"[{"expression":"rain","source":"Cloud","file":"rain.webm"}]"#)?;
    fs::write(dir.path().join("rain.webm"), b"invalid")?;
    assert!(write_pack(dir.path(), &records, &out).is_err());
    assert!(!out.exists());
    let bad = dir.path().join("bad.manatanaudio");
    fs::write(&bad, b"MNAUDIO\x03")?;
    assert!(AudioPack::open(&bad).is_err());
    fs::write(&bad, b"MNAUDIO\x02")?;
    assert!(AudioPack::open(&bad).is_err());
    Ok(())
}
