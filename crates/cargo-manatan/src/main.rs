mod art;
mod audio;
mod catalog;
mod dictionary;
mod package;
mod pages;
mod project;
mod registry;
mod share;
mod site;
mod store;
mod wire;

use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand, ValueEnum};
use registry::{Handler, Kind};
use std::{env, fs, path::PathBuf, process::Command};

const TARGET: &str = "wasm32-unknown-unknown";

/// Build and share Manatan extensions, pronunciation packs and dictionaries.
#[derive(Parser)]
#[command(
    name = "cargo manatan",
    bin_name = "cargo manatan",
    version,
    after_help = "Quick start:\n  cargo manatan new my-panel --kind flashcards\n  cd my-panel\n  cargo manatan package\n  cargo manatan publish --dry-run\n\nAudio packs:\n  cargo manatan new voices --kind audio --github OWNER/voices\n  cd voices\n  # Add recordings and edit clips.json\n  cargo manatan publish --dry-run"
)]
struct Cli {
    #[command(subcommand)]
    action: Action,
    /// Project directory. For store publish, select a member by path or ID.
    #[arg(long, global = true, value_name = "DIR")]
    project: Option<PathBuf>,
    /// Require an up-to-date Cargo.lock.
    #[arg(long, global = true)]
    locked: bool,
}

#[derive(Subcommand)]
enum Action {
    /// Create a store, manage projects, preview listings and publish a catalog.
    #[command(subcommand)]
    Store(store::Store),
    /// Build, validate or share pronunciation packs, including multipart releases.
    #[command(subcommand)]
    Audio(audio::Audio),
    /// Create a public GitHub distribution repository with an initial README.
    Repo {
        #[arg(value_name = "OWNER/REPO")]
        github: String,
        /// Confirm the repository should be public.
        #[arg(long, required = true)]
        public: bool,
    },
    /// Start a media extension, Flashcards panel, pronunciation pack or dictionary.
    New {
        name: String,
        #[arg(long, value_enum)]
        kind: Option<Kind>,
        /// Stable publisher ID for media extensions, e.g. org.example.
        #[arg(long)]
        publisher: Option<String>,
        #[arg(long)]
        author: Option<String>,
        /// Remember the release destination for future publishes.
        #[arg(long, value_name = "OWNER/REPO")]
        github: Option<String>,
    },
    /// Check the Rust toolchain, WebAssembly target and optional GitHub CLI.
    Doctor,
    /// Check the project and validate its recordings, dictionary or WebAssembly code.
    Check,
    /// Build a pronunciation pack or a release WebAssembly component.
    Build,
    /// Create an installable file in target/manatan.
    Package,
    /// Preview, open the Flashcards gallery or publish to a GitHub release.
    Publish {
        /// Build and preview files and destination without uploading anything.
        #[arg(long)]
        dry_run: bool,
        /// Create a release in this existing GitHub repository using gh.
        #[arg(long, value_name = "OWNER/REPO", conflicts_with = "gallery")]
        github: Option<String>,
        /// Open the signed-in Flashcards submission page for manual review.
        #[arg(long)]
        gallery: bool,
        /// Continue an interrupted audio project upload.
        #[arg(long, conflicts_with_all = ["dry_run", "gallery"])]
        resume: bool,
    },
}

fn doctor() -> Result<()> {
    for tool in ["cargo", "rustc", "gh"] {
        match Command::new(tool).arg("--version").output() {
            Ok(o) if o.status.success() => println!(
                "    Found {}",
                String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .next()
                    .unwrap_or(tool)
            ),
            _ if tool == "gh" => println!(" Optional gh (only for GitHub releases)"),
            _ => anyhow::bail!("Install Rust with rustup, then retry. Missing {tool}"),
        }
    }
    let output = Command::new("rustc")
        .args(["--print", "target-libdir", "--target", TARGET])
        .output()?;
    let dir = PathBuf::from(String::from_utf8(output.stdout)?.trim());
    ensure!(
        output.status.success() && dir.is_dir(),
        "Run `rustup target add {TARGET}` first"
    );
    println!("    Ready {TARGET}");
    Ok(())
}

fn prompt(label: &str) -> Result<String> {
    use std::io::{self, IsTerminal, Write};
    ensure!(
        io::stdin().is_terminal(),
        "Specify --kind and, for media, --publisher in non-interactive mode"
    );
    eprint!("{label}: ");
    io::stderr().flush()?;
    let mut value = String::new();
    io::stdin().read_line(&mut value)?;
    Ok(value.trim().to_owned())
}

fn main() -> Result<()> {
    let mut args: Vec<_> = env::args_os().collect();
    if args.get(1).is_some_and(|a| a == "manatan") {
        args.remove(1);
    }
    let cli = Cli::parse_from(args);
    if let Action::Store(store::Store::Publish {
        dry_run,
        resume,
        part_mib,
    }) = cli.action
    {
        return catalog::publish(cli.project, cli.locked, dry_run, resume, part_mib);
    }
    if let Some(dir) = cli.project {
        env::set_current_dir(&dir).with_context(|| format!("Cannot enter {}", dir.display()))?;
    }
    match cli.action {
        Action::Doctor => doctor(),
        Action::Store(cmd) => store::run(cmd),
        Action::Audio(cmd) => audio::run(cmd),
        Action::Repo { github, .. } => share::create_repo(&github),
        Action::New {
            name,
            kind,
            publisher,
            author,
            github,
        } => {
            if let Some(repo) = &github {
                share::validate_repo(repo)?;
            }
            let github = if kind.is_none() && github.is_none() {
                let repo = prompt("Public GitHub OWNER/REPO (leave blank for local builds)")?;
                if repo.is_empty() {
                    None
                } else {
                    share::validate_repo(&repo)?;
                    Some(repo)
                }
            } else {
                github
            };
            let kind = match kind {
                Some(k) => k,
                None => Kind::from_str(
                    &prompt(&format!(
                        "Project type ({})",
                        Kind::value_variants()
                            .iter()
                            .map(|k| k.content().id)
                            .collect::<Vec<_>>()
                            .join(", ")
                    ))?,
                    true,
                )
                .map_err(anyhow::Error::msg)?,
            };
            let publisher = if publisher.is_none() && kind.content().is_media() {
                Some(prompt("Publisher ID (e.g. org.example)")?)
            } else {
                publisher
            };
            project::create(&name, kind, publisher, author)?;
            if github.is_some() || kind.content().handler == Handler::Audio {
                let config = serde_json::json!({"kind":kind.content().id,"github":github});
                write(
                    &PathBuf::from(name).join("manatan.json"),
                    &serde_json::to_vec_pretty(&config)?,
                )?;
            }
            Ok(())
        }
        mut action => {
            let config = PathBuf::from("manatan.json");
            let mut configured = None;
            if config.try_exists()? {
                let settings: serde_json::Value = serde_json::from_reader(fs::File::open(config)?)
                    .context("Check the JSON in manatan.json")?;
                if let Action::Publish {
                    github,
                    gallery: false,
                    ..
                } = &mut action
                    && github.is_none()
                {
                    *github = settings["github"].as_str().map(str::to_owned);
                }
                if let Some(value) = settings.get("kind") {
                    configured = Some(Kind::parse(
                        value.as_str().context("Expected a project kind string")?,
                    )?);
                }
                if configured.is_some_and(|k| k.content().handler == Handler::Audio) {
                    return audio::project(action);
                }
            }
            ensure!(
                !matches!(action, Action::Publish { resume: true, .. }),
                "--resume requires an audio project"
            );
            let mut project = package::Project::load()?;
            ensure!(
                configured.is_none_or(|k| k.content().id == project.content.id),
                "manatan.json kind does not match manifest.json"
            );
            if matches!(action, Action::Check) {
                return project.compile(true, cli.locked);
            }
            if let Action::Publish {
                ref github,
                gallery,
                dry_run,
                ..
            } = action
            {
                share::validate(&project, github.as_deref(), gallery, dry_run)?;
            }
            project.compile(false, cli.locked)?;
            if matches!(action, Action::Build) {
                return Ok(());
            }
            let artifact = project.package()?;
            if let Action::Publish {
                github,
                gallery,
                dry_run,
                ..
            } = action
            {
                share::publish(&project, artifact, github, gallery, dry_run)?;
            }
            Ok(())
        }
    }
}

fn write(path: &std::path::Path, bytes: &[u8]) -> Result<()> {
    let mut tmp =
        tempfile::NamedTempFile::new_in(path.parent().context("Missing output directory")?)?;
    std::io::Write::write_all(&mut tmp, bytes)?;
    tmp.persist(path)?;
    Ok(())
}

fn valid_name(s: &str) -> bool {
    (2..=64).contains(&s.len())
        && s.as_bytes()[0].is_ascii_lowercase()
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn valid_publisher(s: &str) -> bool {
    s.len() <= 128
        && s.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_.".contains(&b))
}

fn key_path(id: &str) -> Result<PathBuf> {
    ensure!(
        valid_publisher(id),
        "Use a lowercase publisher ID such as org.example"
    );
    let base = env::var_os("MANATAN_KEY_DIR")
        .map(PathBuf::from)
        .or_else(|| directories::BaseDirs::new().map(|d| d.config_dir().join("manatan/keys")))
        .context("Set MANATAN_KEY_DIR to a private directory outside the project")?;
    ensure!(base.is_absolute(), "MANATAN_KEY_DIR must be absolute");
    Ok(base.join(format!("{id}.key")))
}

fn signing_key(id: &str, create: bool) -> Result<ed25519_dalek::SigningKey> {
    let path = key_path(id)?;
    let dir = path.parent().unwrap();
    if create && !path.try_exists()? {
        fs::create_dir_all(dir)?;
        let key = ed25519_dalek::SigningKey::generate(&mut rand_core::OsRng);
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        std::io::Write::write_all(&mut tmp, &key.to_bytes())?;
        tmp.persist_noclobber(&path)?;
        eprintln!(
            "  Created signing key at {}\n          Back it up privately. Updates require this same key.",
            path.display()
        );
    }
    let bytes = fs::read(&path).with_context(|| {
        format!(
            "Restore the publisher key at {} or set MANATAN_KEY_DIR",
            path.display()
        )
    })?;
    Ok(ed25519_dalek::SigningKey::from_bytes(
        bytes
            .as_slice()
            .try_into()
            .context("Expected a 32-byte publisher key")?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_destinations_are_explicit() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
        assert!(Cli::try_parse_from(["cargo-manatan", "repo", "owner/repo"]).is_err());
        assert!(
            Cli::try_parse_from([
                "cargo-manatan",
                "publish",
                "--gallery",
                "--github",
                "owner/repo"
            ])
            .is_err()
        );
        assert!(share::validate_repo("org/voices").is_ok());
        for value in ["owner", "org/../repo", "-r/voices", "org/repo?x", "org/"] {
            assert!(share::validate_repo(value).is_err());
        }
    }

    #[test]
    fn project_and_publisher_names_cannot_escape_their_directories() {
        for value in ["../other", "dir/file", "foo\\bar", "a:b", ".", ""] {
            assert!(!valid_name(value));
            assert!(!valid_publisher(value));
        }
    }
}
