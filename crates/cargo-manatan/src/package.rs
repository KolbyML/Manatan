use super::{TARGET, signing_key, valid_name, write};
use anyhow::{Context, Result, bail, ensure};
use ed25519_dalek::Signer;
use manatan_sdk::manifest::{Manifest, package_signature_payload};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use zip::{ZipWriter, write::FileOptions};

const MB: usize = 1024 * 1024;
type Files = BTreeMap<String, Vec<u8>>;

pub struct Project {
    pub manifest: Value,
    pub content: crate::registry::Content,
    pub id: String,
    pub version: String,
    pub out: PathBuf,
    files: Files,
    /// A finished file that is shared unchanged.
    source: Option<PathBuf>,
}

pub struct Artifact {
    pub path: PathBuf,
    pub checksum: PathBuf,
    pub digest: String,
}

fn field<'a>(m: &'a Value, name: &str) -> Result<&'a str> {
    m[name]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .with_context(|| format!("manifest.json needs a nonempty {name}"))
}

fn safe(path: &str) -> bool {
    path.len() <= 256
        && path.split('/').all(|s| {
            !matches!(s, "" | "." | "..")
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.@".contains(&b))
        })
}

fn add_file(files: &mut Files, path: &str, limit: usize) -> Result<()> {
    ensure!(
        safe(path)
            && path != "manifest.json"
            && !files.contains_key(path)
            && !path.split('/').any(|s| s.starts_with('.'))
            && !path.to_ascii_lowercase().ends_with(".key"),
        "Unsafe or duplicate package path: {path}"
    );
    let file = fs::canonicalize(path).with_context(|| format!("Missing package file {path}"))?;
    ensure!(
        file.starts_with(std::env::current_dir()?) && file.is_file(),
        "{path} must be a file inside the project"
    );
    ensure!(
        file.metadata()?.len() <= limit as u64,
        "{path} exceeds {limit} bytes"
    );
    files.insert(path.to_owned(), fs::read(file)?);
    Ok(())
}

fn validate_flash(m: &Value) -> Result<()> {
    ensure!(
        m["schemaVersion"] == 1 && m["apiVersion"] == 1,
        "Flashcards needs schemaVersion and apiVersion 1"
    );
    ensure!(
        valid_name(field(m, "id")?),
        "Flashcards id must be 2–64 lowercase letters, digits or hyphens starting with a letter"
    );
    ensure!(
        field(m, "name")?.len() <= 120 && field(m, "version")?.len() <= 40,
        "Name or version is too long for the gallery"
    );
    let surfaces = m["surfaces"]
        .as_array()
        .context("Set surfaces to an array of Flashcards surfaces")?;
    for surface in surfaces {
        ensure!(
            matches!(
                surface.as_str(),
                Some(
                    "reviewer"
                        | "dashboard"
                        | "stats"
                        | "overview"
                        | "browser"
                        | "editor"
                        | "deck-options"
                )
            ),
            "Unknown Flashcards surface {surface}"
        );
    }
    let p = &m["permissions"];
    ensure!(
        p.is_null() || p.is_object(),
        "permissions must be an object"
    );
    ensure!(
        p["collection"].is_null()
            || matches!(p["collection"].as_str(), Some("none" | "read" | "write")),
        "permissions.collection must be none, read or write"
    );
    for name in ["scheduler", "reviewer", "ui", "files", "media", "tasks"] {
        ensure!(
            p[name].is_null() || p[name].is_boolean(),
            "permissions.{name} must be true or false"
        );
    }
    Ok(())
}

impl Project {
    pub fn load() -> Result<Self> {
        let raw=fs::read("manifest.json").context("Run inside an extension project or pass --project DIR. Start with cargo manatan new --help")?;
        let mut m: Value = serde_json::from_slice(&raw).context("Invalid manifest.json")?;
        let id = field(&m, "id")?.to_owned();
        let version = field(&m, "version")?.to_owned();
        semver::Version::parse(&version).context("Use a semantic version such as 0.1.0")?;
        if crate::Kind::from_manifest(&m)? == crate::Kind::Dictionary {
            return Self::dictionary(m, id, version);
        }
        field(&m, "name")?;
        let wasm = field(&m, "wasm")?.to_owned();
        ensure!(
            safe(&wasm) && wasm.ends_with(".wasm"),
            "wasm must be a relative .wasm filename"
        );
        let content = crate::Kind::from_manifest(&m)?.content();
        let media = content.is_media();
        let mut files = Files::new();
        if media {
            ensure!(
                m["publisher"].is_object(),
                "Missing publisher. Create a project with --publisher"
            );
            m["publisher"]["signature"] = json!("0".repeat(128));
            let spec: Manifest =
                serde_json::from_value(m.clone()).context("Invalid media manifest")?;
            spec.validate().map_err(anyhow::Error::msg)?;
            ensure!(spec.version_code > 0, "versionCode must be positive");
            let mut total = 0;
            for a in spec.assets {
                add_file(&mut files, &a.path, 32 * MB)?;
                let bytes = &files[&a.path];
                total += bytes.len();
                ensure!(total <= 128 * MB, "Declared assets exceed 128 MiB");
                if let Some(hash) = a.sha256 {
                    ensure!(
                        hash.eq_ignore_ascii_case(&hex::encode(Sha256::digest(bytes))),
                        "SHA-256 mismatch for {}",
                        a.path
                    );
                }
            }
            if let Some(icon) = spec.icon {
                add_file(&mut files, &icon, 8 * MB)?;
            }
            for name in ["filters.json", "preferences.json"] {
                if Path::new(name).try_exists()? {
                    add_file(&mut files, name, MB)?;
                    serde_json::from_slice::<Value>(&files[name])
                        .with_context(|| format!("Invalid {name}"))?;
                }
            }
        } else {
            validate_flash(&m)?;
            if Path::new("LICENSE").try_exists()? {
                add_file(&mut files, "LICENSE", MB)?;
            }
        }
        ensure!(
            !files.contains_key(&wasm),
            "Component path conflicts with another file"
        );
        ensure!(
            serde_json::to_vec_pretty(&m)?.len() <= if media { MB } else { 65536 },
            "Manifest too large"
        );
        Ok(Self {
            manifest: m,
            content,
            id,
            version,
            out: PathBuf::from("target/manatan"),
            files,
            source: None,
        })
    }

    fn dictionary(mut m: Value, id: String, version: String) -> Result<Self> {
        ensure!(
            valid_name(&id),
            "Dictionary id must be 2–64 lowercase letters, digits or hyphens starting with a letter"
        );
        let file = field(&m, "file")?;
        ensure!(
            safe(file) && file.ends_with(".zip"),
            "file must be a relative .zip filename"
        );
        let source = PathBuf::from(file);
        let content = crate::Kind::Dictionary.content();
        crate::store::name_dictionary(&mut m, Path::new("."))?;
        let path = fs::canonicalize(&source)?;
        ensure!(
            path.starts_with(std::env::current_dir()?.canonicalize()?) && path.is_file(),
            "{} must be a file inside the project",
            source.display()
        );
        ensure!(
            path.metadata()?.len() <= content.limit_mib() * MB as u64,
            "Dictionaries must fit within {} MiB",
            content.limit_mib()
        );
        Ok(Self {
            manifest: m,
            content,
            id,
            version,
            out: PathBuf::from("target/manatan"),
            files: Files::new(),
            source: Some(source),
        })
    }

    pub fn compile(&mut self, check: bool, locked: bool) -> Result<()> {
        eprintln!("  Checking {} v{}", self.id, self.version);
        if let Some(source) = &self.source {
            let entries = crate::dictionary::validate(source)?;
            eprintln!(
                "     Found {} with {entries} entries",
                field(&self.manifest, "name")?
            );
            return Ok(());
        }
        let mut cmd = Command::new("cargo");
        cmd.args([
            if check { "check" } else { "build" },
            "--lib",
            "--target",
            TARGET,
            "--message-format=json-render-diagnostics",
        ]);
        if locked {
            cmd.arg("--locked");
        }
        if !check {
            cmd.arg("--release");
        }
        let o = cmd
            .stderr(Stdio::inherit())
            .output()
            .context("Install Cargo and Rust with rustup")?;
        ensure!(
            o.status.success(),
            "Cargo failed. See diagnostics above or run cargo manatan doctor"
        );
        if check {
            return Ok(());
        }
        let mut paths = Vec::new();
        for line in o.stdout.split(|c| *c == b'\n') {
            let Ok(v) = serde_json::from_slice::<Value>(line) else {
                continue;
            };
            if v["reason"] == "compiler-artifact"
                && v["manifest_path"]
                    .as_str()
                    .and_then(|s| Path::new(s).canonicalize().ok())
                    == Some(fs::canonicalize("Cargo.toml")?)
            {
                for file in v["filenames"]
                    .as_array()
                    .context("Missing Cargo filenames")?
                {
                    if let Some(path) = file.as_str().filter(|s| s.ends_with(".wasm")) {
                        paths.push(path.to_owned());
                    }
                }
            }
        }
        let [path] = paths.as_slice() else {
            bail!("Expected one Wasm library. Set [lib] crate-type = [\"cdylib\"] in Cargo.toml")
        };
        let bytes = wit_component::ComponentEncoder::default()
            .module(&fs::read(path)?)?
            .validate(true)
            .encode()?;
        let wit_parser::decoding::DecodedWasm::Component(resolve, world) =
            wit_parser::decoding::decode(&bytes)?
        else {
            bail!("Expected a component")
        };
        let expected = if self.content.is_media() {
            "manatan:extensions/guest@2.0.0"
        } else {
            "manatan:srs/guest@0.1.0"
        };
        ensure!(
            resolve.worlds[world]
                .exports
                .keys()
                .any(|k| resolve.name_world_key(k) == expected),
            "Expected {expected}. Verify the SDK and manifest match."
        );
        ensure!(bytes.len() <= 128 * MB, "Component exceeds 128 MiB");
        fs::create_dir_all(&self.out)?;
        let component = self.out.join(format!("{}.wasm", self.id));
        write(&component, &bytes)?;
        self.files
            .insert(field(&self.manifest, "wasm")?.into(), bytes);
        eprintln!("     Built {} ({expected})", component.display());
        Ok(())
    }

    /// Copy a finished file into the release while hashing it.
    fn copy(&self, source: &Path) -> Result<Artifact> {
        fs::create_dir_all(&self.out)?;
        let file = format!("{}-{}.{}", self.id, self.version, self.content.suffix());
        let mut input = fs::File::open(source)?;
        let mut output = tempfile::NamedTempFile::new_in(&self.out)?;
        let mut hash = Sha256::new();
        let mut buffer = vec![0; MB];
        loop {
            let read = input.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            hash.update(&buffer[..read]);
            output.write_all(&buffer[..read])?;
        }
        let path = self.out.join(&file);
        output.persist(&path)?;
        let digest = hex::encode(hash.finalize());
        let checksum = self.out.join(format!("{file}.sha256"));
        write(&checksum, format!("{digest}  {file}\n").as_bytes())?;
        eprintln!(" Packaged {}\n   SHA256 {digest}", path.display());
        Ok(Artifact {
            path,
            checksum,
            digest,
        })
    }

    pub fn package(&mut self) -> Result<Artifact> {
        if let Some(source) = &self.source {
            return self.copy(source);
        }
        if self.content.is_media() {
            let publisher = &self.manifest["publisher"];
            let key = signing_key(field(publisher, "id")?, false)?;
            ensure!(
                hex::encode(key.verifying_key().as_bytes()) == field(publisher, "publicKey")?,
                "Publisher key mismatch. Restore the original signing key before packaging"
            );
            let digests = self
                .files
                .iter()
                .map(|(p, b)| (p.clone(), Sha256::digest(b).into()))
                .collect::<Vec<_>>();
            let payload =
                package_signature_payload(&self.manifest, &digests).map_err(anyhow::Error::msg)?;
            self.manifest["publisher"]["signature"] =
                json!(hex::encode(key.sign(&payload).to_bytes()));
        }
        self.files.insert(
            "manifest.json".into(),
            serde_json::to_vec_pretty(&self.manifest)?,
        );
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        let mut size = 0;
        for (name, bytes) in &self.files {
            size += bytes.len();
            zip.start_file(
                name,
                FileOptions::default().compression_method(zip::CompressionMethod::Deflated),
            )?;
            zip.write_all(bytes)?;
            eprintln!(" Including {name} ({} bytes)", bytes.len());
        }
        let archive = zip.finish()?.into_inner();
        ensure!(
            self.content.is_media()
                || size.max(archive.len()) <= self.content.limit_mib() as usize * MB,
            "Flashcards packages must fit within 32 MiB"
        );
        let suffix = self.content.suffix();
        let file = format!("{}-{}.{suffix}", self.id, self.version);
        let path = self.out.join(&file);
        let checksum = self.out.join(format!("{file}.sha256"));
        let digest = hex::encode(Sha256::digest(&archive));
        write(&path, &archive)?;
        write(&checksum, format!("{digest}  {file}\n").as_bytes())?;
        eprintln!(
            " Packaged {}\n   SHA256 {digest}\nPermissions {}",
            path.display(),
            self.manifest["permissions"]
        );
        Ok(Artifact {
            path,
            checksum,
            digest,
        })
    }
}
