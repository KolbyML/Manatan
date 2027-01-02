//! Deploy a storefront to GitHub Pages without touching anything the CLI did not create.
use crate::site;
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::Value;
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

const BRANCH: &str = "gh-pages";
const START: &str = "<!-- manatan-store:start -->";
const END: &str = "<!-- manatan-store:end -->";

/// The default address. An account with a custom domain gets a different one.
pub fn address(repo: &str) -> String {
    let (owner, name) = repo.split_once('/').unwrap_or((repo, ""));
    let host = format!("{}.github.io", owner.to_lowercase());
    if name.eq_ignore_ascii_case(&host) {
        format!("https://{host}/")
    } else {
        format!("https://{host}/{name}/")
    }
}

/// Call the GitHub API. A missing resource is None and other failures are errors.
fn api(args: &[&str]) -> Result<Option<Value>> {
    let out = Command::new("gh")
        .arg("api")
        .args(args)
        .output()
        .context("Install GitHub CLI and sign in with gh auth login")?;
    if out.status.success() {
        if out.stdout.iter().all(u8::is_ascii_whitespace) {
            return Ok(Some(Value::Null));
        }
        return Ok(Some(serde_json::from_slice(&out.stdout)?));
    }
    let error = String::from_utf8_lossy(&out.stderr);
    if error.contains("HTTP 404") {
        return Ok(None);
    }
    bail!("GitHub: {}", error.trim())
}

struct Git<'a> {
    dir: &'a Path,
    remote: String,
    owner: &'a str,
}

impl Git<'_> {
    fn run(&self, args: &[&str]) -> Result<Output> {
        // Ignore personal signing, hooks and identity. Pages history is public.
        Command::new("git")
            .current_dir(self.dir)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .args(["-c", "credential.https://github.com.helper="])
            .args([
                "-c",
                "credential.https://github.com.helper=!gh auth git-credential",
            ])
            .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
            .args(["-c", "core.hooksPath=/dev/null", "-c", "core.excludesFile="])
            .args(["-c", &format!("user.name={}", self.owner)])
            .args([
                "-c",
                &format!("user.email={}@users.noreply.github.com", self.owner),
            ])
            .args(args)
            .output()
            .context("Install Git to publish the storefront")
    }
    fn ok(&self, args: &[&str]) -> Result<String> {
        let out = self.run(args)?;
        ensure!(
            out.status.success(),
            "git {} failed: {}",
            args[0],
            String::from_utf8_lossy(&out.stderr).trim()
        );
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

/// Fill a checkout from the current branch, keep a custom domain and push any change.
fn push(repo: &str, build: &dyn Fn(&Path) -> Result<()>) -> Result<()> {
    let temp = tempfile::tempdir()?;
    let git = Git {
        dir: temp.path(),
        remote: format!("https://github.com/{repo}.git"),
        owner: repo.split('/').next().unwrap(),
    };
    git.ok(&["init", "--quiet"])?;
    let head = format!("refs/heads/{BRANCH}");
    git.ok(&["symbolic-ref", "HEAD", &head])?;
    let exists = !git
        .ok(&["ls-remote", &git.remote, &head])?
        .trim()
        .is_empty();
    if exists {
        git.ok(&["fetch", "--quiet", "--depth", "1", &git.remote, &head])?;
        ensure!(
            git.run(&["cat-file", "-e", &format!("FETCH_HEAD:{}", site::MARKER)])?
                .status
                .success(),
            "The {BRANCH} branch already has its own content"
        );
        git.ok(&["update-ref", &head, "FETCH_HEAD"])?;
    }
    build(temp.path())?;
    fs::write(temp.path().join(site::MARKER), "1\n")?;
    let domain = git.run(&["show", "HEAD:CNAME"])?;
    if exists && domain.status.success() {
        fs::write(temp.path().join("CNAME"), domain.stdout)?;
    }
    git.ok(&["add", "--all", "--force"])?;
    if exists
        && git
            .run(&["diff", "--cached", "--quiet", "HEAD"])?
            .status
            .success()
    {
        return Ok(());
    }
    git.ok(&["commit", "--quiet", "-m", "Update storefront"])?;
    git.ok(&["push", "--quiet", &git.remote, &format!("HEAD:{head}")])?;
    Ok(())
}

fn location(pages: &Value) -> Option<String> {
    let url = pages["html_url"].as_str()?;
    let url = match url.strip_prefix("http://") {
        Some(rest) => format!("https://{rest}"),
        None => url.to_owned(),
    };
    Some(format!("{}/", url.trim_end_matches('/')))
}

/// Publish the site and return its address. Existing Pages sites are left alone.
pub fn deploy(repo: &str, build: &dyn Fn(&Path, &str) -> Result<()>) -> Result<String> {
    let endpoint = format!("repos/{repo}/pages");
    let current = api(&[&endpoint])?;
    if let Some(pages) = &current {
        ensure!(
            pages["source"]["branch"] == BRANCH
                && pages["source"]["path"] == "/"
                && pages["build_type"] != "workflow",
            "This repository already publishes a different GitHub Pages site"
        );
    }
    let mut url = current
        .as_ref()
        .and_then(location)
        .unwrap_or_else(|| address(repo));
    push(repo, &|dir| build(dir, &url))?;
    if current.is_none() {
        let created = api(&[
            "--method",
            "POST",
            &endpoint,
            "-f",
            "build_type=legacy",
            "-f",
            &format!("source[branch]={BRANCH}"),
            "-f",
            "source[path]=/",
        ]);
        // GitHub can enable Pages by itself when it sees the branch.
        let pages = match created {
            Ok(Some(pages)) => pages,
            Ok(None) => bail!("Only repository administrators can enable GitHub Pages"),
            Err(error) => api(&[&endpoint])?.ok_or(error)?,
        };
        if let Some(actual) = location(&pages).filter(|actual| *actual != url) {
            url = actual;
            push(repo, &|dir| build(dir, &url))?;
        }
    }
    Ok(url)
}

pub struct Profile<'a> {
    pub repo: &'a str,
    pub url: &'a str,
    pub name: &'a str,
    pub description: &'a str,
    /// Values set by the previous publish, which are safe to replace.
    pub previous_url: &'a str,
    pub previous_description: &'a str,
    pub projects: &'a [site::Project],
    pub standalone: bool,
}

fn plain(text: &str) -> String {
    let mut out = String::new();
    for c in site::shorten(text, 200).chars() {
        if "\\`*_[]<>|#~!&".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

impl Profile<'_> {
    fn readme(&self) -> String {
        let (name, url) = (plain(self.name), self.url);
        let mut out = format!("{START}\n# {name}\n\n");
        if !self.description.is_empty() {
            out += &format!("{}\n\n", plain(self.description));
        }
        out += &format!(
            "[![{name}]({url}share.png)]({url})\n\n**[Open {name}]({url})** to browse and install in [Manatan](https://manatan.com/).\n\n"
        );
        if !self.standalone {
            out += "| Project | About |\n| --- | --- |\n";
            for p in self.projects {
                out += &format!(
                    "| [{}]({url}projects/{}/) | {} |\n",
                    plain(p.title()),
                    p.meta["id"].as_str().unwrap_or(""),
                    plain(&p.summary())
                );
            }
            out.push('\n');
        }
        out += &format!(
            "You can also open **More → Stores → Add** in the app and paste `{}`.\n{END}",
            self.repo
        );
        out
    }

    /// Replace our section, or a file that only holds GitHub's starter text.
    fn merge(&self, current: Option<&str>, github: &Value) -> Option<String> {
        let section = self.readme();
        let Some(text) = current else {
            return Some(section + "\n");
        };
        if let (Some(start), Some(end)) = (text.find(START), text.find(END)) {
            if start > end {
                return None;
            }
            return Some(format!(
                "{}{section}{}",
                &text[..start],
                &text[end + END.len()..]
            ));
        }
        let title = format!("# {}", self.repo.split('/').next_back().unwrap());
        let rest = text.trim().strip_prefix(&title)?.trim();
        let starter = rest.is_empty() || Some(rest) == github["description"].as_str();
        starter.then(|| section + "\n")
    }

    /// Fill in empty repository details. Returns a tip for anything left alone.
    pub fn apply(&self) -> Result<Vec<String>> {
        let mut tips = Vec::new();
        let endpoint = format!("repos/{}", self.repo);
        let github = api(&[&endpoint])?.context("Cannot read the repository")?;
        let replace = |key: &str, previous: &str| {
            let value = github[key].as_str().unwrap_or("");
            value.is_empty() || (!previous.is_empty() && value == previous)
        };
        let mut fields = Vec::new();
        if !replace("homepage", self.previous_url) {
            if github["homepage"] != self.url {
                tips.push(format!(
                    "Kept the repository website. Your storefront is {}",
                    self.url
                ));
            }
        } else if github["homepage"] != self.url {
            fields.push(format!("homepage={}", self.url));
        }
        let description = site::shorten(self.description, 300);
        if !description.is_empty()
            && github["description"] != description.as_str()
            && replace(
                "description",
                &site::shorten(self.previous_description, 300),
            )
        {
            fields.push(format!("description={description}"));
        }
        if !fields.is_empty() {
            let mut args = vec!["--method", "PATCH", endpoint.as_str()];
            for field in &fields {
                args.extend(["-f", field.as_str()]);
            }
            api(&args)?.context("Only repository administrators can edit its details")?;
        }
        let topics: Vec<&str> = github["topics"]
            .as_array()
            .map(|t| t.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        if !topics.contains(&"manatan-store") && topics.len() < 20 {
            let path = format!("{endpoint}/topics");
            let names: Vec<String> = topics
                .iter()
                .chain([&"manatan-store"])
                .map(|t| format!("names[]={t}"))
                .collect();
            let mut args = vec!["--method", "PUT", path.as_str()];
            for name in &names {
                args.extend(["-f", name.as_str()]);
            }
            api(&args)?.context("Cannot add the repository topic")?;
        }
        let current = api(&[&format!("{endpoint}/readme")])?;
        let text = match &current {
            Some(file) => {
                let body: String = file["content"]
                    .as_str()
                    .unwrap_or("")
                    .split_whitespace()
                    .collect();
                Some(String::from_utf8(STANDARD.decode(body)?)?)
            }
            None => None,
        };
        match self.merge(text.as_deref(), &github) {
            Some(next) if Some(&next) != text.as_ref() => {
                let path = current
                    .as_ref()
                    .and_then(|f| f["path"].as_str())
                    .unwrap_or("README.md");
                let target = format!("{endpoint}/contents/{path}");
                let content = format!("content={}", STANDARD.encode(&next));
                let sha = current
                    .as_ref()
                    .and_then(|f| f["sha"].as_str())
                    .map(|sha| format!("sha={sha}"));
                let mut args = vec![
                    "--method",
                    "PUT",
                    target.as_str(),
                    "-f",
                    "message=Update store README",
                    "-f",
                    content.as_str(),
                ];
                if let Some(sha) = &sha {
                    args.extend(["-f", sha.as_str()]);
                }
                api(&args)?.context("Cannot update the README")?;
            }
            Some(_) => {}
            None => tips.push(format!(
                "Kept your README. Add {START} and {END} where you want the store section"
            )),
        }
        Ok(tips)
    }
}

/// Site problems never undo a finished release. Explain them and continue.
pub fn report(repo: &str, error: &anyhow::Error) {
    eprintln!("   Skipped storefront • {error:#}");
    eprintln!("           Your releases still work. Share https://github.com/{repo} instead.");
}

/// Publish the page for a repository that holds one project.
pub fn standalone(repo: &str, project: site::Project, tag: &str, notes: &str) -> Result<String> {
    let title = project.title().to_owned();
    let description = project.summary();
    let projects = [project];
    let site = site::Site {
        repo,
        name: &title,
        description: &description,
        discord: None,
        additional: &[],
        icon: None,
        projects: &projects,
        standalone: true,
        local: false,
    };
    let url = deploy(repo, &|dir, url| site.build(dir, url))?;
    let body = format!("{notes}\n\n[View the storefront]({url})");
    let status = Command::new("gh")
        .args(["release", "edit", tag, "--repo", repo, "--notes", &body])
        .status()?;
    ensure!(
        status.success(),
        "Could not link the storefront from {tag}. The site is at {url}"
    );
    for tip in (Profile {
        repo,
        url: &url,
        name: &title,
        description: &description,
        previous_url: "",
        previous_description: "",
        projects: &projects,
        standalone: true,
    })
    .apply()?
    {
        println!("       Note {tip}");
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn profile<'a>(description: &'a str) -> Profile<'a> {
        Profile {
            repo: "Example/library",
            url: "https://example.github.io/library/",
            name: "Sky [Library]",
            description,
            previous_url: "",
            previous_description: "",
            projects: &[],
            standalone: false,
        }
    }

    #[test]
    fn default_addresses() {
        assert_eq!(
            address("Example/library"),
            "https://example.github.io/library/"
        );
        assert_eq!(
            address("Example/example.github.io"),
            "https://example.github.io/"
        );
        assert_eq!(
            location(&json!({"html_url":"http://books.example"})).unwrap(),
            "https://books.example/"
        );
    }

    #[test]
    fn readme_changes_are_limited_to_the_store_section() {
        let p = profile("Books & more");
        let github = json!({"description":"Starter text"});
        assert!(p.merge(None, &github).is_some());
        assert!(p.merge(Some("# library\n"), &github).is_some());
        assert!(
            p.merge(Some("# library\nStarter text\n"), &github)
                .is_some()
        );
        assert!(
            p.merge(Some("# library\n\nMy own notes"), &github)
                .is_none()
        );
        assert!(p.merge(Some("Something else"), &github).is_none());
        let mine = format!("Before\n{START}\nold\n{END}\nAfter\n");
        let next = p.merge(Some(&mine), &github).unwrap();
        assert!(next.starts_with("Before\n") && next.ends_with("\nAfter\n"));
        assert!(!next.contains("old") && next.contains(r"# Sky \[Library\]"));
        assert_eq!(p.merge(Some(&next), &github).unwrap(), next);
    }
}
