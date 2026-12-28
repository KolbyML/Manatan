use manatan_audio_sdk::{AudioPack, upgrade_v1};
use std::{
    fs::File,
    io::{Seek, SeekFrom},
    path::Path,
};

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

fn verify(path: &Path, version: u8) -> anyhow::Result<AudioPack> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::End(0))?;
    let pack = AudioPack::from_file(file)?.unwrap();
    pack.validate()?;
    assert_eq!(pack.version(), version);
    assert_eq!(pack.clip_count(), 2);
    assert_eq!(pack.lookup("空", "そら")?, Some(0));
    assert_eq!(pack.clip(0)?.unwrap(), include_bytes!("fixtures/a.webm"));
    assert_eq!(pack.clip(1)?.unwrap(), include_bytes!("fixtures/b.webm"));
    let clips = pack.indexed_clips("空", "そら")?;
    if version == 1 {
        assert!(clips.is_none());
        assert!(pack.indexed_sources()?.is_none());
    } else {
        assert_eq!(pack.indexed_sources()?.unwrap(), ["Birch", "Willow"]);
        let clips = clips.unwrap();
        assert_eq!(clips.len(), 2);
        assert_eq!((clips[0].id, clips[0].speaker.as_deref()), (0, Some("One")));
        assert_eq!((clips[1].id, clips[1].label.as_deref()), (1, Some("Two")));
    }
    Ok(pack)
}

#[test]
fn read_original_packs_and_upgrade_legacy() -> anyhow::Result<()> {
    let legacy = Path::new(DIR).join("legacy.manatanaudio");
    let id = verify(&legacy, 1)?.id();
    verify(&Path::new(DIR).join("indexed.manatanaudio"), 2)?;
    let dir = tempfile::tempdir()?;
    let upgraded = dir.path().join("upgraded.manatanaudio");
    assert_eq!(upgrade_v1(&legacy, &upgraded)?, 2);
    assert_eq!(verify(&upgraded, 2)?.id(), id);
    Ok(())
}

#[test]
fn old_suffix_requires_renaming_for_sdk_paths() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let old = dir.path().join("input.mnaudio");
    std::fs::copy(Path::new(DIR).join("indexed.manatanaudio"), &old)?;
    assert!(AudioPack::open(&old).is_err());
    assert!(
        upgrade_v1(
            &Path::new(DIR).join("legacy.manatanaudio"),
            &dir.path().join("out.mnaudio")
        )
        .is_err()
    );
    let new = old.with_extension("manatanaudio");
    std::fs::rename(old, &new)?;
    AudioPack::open(&new)?.unwrap().validate()
}
