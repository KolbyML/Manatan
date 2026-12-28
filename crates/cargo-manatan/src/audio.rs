use super::{share::validate_repo, write};
use anyhow::{Context, Result, ensure};
use clap::Subcommand;
use manatan_audio_sdk::{AudioPack, Recording, convert_sqlite, upgrade_v1, write_pack};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
};

const MIB: u64 = 1024 * 1024;
const AUDIO: crate::registry::Content = crate::Kind::Audio.content();
const MAX_SIZE: u64 = AUDIO.limit_mib() * MIB;

#[derive(Subcommand)]
pub enum Audio {
    /// Build a pack from a recording manifest and WebM files.
    Build { manifest: PathBuf, output: PathBuf },
    /// Check every recording and lookup index.
    Validate { pack: PathBuf },
    /// Convert a SQLite audio library into a pack.
    Convert { database: PathBuf, output: PathBuf },
    /// Rebuild a version 1 pack with lookup indexes, without re-encoding audio.
    Upgrade { pack: PathBuf, output: PathBuf },
    /// Show a pack's ID, format version, clip count and sources.
    Inspect { pack: PathBuf },
    /// Print the recordings for a word as JSON.
    Lookup {
        pack: PathBuf,
        term: String,
        #[arg(default_value = "")]
        reading: String,
    },
    /// Save one recording as a WebM file.
    Extract {
        pack: PathBuf,
        clip: u32,
        output: PathBuf,
    },
    /// Split a pack and publish a versioned release with a single install link.
    Publish {
        pack: PathBuf,
        #[arg(long, value_name = "OWNER/REPO")]
        github: String,
        #[arg(long, value_name = "SEMVER")]
        version: String,
        /// Maximum size of one release asset, in MiB.
        #[arg(long,default_value_t=1024,value_parser=clap::value_parser!(u64).range(1..=1900))]
        part_mib: u64,
        /// Generate the exact files locally without contacting GitHub.
        #[arg(long, conflicts_with = "resume")]
        dry_run: bool,
        /// Retry an interrupted draft of this exact pack.
        #[arg(long)]
        resume: bool,
    },
}

fn check_path(path: &Path) -> Result<()> {
    ensure!(
        path.extension()
            .is_some_and(|s| s.eq_ignore_ascii_case(AUDIO.suffix())),
        "Expected a .manatanaudio filename"
    );
    Ok(())
}

fn open(path: &Path) -> Result<AudioPack> {
    check_path(path)?;
    AudioPack::open(path)?.context("Expected a .manatanaudio file")
}

fn validate(path: &Path) -> Result<AudioPack> {
    let pack = open(path)?;
    eprintln!(
        " Validating {} clips in {}",
        pack.clip_count(),
        path.display()
    );
    pack.validate()?;
    Ok(pack)
}

pub fn run(cmd: Audio) -> Result<()> {
    execute(cmd, None).map(drop)
}

pub(crate) fn execute(cmd: Audio, staging: Option<&Path>) -> Result<Vec<PathBuf>> {
    match cmd {
        Audio::Build { manifest, output } => {
            check_path(&output)?;
            let records: Vec<Recording> = serde_json::from_reader(File::open(&manifest)?)?;
            let count = write_pack(
                manifest.canonicalize()?.parent().unwrap(),
                &records,
                &output,
            )?;
            println!("     Built {} ({count} recordings)", output.display());
        }
        Audio::Validate { pack } => {
            validate(&pack)?;
            println!("     Valid {}", pack.display());
        }
        Audio::Convert { database, output } => {
            check_path(&output)?;
            let count = convert_sqlite(&database, &output)?;
            println!(" Converted {} ({count} recordings)", output.display());
        }
        Audio::Upgrade { pack, output } => {
            check_path(&output)?;
            let count = upgrade_v1(&pack, &output)?;
            println!("  Upgraded {} ({count} recordings)", output.display());
        }
        Audio::Inspect { pack } => {
            let pack = open(&pack)?;
            println!(
                "{} v{} ({} clips) {:?}",
                pack.id(),
                pack.version(),
                pack.clip_count(),
                pack.indexed_sources()?
            );
        }
        Audio::Lookup {
            pack,
            term,
            reading,
        } => {
            let pack = open(&pack)?;
            println!(
                "{}",
                json!({"default":pack.lookup(&term, &reading)?,"recordings":pack.indexed_clips(&term, &reading)?})
            );
        }
        Audio::Extract { pack, clip, output } => {
            let bytes = open(&pack)?.clip(clip)?.context("Unknown clip")?;
            File::create_new(&output)?.write_all(&bytes)?;
            println!("     Saved {}", output.display());
        }
        Audio::Publish {
            pack,
            github,
            version,
            part_mib,
            dry_run,
            resume,
        } => {
            validate_repo(&github)?;
            let version = semver::Version::parse(&version)?;
            ensure!(
                version.build.is_empty() && version.pre.is_empty(),
                "Use a stable MAJOR.MINOR.PATCH version for audio updates"
            );
            let tag = format!("audio-v{version}");
            let size = fs::metadata(&pack)?.len();
            ensure!(
                size <= MAX_SIZE,
                "The app importer supports up to 8191 MiB per pack"
            );
            ensure!(
                size.div_ceil(part_mib * MIB) <= 998,
                "Too many parts. Increase --part-mib"
            );
            let audio = validate(&pack)?;
            let out = staging.unwrap_or(Path::new("target/manatan")).join(&tag);
            fs::create_dir_all(&out)?;
            let mut src = File::open(&pack)?;
            let (parts, hash) = split(&mut src, size, part_mib * MIB, &out)?;
            let mut manifest = json!({
                "schema":1, "version":version.to_string(), "packId":audio.id().to_string(),
                "clips":audio.clip_count(), "size":size, "sha256":hash, "parts":parts
            });
            let mut extras = Vec::new();
            if staging.is_some() {
                super::store::attach(&mut manifest, &pack, &out, &json!({}), &mut extras)?;
            }
            ensure!(
                parts.len() + extras.len() + 2 <= 1000,
                "Increase --part-mib to fit the store assets"
            );
            let file = out.join(
                AUDIO
                    .legacy_release_file()
                    .context("Missing audio release filename")?,
            );
            let raw = serde_json::to_vec_pretty(&manifest)?;
            write(&file, &raw)?;
            manifest["kind"] = json!(AUDIO.id);
            let binary = crate::wire::publish(&out, &manifest)?;
            let url = format!("https://github.com/{github}");
            println!(
                "  Prepared {} clips · {:.2} MiB · {} file(s)",
                audio.clip_count(),
                size as f64 / MIB as f64,
                parts.len()
            );
            if staging.is_none() {
                println!("     Saved {}", out.display());
            }

            let mut paths = parts
                .iter()
                .map(|part| out.join(part["name"].as_str().unwrap()))
                .collect::<Vec<_>>();
            paths.extend(extras);
            paths.push(binary);
            paths.push(file);
            if dry_run {
                if staging.is_none() {
                    println!("   Dry run • no uploads\n   Preview {url}");
                }
                return Ok(paths);
            }
            let notes = upload(&github, &tag, &paths, resume)?;
            println!("   Install {}", super::share::repository_link(&github));
            println!("     Share {url}\n           In Local Word Audio, choose Install from Link.");
            super::share::storefront(&github, &tag, &notes, &paths);
        }
    }
    Ok(Vec::new())
}

fn split(src: &mut impl Read, size: u64, limit: u64, out: &Path) -> Result<(Vec<Value>, String)> {
    let mut parts = Vec::new();
    let mut full = Sha256::new();
    let mut buf = vec![0u8; MIB as usize];
    let mut remaining = size;
    while remaining > 0 {
        let len = remaining.min(limit);
        let mut left = len;
        let mut digest = Sha256::new();
        let mut tmp = tempfile::NamedTempFile::new_in(out)?;
        while left > 0 {
            let n = left.min(buf.len() as u64) as usize;
            src.read_exact(&mut buf[..n])
                .context("Pack truncated while splitting")?;
            digest.update(&buf[..n]);
            full.update(&buf[..n]);
            tmp.write_all(&buf[..n])?;
            left -= n as u64;
        }
        let hash = hex::encode(digest.finalize());
        let name = format!("part-{:04}-{}.bin", parts.len() + 1, &hash[..16]);
        tmp.persist(out.join(&name))?;
        parts.push(json!({"name":name,"size":len,"sha256":hash}));
        remaining -= len;
        eprintln!("     Split {} / {} bytes", size - remaining, size);
    }
    ensure!(src.read(&mut buf[..1])? == 0, "Pack grew while splitting");
    Ok((parts, hex::encode(full.finalize())))
}

fn highest_version(repo: &str) -> Result<Option<semver::Version>> {
    let latest = Command::new("gh")
        .args([
            "release",
            "list",
            "--repo",
            repo,
            "--exclude-drafts",
            "--exclude-pre-releases",
            "--limit",
            "100",
            "--json",
            "tagName,isLatest",
        ])
        .output()
        .context("Install GitHub CLI and run gh auth login")?;
    ensure!(latest.status.success(), "Cannot read releases for {repo}");
    let releases: Vec<Value> = serde_json::from_slice(&latest.stdout)?;
    let mut highest = None;
    for r in releases {
        let previous = r["tagName"]
            .as_str()
            .context("Missing release tag")?
            .strip_prefix("audio-v")
            .context("Choose a dedicated repository with only audio releases")?;
        highest = highest.max(Some(semver::Version::parse(previous)?));
    }
    Ok(highest)
}

pub fn project(action: super::Action) -> Result<()> {
    use super::Action;
    let root = Path::new("target/manatan");
    fs::create_dir_all(root)?;
    let mut output = root.join("audio.manatanaudio");
    let mut publication = None;
    let check = matches!(action, Action::Check);
    if let Action::Publish {
        github,
        gallery,
        dry_run,
        resume,
    } = action
    {
        ensure!(!gallery, "Audio packs use GitHub releases. Omit --gallery");
        let repo = github.context("Set github in manatan.json or pass --github OWNER/REPO")?;
        validate_repo(&repo)?;
        let mut version = semver::Version::new(1, 0, 0);
        if dry_run {
            println!(
                "   Preview Offline example version. Publish chooses the next version from GitHub."
            );
        } else {
            if let Some(mut latest) = highest_version(&repo)? {
                latest.patch = latest
                    .patch
                    .checked_add(1)
                    .context("Patch version overflow")?;
                version = latest;
            }
            output = root.join(format!("pending-{version}.manatanaudio"));
            if resume {
                ensure!(
                    output.is_file(),
                    "No pending pack for {version}. Check the release on GitHub"
                );
            } else {
                ensure!(
                    !output.try_exists()?,
                    "An upload is pending. Use cargo manatan publish --resume or inspect {} and the GitHub draft before starting over",
                    output.display()
                );
            }
        }
        println!("   Release {repo} · v{version}");
        publication = Some(Audio::Publish {
            pack: output.clone(),
            github: repo,
            version: version.to_string(),
            part_mib: 1024,
            dry_run,
            resume,
        });
    }
    if !matches!(publication, Some(Audio::Publish { resume: true, .. })) {
        let tmp = tempfile::tempdir_in(root)?;
        let built = tmp.path().join("audio.manatanaudio");
        run(Audio::Build {
            manifest: "clips.json".into(),
            output: built.clone(),
        })
        .context("Check clips.json and the referenced WebM files")?;
        if publication.is_some() {
            ensure!(
                built.metadata()?.len() <= MAX_SIZE,
                "The app importer supports up to 8191 MiB per pack"
            );
        } else {
            validate(&built)?;
        }
        if check {
            return Ok(());
        }
        if matches!(publication, Some(Audio::Publish { dry_run: false, .. })) {
            fs::hard_link(&built, &output)?;
        } else {
            fs::rename(built, &output)?;
            println!("     Saved {}", output.display());
        }
    }
    if let Some(cmd) = publication {
        let publishing = matches!(cmd, Audio::Publish { dry_run: false, .. });
        // Keep the exact pack for interrupted uploads, but discard multi-GiB
        // staging files. They can be reproduced from the pack on resume.
        let staging = tempfile::tempdir_in(root)?;
        execute(cmd, Some(staging.path()))?;
        if publishing {
            fs::remove_file(output)?;
        }
    }
    Ok(())
}

fn upload(repo: &str, tag: &str, paths: &[PathBuf], resume: bool) -> Result<String> {
    if let Some(previous) = highest_version(repo)? {
        ensure!(
            semver::Version::parse(tag.trim_start_matches("audio-v"))? > previous,
            "Choose a version newer than {previous}"
        );
    }
    let gh = |action: &str| {
        let mut cmd = Command::new("gh");
        cmd.args(["release", action, tag, "--repo", repo]);
        cmd
    };
    let manifest = fs::read(paths.last().unwrap())?;
    let marker = format!(
        "Manifest SHA-256: {}",
        hex::encode(Sha256::digest(&manifest))
    );
    let notes = format!("{}\n\n{marker}", super::share::instructions(repo));
    if !resume {
        let status = gh("create")
            .args(["--draft", "--title", tag, "--notes", &notes])
            .status()?;
        ensure!(
            status.success(),
            "Could not create {tag}. Check repository access, use a new version or --resume for an interrupted draft"
        );
    }
    let inspect = || -> Result<Value> {
        let result = gh("view")
            .args(["--json", "isDraft,body,assets"])
            .output()?;
        ensure!(result.status.success(), "Cannot inspect the release draft");
        let draft: Value = serde_json::from_slice(&result.stdout)?;
        ensure!(
            draft["isDraft"] == true
                && draft["body"]
                    .as_str()
                    .is_some_and(|s| s.lines().any(|l| l == marker)),
            "Refusing to modify a published release or a different draft"
        );
        Ok(draft)
    };
    let draft = inspect()?;
    let assets = draft["assets"].as_array().context("Missing draft assets")?;
    let data: Value = serde_json::from_slice(&manifest)?;
    let mut expected = Vec::new();
    for (i, path) in paths.iter().enumerate() {
        let name = path.file_name().unwrap().to_str().unwrap();
        let digest = if name == "audio.json" {
            hex::encode(Sha256::digest(&manifest))
        } else if name == crate::wire::FILE || name.starts_with("store-") {
            hex::encode(Sha256::digest(fs::read(path)?))
        } else {
            data["parts"][i]["sha256"].as_str().unwrap().to_owned()
        };
        expected.push((name, format!("sha256:{digest}")));
        if assets.iter().any(|a| {
            a["name"] == name
                && a["digest"] == format!("sha256:{digest}")
                && a["state"] == "uploaded"
        }) {
            continue;
        }
        eprintln!(" Uploading {}/{} {name}", i + 1, paths.len());
        let mut cmd = gh("upload");
        if assets.iter().any(|a| a["name"] == name) {
            cmd.arg("--clobber");
        }
        ensure!(
            cmd.arg(path).status()?.success(),
            "Upload interrupted. Repeat with --resume to continue this draft"
        );
    }
    let uploaded = inspect()?;
    let actual = uploaded["assets"]
        .as_array()
        .context("Missing release assets")?;
    ensure!(
        actual.len() == expected.len()
            && expected.iter().all(|(name, hash)| actual
                .iter()
                .any(|asset| asset["name"] == *name
                    && asset["digest"] == *hash
                    && asset["state"] == "uploaded")),
        "GitHub assets do not match this release. Inspect the draft and retry with --resume"
    );
    ensure!(
        gh("edit")
            .args(["--draft=false", "--latest=true"])
            .status()?
            .success(),
        "Draft remains unpublished. Retry with --resume"
    );
    Ok(notes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn split_round_trip() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let data = b"abcdefghijk";
        let (parts, hash) = split(&mut &data[..], 11, 4, dir.path())?;
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[2]["size"], 3);
        let mut all = Vec::new();
        for p in parts {
            let b = fs::read(dir.path().join(p["name"].as_str().unwrap()))?;
            assert_eq!(p["sha256"], hex::encode(Sha256::digest(&b)));
            all.extend(b);
        }
        assert_eq!(all, data);
        assert_eq!(hash, hex::encode(Sha256::digest(data)));
        assert!(split(&mut &data[..], 12, 4, dir.path()).is_err());
        Ok(())
    }
}
