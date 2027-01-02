//! Static storefront for a store. Pages work offline and without JavaScript.
use crate::{
    art::{Art, Cover, escape, social},
    write,
};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{
    fmt::Write,
    fs,
    path::{Path, PathBuf},
};
use url::Url;

pub const MARKER: &str = ".manatan-store";
const APP: &str = "https://manatan.com/";
const DOWNLOAD: &str = "https://manatan.com/download";
const ADD: &str = "<svg viewBox='0 0 24 24' fill='none' stroke='currentColor' stroke-width='2.4' stroke-linecap='round' stroke-linejoin='round' aria-hidden='true'><path d='M12 4v11m-5-4.5 5 5 5-5M5 20h14'/></svg>";
const SHARE: &str = "<svg viewBox='0 0 24 24' fill='none' stroke='currentColor' stroke-width='2.2' stroke-linecap='round' stroke-linejoin='round' aria-hidden='true'><path d='M12 15V3.5M8 7l4-4 4 4M6 11H5v9.5h14V11h-1'/></svg>";
const FIND: &str = "<svg viewBox='0 0 24 24' fill='none' stroke='currentColor' stroke-width='2.4' stroke-linecap='round' aria-hidden='true'><circle cx='10.5' cy='10.5' r='6.5'/><path d='m20 20-4.7-4.7'/></svg>";

/// Full project metadata and the directory holding its listing assets.
pub struct Project {
    pub meta: Value,
    pub dir: PathBuf,
}

pub struct Site<'a> {
    pub repo: &'a str,
    pub name: &'a str,
    pub description: &'a str,
    pub discord: Option<&'a str>,
    pub additional: &'a [AdditionalStore],
    pub icon: Option<PathBuf>,
    pub projects: &'a [Project],
    /// The repository contains one project, so its page is the front page.
    pub standalone: bool,
    /// Link to index files directly when opened from disk.
    pub local: bool,
}

pub struct AdditionalStore {
    name: String,
    index: Url,
    icon: Url,
    media: Vec<String>,
}

pub fn additional_stores(cfg: &Value) -> Result<Vec<AdditionalStore>> {
    let Some(items) = cfg.get("additionalStores") else {
        return Ok(Vec::new());
    };
    let items = items
        .as_array()
        .context("additionalStores must be an array")?;
    ensure!(items.len() <= 12, "Too many additional stores");
    let mut stores = Vec::<AdditionalStore>::new();
    for item in items {
        let address = |key: &str| -> Result<Url> {
            let url = Url::parse(item[key].as_str().context("Missing store URL")?)?;
            ensure!(
                url.scheme() == "https"
                    && url.host_str().is_some_and(|host| host
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b".-:[]".contains(&b)))
                    && url.username().is_empty()
                    && url.password().is_none()
                    && url.fragment().is_none(),
                "Use an HTTPS store or icon URL without credentials or fragments"
            );
            Ok(url)
        };
        let index = address("url")?;
        ensure!(
            !stores.iter().any(|s| s.index == index)
                && cfg["github"].as_str().is_none_or(|repo| index.as_str()
                    != format!("https://github.com/{repo}/releases/latest/download/store.mns")),
            "Duplicate store URL"
        );
        let name = item["name"].as_str().unwrap_or("").trim();
        ensure!(!name.is_empty() && name.len() <= 100, "Invalid store name");
        let mut media = Vec::new();
        for value in item["media"]
            .as_array()
            .context("Expected store media array")?
        {
            let kind = value.as_str().unwrap_or("");
            ensure!(
                matches!(kind, "manga" | "video" | "novel") && !media.iter().any(|v| v == kind),
                "Invalid or duplicate store medium"
            );
            media.push(kind.to_owned());
        }
        ensure!(!media.is_empty(), "Specify at least one medium");
        stores.push(AdditionalStore {
            name: name.to_owned(),
            index,
            icon: address("iconUrl")?,
            media,
        });
    }
    Ok(stores)
}

impl Project {
    fn text(&self, key: &str) -> &str {
        self.meta["store"][key].as_str().unwrap_or("").trim()
    }
    fn id(&self) -> &str {
        self.meta["id"].as_str().unwrap_or("audio")
    }
    fn kind(&self) -> &str {
        self.meta["kind"].as_str().unwrap_or("")
    }
    fn version(&self) -> &str {
        self.meta["version"].as_str().unwrap_or("")
    }
    pub fn title(&self) -> &str {
        match self.text("title") {
            "" => self.meta["name"].as_str().unwrap_or("Project"),
            title => title,
        }
    }
    fn label(&self) -> &'static str {
        match self.kind() {
            "manga" => "Manga source",
            "video" => "Video source",
            "novel" => "Novel source",
            "flashcards" => "Flashcard extension",
            "audio" => "Word audio",
            "dictionary" => "Dictionary",
            _ => "Project",
        }
    }
    fn about(&self) -> &str {
        match (self.text("description"), self.kind()) {
            ("", "audio") => {
                "Pronunciation recordings that play offline when you look up a word in Manatan."
            }
            ("", "dictionary") => "Adds definitions to word lookups in Manatan.",
            ("", "flashcards") => "Adds a study tool to Manatan Flashcards.",
            ("", "manga") => "Adds a manga source to Browse in Manatan.",
            ("", "video") => "Adds a video source to Browse in Manatan.",
            ("", "novel") => "Adds a novel source to Browse in Manatan.",
            (text, _) => text,
        }
    }
    /// One line for cards and link previews.
    pub fn summary(&self) -> String {
        let text = match self.text("subtitle") {
            "" => self.about(),
            text => text,
        };
        shorten(text, 180)
    }
    fn assets<'a>(&'a self, key: &str) -> Vec<&'a str> {
        let value = &self.meta["store"][key];
        let items: Vec<&Value> = match value {
            Value::Array(items) => items.iter().collect(),
            Value::Object(_) => vec![value],
            _ => Vec::new(),
        };
        items
            .into_iter()
            .filter_map(|v| v["file"].as_str())
            .filter(|name| asset_name(name) && self.dir.join(name).is_file())
            .collect()
    }
    fn cover<'a>(&'a self, repo: &'a str, standalone: bool) -> Cover<'a> {
        Cover {
            repo,
            kind: self.kind(),
            id: self.id(),
            title: self.title(),
            standalone,
        }
    }
    fn art<'a>(&'a self, repo: &'a str, standalone: bool, file: &'a mut PathBuf) -> Art<'a> {
        match self.assets("banner").first() {
            Some(name) => {
                *file = self.dir.join(name);
                Art::File(file)
            }
            None => Art::Generated(self.cover(repo, standalone)),
        }
    }
}

/// Published metadata names files. Never let one escape its release directory.
fn asset_name(name: &str) -> bool {
    name.starts_with("store-")
        && name.len() < 100
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-.".contains(&b))
}

pub fn shorten(text: &str, limit: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= limit {
        return line;
    }
    let mut cut: String = line.chars().take(limit).collect();
    if let Some(space) = cut.rfind(' ').filter(|i| *i > limit / 2) {
        cut.truncate(space);
    }
    cut.push('…');
    cut
}

fn bytes(size: u64) -> String {
    let mut value = size as f64;
    for unit in ["B", "KB", "MB"] {
        if value < 1000.0 {
            let digits = usize::from(unit == "MB" && value < 10.0);
            return format!("{value:.digits$} {unit}");
        }
        value /= 1000.0;
    }
    format!("{value:.1} GB")
}

fn thousands(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Civil date from Unix seconds in UTC.
fn date(seconds: u64) -> (String, String) {
    let z = (seconds / 86400) as i64 + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let names = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    (
        format!("{year}-{month:02}-{day:02}"),
        format!("{day} {} {year}", names[month as usize - 1]),
    )
}

struct Head<'a> {
    title: String,
    description: String,
    /// Path from the site root, empty for the front page.
    path: String,
    kind: &'a str,
    icon: String,
}

impl Site<'_> {
    fn owner(&self) -> &str {
        self.repo.split('/').next().unwrap_or(self.repo)
    }
    fn root(&self, path: &str) -> &'static str {
        if path.is_empty() { "" } else { "../../" }
    }
    fn page(&self, id: &str) -> String {
        if self.local {
            format!("projects/{id}/index.html")
        } else {
            format!("projects/{id}/")
        }
    }
    fn home(&self, path: &str) -> String {
        match (self.root(path), self.local) {
            (root, true) => format!("{root}index.html"),
            ("", false) => "./".into(),
            (root, false) => root.into(),
        }
    }
    fn deep_link(&self, project: Option<&Project>) -> String {
        let mut link = format!(
            "manatan://add-repo?creation={}",
            self.repo.replace('/', "%2F")
        );
        if let Some(p) = project.filter(|_| !self.standalone) {
            let _ = write!(link, "&project={}", p.id());
        }
        escape(&link)
    }

    fn head(&self, url: &str, page: &Head) -> String {
        let root = self.root(&page.path);
        let policy = if self.local {
            ""
        } else {
            "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'self'; script-src 'self'; img-src 'self'; media-src 'self'; font-src 'self'; base-uri 'none'; form-action 'none'\">\n"
        };
        let mut policy = policy.to_owned();
        if page.path.is_empty() && !self.additional.is_empty() {
            let origins = self
                .additional
                .iter()
                .map(|s| s.icon.origin().ascii_serialization())
                .collect::<Vec<_>>()
                .join(" ");
            policy = policy.replace("img-src 'self'", &format!("img-src 'self' {origins}"));
        }
        let (title, description) = (escape(&page.title), escape(&page.description));
        let address = escape(&format!("{url}{}", page.path));
        format!(
            "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n{policy}<title>{title}</title>\n<meta name=\"description\" content=\"{description}\"><meta name=\"manatan-store\" content=\"{}\">\n<link rel=\"canonical\" href=\"{address}\"><link rel=\"icon\" href=\"{}\">\n<meta property=\"og:type\" content=\"website\"><meta property=\"og:site_name\" content=\"{}\"><meta property=\"og:title\" content=\"{title}\"><meta property=\"og:description\" content=\"{description}\"><meta property=\"og:url\" content=\"{address}\"><meta property=\"og:image\" content=\"{address}share.png\"><meta property=\"og:image:width\" content=\"1200\"><meta property=\"og:image:height\" content=\"630\"><meta property=\"og:image:alt\" content=\"{title}\"><meta name=\"twitter:card\" content=\"summary_large_image\">\n<link rel=\"stylesheet\" href=\"{root}site.css\"></head>\n<body class=\"{}\"><a class=\"skip\" href=\"#main\">Skip to content</a>\n",
            escape(self.repo),
            page.icon,
            escape(self.name),
            page.kind,
        )
    }

    fn icon(&self, p: &Project) -> String {
        match p.assets("icon").first() {
            Some(name) => format!("projects/{}/{name}", p.id()),
            None => format!("projects/{}/icon.svg", p.id()),
        }
    }
    /// Generated icons repeat the cover, so layouts show only one of them.
    fn icon_class(&self, p: &Project) -> &'static str {
        if p.assets("icon").is_empty() {
            "icon auto"
        } else {
            "icon"
        }
    }
    fn banner(&self, p: &Project) -> String {
        match p.assets("banner").first() {
            Some(name) => format!("projects/{}/{name}", p.id()),
            None => format!("projects/{}/cover.svg", p.id()),
        }
    }
    fn logo(&self) -> String {
        match (&self.icon, self.projects.first()) {
            (Some(_), _) => "icon.png".into(),
            (None, Some(p)) => self.icon(p),
            _ => String::new(),
        }
    }

    fn top(&self, path: &str) -> String {
        format!(
            "<div class=\"wrap top\"><a class=\"home\" href=\"{}\"><img class=\"icon\" src=\"{}{}\" width=\"36\" height=\"36\" alt=\"\"><span>{}</span></a><button class=\"btn quiet\" data-share=\"{}\" hidden>{SHARE}<span>Share</span></button></div>",
            self.home(path),
            self.root(path),
            self.logo(),
            escape(self.name),
            escape(self.name),
        )
    }

    fn cards<'a>(&self, items: impl Iterator<Item = &'a Project>, root: &str) -> String {
        let mut out = String::from("<ul class=\"grid\">");
        for p in items {
            let _ = write!(
                out,
                "<li data-kind=\"{0}\"><a class=\"card {0}\" href=\"{root}{1}\"><img class=\"cover\" src=\"{root}{2}\" alt=\"\" loading=\"lazy\"><div class=\"row\"><img class=\"{7}\" src=\"{root}{3}\" width=\"54\" height=\"54\" alt=\"\" loading=\"lazy\"><div><h3>{4}</h3><p>{5}</p><p class=\"tag\">{6}</p></div></div></a></li>",
                p.kind(),
                self.page(p.id()),
                self.banner(p),
                self.icon(p),
                escape(p.title()),
                escape(&p.summary()),
                p.label(),
                self.icon_class(p),
            );
        }
        out + "</ul>"
    }

    fn footer(&self, root: &str) -> String {
        let repo = escape(self.repo);
        let owner = escape(self.owner());
        let discord = self.discord.map_or_else(String::new, |link| {
            format!("<a href=\"{}\">Discord</a> · ", escape(link))
        });
        let action = if !self.additional.is_empty() && root.is_empty() {
            "Add all stores"
        } else if self.standalone {
            "Install"
        } else {
            "Add store"
        };
        format!(
            "<footer><div class=\"wrap\"><p>Published by <a href=\"https://github.com/{repo}\">{owner}</a>. Projects are independent and not reviewed by Manatan. Only install from publishers you trust.</p><p>{discord}<a href=\"https://github.com/{repo}/releases\">Releases</a> · <a href=\"{APP}\">About Manatan</a></p></div></footer>\n<dialog aria-labelledby=\"help\"><h2 id=\"help\">Didn’t open?</h2><ol class=\"steps\"><li><a href=\"{DOWNLOAD}\">Get Manatan</a>, or update to the latest version.</li><li>Return to this page and choose {action} again.</li><li>You can also open More → Stores → Add in the app and paste <button class=\"copy\" data-copy=\"{repo}\">{repo}</button></li></ol><form method=\"dialog\" class=\"acts\"><a class=\"btn\" href=\"{DOWNLOAD}\">Get Manatan</a><button class=\"btn plain\">Close</button></form></dialog>\n<script src=\"{root}site.js\"></script></body></html>\n"
        )
    }

    fn bundle(&self) -> (String, String, String) {
        if self.additional.is_empty() {
            return (
                self.deep_link(None),
                "Add store to Manatan".into(),
                String::new(),
            );
        }
        let main = format!(
            "https://github.com/{}/releases/latest/download/store.mns",
            self.repo
        );
        let mut link = Url::parse("manatan://add-repos").unwrap();
        let mut rows = String::from("<ul class=\"included\" aria-label=\"Included stores\">");
        let mut row = |title: &str, icon: &str, index: &str| {
            let _ = write!(
                rows,
                r#"<li><img class="icon" width="42" height="42" alt="" referrerpolicy="no-referrer" src="{}"><strong>{}</strong><button class="copy" data-copy="{}">Copy URL</button></li>"#,
                escape(icon),
                escape(title),
                escape(index)
            );
        };
        row(self.name, &self.logo(), &main);
        let mut query = link.query_pairs_mut();
        query.append_pair("name", self.name);
        for media in ["manga", "video", "novel"] {
            let key = format!("{media}Url");
            query.append_pair(&key, &main);
            for store in self.additional {
                if store.media.iter().any(|v| v == media) {
                    query.append_pair(&key, store.index.as_str());
                }
            }
        }
        drop(query);
        for store in self.additional {
            row(&store.name, store.icon.as_str(), store.index.as_str());
        }
        rows.push_str("</ul>");
        (
            escape(link.as_str()),
            format!("Add all {} stores", self.additional.len() + 1),
            rows,
        )
    }

    fn storefront(&self, url: &str) -> String {
        let (install, action, included) = self.bundle();
        let mut kinds: Vec<(&str, usize)> = Vec::new();
        for p in self.projects {
            match kinds.iter_mut().find(|(k, _)| *k == p.kind()) {
                Some((_, n)) => *n += 1,
                None => kinds.push((p.kind(), 1)),
            }
        }
        let description = if self.description.is_empty() {
            format!(
                "Extensions and audio for Manatan, published by {}.",
                self.owner()
            )
        } else {
            self.description.to_owned()
        };
        let mut o = self.head(
            url,
            &Head {
                title: self.name.to_owned(),
                description: shorten(&description, 200),
                path: String::new(),
                kind: self.projects.first().map_or("", |p| p.kind()),
                icon: self.logo(),
            },
        );
        let mut fan = String::new();
        for p in self.projects.iter().take(3).rev() {
            let _ = write!(fan, "<img src=\"{}\" alt=\"\">", self.banner(p));
        }
        let count = self.projects.len();
        let _ = write!(
            o,
            "<header class=\"hero\">{}<div class=\"wrap shop\"><div><h1>{}</h1><p class=\"lede\">{}</p><div class=\"acts\"><a class=\"btn\" data-open href=\"{}\">{ADD}{action}</a><a class=\"btn quiet\" href=\"{DOWNLOAD}\">Get the app</a></div><p class=\"by\">{} by <a href=\"https://github.com/{}\">{}</a></p></div><div class=\"fan\">{fan}</div></div></header>\n<main id=\"main\"><section class=\"shelf wrap\">{included}<div class=\"tools\" data-tools><h2>In this store</h2>",
            self.top(""),
            escape(self.name),
            escape(&description),
            install,
            if count == 1 {
                "1 project".into()
            } else {
                format!("{count} projects")
            },
            escape(self.repo),
            escape(self.owner()),
        );
        if kinds.len() > 1 {
            o.push_str("<div class=\"chips\" role=\"group\" aria-label=\"Filter by type\" hidden><button value=\"\" aria-pressed=\"true\">All</button>");
            for (kind, _) in &kinds {
                let label = match *kind {
                    "manga" => "Manga",
                    "video" => "Video",
                    "novel" => "Novels",
                    "flashcards" => "Flashcards",
                    "dictionary" => "Dictionaries",
                    _ => "Audio",
                };
                let _ = write!(
                    o,
                    "<button value=\"{kind}\" aria-pressed=\"false\">{label}</button>"
                );
            }
            o.push_str("</div>");
        }
        if count > 5 {
            let _ = write!(
                o,
                "<label class=\"find\" hidden>{FIND}<input id=\"find\" type=\"search\" placeholder=\"Search this store\" aria-label=\"Search this store\" autocomplete=\"off\"></label>"
            );
        }
        let _ = write!(
            o,
            "</div>{}<p class=\"none\" role=\"status\" hidden>No projects match. Try another word or type.</p></section>\n<section class=\"setup\"><div class=\"wrap\"><div><h2>New to Manatan?</h2><p class=\"text\">Manatan is an app for watching, reading and listening in the language you’re learning, with word lookups and flashcards built in.</p><ol class=\"steps\"><li><a href=\"{DOWNLOAD}\">Get Manatan</a> for your phone or computer.</li><li>Open this page on that device and choose Add store to Manatan.</li><li>Pick what you want to install. Updates appear in Stores.</li></ol></div>{}</div></section></main>\n",
            self.cards(self.projects.iter(), ""),
            qr_block("", "Scan to open on your phone"),
        );
        o + &self.footer("")
    }

    fn product(&self, url: &str, p: &Project, front: bool) -> String {
        let path = if front {
            String::new()
        } else {
            format!("projects/{}/", p.id())
        };
        let root = self.root(&path);
        let own = if front {
            format!("projects/{}/", p.id())
        } else {
            String::new()
        };
        let title = escape(p.title());
        let mut o = self.head(
            url,
            &Head {
                title: if self.standalone {
                    p.title().to_owned()
                } else {
                    format!("{} · {}", p.title(), self.name)
                },
                description: p.summary(),
                path: path.clone(),
                kind: p.kind(),
                icon: format!("{root}{}", self.icon(p)),
            },
        );
        let subtitle = match p.text("subtitle") {
            "" => String::new(),
            text => format!("<p class=\"lede\">{}</p>", escape(text)),
        };
        let _ = write!(
            o,
            "<header class=\"hero\">{}<div class=\"wrap product\"><div><div class=\"title\"><img class=\"{}\" src=\"{root}{}\" width=\"92\" height=\"92\" alt=\"\"><h1>{title}</h1></div>{subtitle}<div class=\"acts\"><a class=\"btn\" data-open href=\"{}\">{ADD}Install in Manatan</a><a class=\"btn quiet\" href=\"{DOWNLOAD}\">Get the app</a></div><p class=\"by\">{} by <a href=\"https://github.com/{}\">{}</a></p></div><img class=\"cover\" src=\"{root}{}\" alt=\"\"></div></header>\n<main id=\"main\"><div class=\"wrap\"><dl class=\"facts\">",
            self.top(&path),
            self.icon_class(p),
            self.icon(p),
            self.deep_link(Some(p)),
            p.label(),
            escape(self.repo),
            escape(self.owner()),
            self.banner(p),
        );
        let mut fact = |name: &str, value: String| {
            let _ = write!(o, "<div><dt>{name}</dt><dd>{value}</dd></div>");
        };
        if !p.version().is_empty() {
            fact("Version", escape(p.version()));
        }
        if let Some(time) = p.meta["store"]["published"].as_u64().filter(|t| *t > 0) {
            let (machine, human) = date(time);
            fact(
                "Updated",
                format!("<time datetime=\"{machine}\">{human}</time>"),
            );
        }
        if let Some(size) = p.meta["size"].as_u64() {
            fact("Download", bytes(size));
        }
        if let Some(clips) = p.meta["clips"].as_u64() {
            fact("Recordings", thousands(clips));
        }
        for (key, name) in [
            ("language", "Language"),
            ("voice", "Voice"),
            ("quality", "Quality"),
            ("license", "License"),
        ] {
            if !p.text(key).is_empty() {
                fact(name, escape(p.text(key)));
            }
        }
        o.push_str("</dl><div class=\"body\"><div class=\"main\">");
        let shots = p.assets("screenshots");
        if !shots.is_empty() {
            o.push_str("<section><h2>Screenshots</h2><div class=\"shots\" tabindex=\"0\" aria-label=\"Screenshots\">");
            for (i, name) in shots.iter().enumerate() {
                let _ = write!(
                    o,
                    "<a href=\"{own}{name}\"><img src=\"{own}{name}\" alt=\"Screenshot {} of {title}\"></a>",
                    i + 1
                );
            }
            o.push_str("</div></section>");
        }
        if !p.text("front").is_empty() && !p.text("back").is_empty() {
            let _ = write!(
                o,
                "<section><h2>Try a sample card</h2><details class=\"flip\"><summary>{}<span>Show answer</span></summary><p>{}</p></details></section>",
                escape(p.text("front")),
                escape(p.text("back"))
            );
        }
        let clips = p.assets("previews");
        if !clips.is_empty() {
            o.push_str("<section><h2>Listen</h2><ul class=\"clips\">");
            for (i, name) in clips.iter().enumerate() {
                let _ = write!(
                    o,
                    "<li><span>Sample {0}</span><audio controls preload=\"none\" src=\"{own}{name}\" aria-label=\"Sample {0}\"></audio></li>",
                    i + 1
                );
            }
            o.push_str("</ul></section>");
        }
        let _ = write!(
            o,
            "<section><h2>About</h2><p class=\"text\">{}</p></section>",
            escape(p.about())
        );
        if !p.text("notes").is_empty() {
            let _ = write!(
                o,
                "<section><h2>What’s new in {}</h2><p class=\"text\">{}</p></section>",
                escape(p.version()),
                escape(p.text("notes"))
            );
        }
        let safety = match p.kind() {
            "flashcards" => {
                "Manatan shows the access this extension requests and asks for your approval before installing it."
            }
            "audio" => {
                "Manatan checks the complete download before installing it. Recordings stay on your device and play offline."
            }
            "dictionary" => {
                "Manatan checks the complete download before installing it. The dictionary stays on your device and works offline."
            }
            _ => {
                "This extension is signed by its publisher. Manatan checks the signature before installing it and asks you to review a change of publisher."
            }
        };
        let _ = write!(
            o,
            "<section><h2>Before you install</h2><p class=\"text\">{safety}</p></section></div><aside class=\"side\">{}<dl class=\"info\">",
            qr_block(
                &format!("{root}projects/{}/", p.id()),
                "Scan to open on your phone"
            )
        );
        let publisher = p.meta["publisherId"].as_str().unwrap_or(self.owner());
        let _ = write!(
            o,
            "<div><dt>Publisher</dt><dd>{}</dd></div>",
            escape(publisher)
        );
        if !(self.standalone && p.kind() == "audio") {
            let _ = write!(
                o,
                "<div><dt>Project ID</dt><dd>{}</dd></div>",
                escape(p.id())
            );
        }
        let tag = format!(
            "{}-v{}",
            if self.standalone && p.kind() == "audio" {
                "audio"
            } else {
                p.id()
            },
            p.version()
        );
        if let Some(file) = p.meta["filename"].as_str().filter(|f| {
            f.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        }) {
            let _ = write!(
                o,
                "<div><dt>File</dt><dd><a href=\"https://github.com/{}/releases/download/{tag}/{file}\">Download for manual install</a></dd></div>",
                escape(self.repo)
            );
        }
        let _ = write!(
            o,
            "<div><dt>Release</dt><dd><a href=\"https://github.com/{}/releases/tag/{}\">View on GitHub</a></dd></div></dl></aside></div></div>",
            escape(self.repo),
            escape(&tag)
        );
        if !self.standalone && self.projects.len() > 1 {
            // Prefer the same type, then fill the row in catalog order.
            let others = || self.projects.iter().filter(|o| o.id() != p.id());
            let related = others()
                .filter(|o| o.kind() == p.kind())
                .chain(others().filter(|o| o.kind() != p.kind()))
                .take(3);
            let _ = write!(
                o,
                "<section class=\"more\"><div class=\"wrap shelf\"><div class=\"tools\"><h2>More from {}</h2><a href=\"{}\">See all</a></div>{}</div></section>",
                escape(self.name),
                self.home(&path),
                self.cards(related, root)
            );
        }
        o.push_str("</main>\n");
        o + &self.footer(root)
    }

    /// Write a complete site into an empty directory. URL ends with a slash.
    pub fn build(&self, out: &Path, url: &str) -> Result<()> {
        ensure!(url.ends_with('/'), "Site address must end with a slash");
        ensure!(!self.projects.is_empty(), "Add a project first");
        let put = |name: &str, data: &[u8]| write(&out.join(name), data);
        fs::create_dir_all(out)?;
        put("site.css", include_bytes!("../templates/site.css"))?;
        put("site.js", include_bytes!("../templates/site.js"))?;
        put("figtree.woff2", include_bytes!("../assets/figtree.woff2"))?;
        put(
            "figtree-license.txt",
            include_bytes!("../assets/FIGTREE-OFL.txt"),
        )?;
        put(".nojekyll", b"")?;
        if let Some(icon) = &self.icon {
            fs::copy(icon, out.join("icon.png"))?;
        }
        for p in self.projects {
            let dir = out.join("projects").join(p.id());
            fs::create_dir_all(&dir)?;
            for key in ["icon", "banner", "screenshots", "previews"] {
                for name in p.assets(key) {
                    fs::copy(p.dir.join(name), dir.join(name))
                        .with_context(|| format!("Cannot copy {name}"))?;
                }
            }
            let cover = p.cover(self.repo, self.standalone);
            write(&dir.join("cover.svg"), cover.svg(false).as_bytes())?;
            write(&dir.join("icon.svg"), cover.svg(true).as_bytes())?;
            let address = if self.standalone {
                url.to_owned()
            } else {
                format!("{url}projects/{}/", p.id())
            };
            write(&dir.join("qr.svg"), qr(&address)?.as_bytes())?;
            let mut file = PathBuf::new();
            let art = [p.art(self.repo, self.standalone, &mut file)];
            let image = social(
                p.title(),
                &p.summary(),
                &format!("{} for Manatan", p.label()),
                &art,
            )?;
            if self.standalone {
                put("share.png", &image)?;
                put("index.html", self.product(url, p, true).as_bytes())?;
            } else {
                write(&dir.join("share.png"), &image)?;
                write(
                    &dir.join("index.html"),
                    self.product(url, p, false).as_bytes(),
                )?;
            }
        }
        if !self.standalone {
            let mut files = [PathBuf::new(), PathBuf::new(), PathBuf::new()];
            let art: Vec<Art> = self
                .projects
                .iter()
                .zip(files.iter_mut())
                .map(|(p, file)| p.art(self.repo, false, file))
                .collect();
            put(
                "share.png",
                &social(self.name, self.description, "A store for Manatan", &art)?,
            )?;
            put("qr.svg", qr(url)?.as_bytes())?;
            put("index.html", self.storefront(url).as_bytes())?;
        }
        // Relative paths break below the site root, so this page uses the full address.
        put(
            "404.html",
            format!(
                "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><meta name=\"robots\" content=\"noindex\"><title>Page not found · {0}</title><link rel=\"stylesheet\" href=\"{1}site.css\"></head><body><main class=\"hero missing\"><div class=\"wrap\"><h1>This page moved or was removed</h1><p class=\"lede\">Browse everything currently available from {0}.</p><div class=\"acts\"><a class=\"btn\" href=\"{1}\">Go to {0}</a></div></div></main></body></html>\n",
                escape(self.name),
                escape(url)
            )
            .as_bytes(),
        )?;
        Ok(())
    }
}

fn qr_block(base: &str, text: &str) -> String {
    format!(
        "<div class=\"qr\"><img src=\"{base}qr.svg\" width=\"172\" height=\"172\" alt=\"QR code for this page\" loading=\"lazy\"><p>{text}</p></div>"
    )
}

fn qr(url: &str) -> Result<String> {
    Ok(qrcode::QrCode::new(url)?
        .render::<qrcode::render::svg::Color>()
        .quiet_zone(false)
        .min_dimensions(172, 172)
        .build())
}

/// The title the app derives for a standalone audio repository.
pub fn repository_title(repo: &str) -> String {
    let words: Vec<String> = repo
        .rsplit('/')
        .next()
        .unwrap_or(repo)
        .split(['-', '_', '.'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            let first = chars.next().unwrap().to_uppercase().to_string();
            first + chars.as_str()
        })
        .collect();
    if words.is_empty() {
        repo.into()
    } else {
        words.join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample(dir: &Path, id: &str, kind: &str, store: Value) -> Project {
        Project {
            meta: json!({"id":id,"kind":kind,"name":format!("Name {id}"),"version":"1.2.0","size":2_400_000,"store":store}),
            dir: dir.into(),
        }
    }

    #[test]
    fn bundle_preserves_media_and_keeps_project_links_independent() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let projects = [sample(temp.path(), "demo", "manga", json!({}))];
        let additional = additional_stores(&json!({"additionalStores":[
            {"name":"Books & more","url":"https://example.org/books/index.json?a=1&b=2","iconUrl":"https://icons.example.org/books.png","media":["manga"]},
            {"name":"Shows","url":"https://example.org/shows/index.json","iconUrl":"https://icons.example.org/shows.png","media":["video"]}
        ]}))?;
        let mut site = Site {
            repo: "example/library",
            name: "Library",
            description: "",
            discord: None,
            icon: None,
            projects: &projects,
            standalone: false,
            local: false,
            additional: &additional,
        };
        let (href, label, rows) = site.bundle();
        assert_eq!(label, "Add all 3 stores");
        assert!(rows.contains("Books &amp; more"));
        assert_eq!(rows.matches("data-copy=").count(), 3);
        let link = Url::parse(&href.replace("&amp;", "&"))?;
        assert_eq!(link.host_str(), Some("add-repos"));
        assert!(!link.query_pairs().any(|(key, _)| key == "creation"));
        for (kind, count) in [("mangaUrl", 2), ("videoUrl", 2), ("novelUrl", 1)] {
            let items = link
                .query_pairs()
                .filter(|(k, _)| k == kind)
                .map(|(_, v)| v)
                .collect::<Vec<_>>();
            assert_eq!(items.len(), count);
            assert!(items[0].ends_with("/library/releases/latest/download/store.mns"));
            if count == 2 {
                assert_eq!(
                    items[1],
                    additional[usize::from(kind == "videoUrl")].index.as_str()
                );
            }
        }
        let page = site.storefront("https://example.org/");
        assert!(page.contains(&rows) && page.contains(&href));
        assert!(page.contains("img-src 'self' https://icons.example.org"));
        assert!(
            site.deep_link(Some(&projects[0]))
                .contains("creation=example%2Flibrary&amp;project=demo")
        );
        site.additional = &[];
        assert_eq!(site.bundle().0, site.deep_link(None));
        Ok(())
    }

    #[test]
    fn invalid_extra_stores_are_rejected() {
        let valid = json!({"name":"Extra","url":"https://example.org/index.json","iconUrl":"https://example.org/a.png","media":["video"]});
        for (key, bad) in [
            ("url", json!("http://example.org")),
            ("iconUrl", json!("javascript:alert(1)")),
            ("iconUrl", json!("https://*.example.org/avatar")),
            ("media", json!(["other"])),
            ("media", json!([])),
        ] {
            let mut item = valid.clone();
            item[key] = bad;
            assert!(additional_stores(&json!({"additionalStores":[item]})).is_err());
        }
        assert!(additional_stores(&json!({"additionalStores":[valid,valid]})).is_err());
    }

    #[test]
    fn publisher_text_cannot_inject_markup() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let bad = "<script>alert(1)</script>\" onload='x'";
        let projects = [
            sample(
                temp.path(),
                "cards",
                "flashcards",
                json!({"title":bad,"subtitle":bad,"description":bad,"notes":bad,"front":bad,"back":bad,"language":bad}),
            ),
            sample(temp.path(), "voices", "audio", json!({})),
        ];
        let site = Site {
            repo: "example/library",
            name: bad,
            description: bad,
            discord: Some("https://discord.gg/willow"),
            additional: &[],
            icon: None,
            projects: &projects,
            standalone: false,
            local: false,
        };
        let out = temp.path().join("site");
        site.build(&out, "https://example.github.io/library/")?;
        for page in ["index.html", "projects/cards/index.html", "404.html"] {
            let html = fs::read_to_string(out.join(page))?;
            assert!(!html.contains("<script>alert") && !html.contains("\" onload"));
        }
        let html = fs::read_to_string(out.join("projects/cards/index.html"))?;
        assert!(html.contains("creation=example%2Flibrary&amp;project=cards"));
        assert!(html.contains("<a href=\"https://discord.gg/willow\">Discord</a>"));
        assert!(html.contains(
            "og:image\" content=\"https://example.github.io/library/projects/cards/share.png"
        ));
        assert!(!html.contains("src=\"http"));
        Ok(())
    }

    #[test]
    fn assets_stay_inside_the_release_directory() -> Result<()> {
        let temp = tempfile::tempdir()?;
        fs::write(temp.path().join("store-icon-1.png"), b"x")?;
        fs::write(temp.path().join("secret.txt"), b"x")?;
        for (name, count) in [
            ("store-icon-1.png", 1),
            ("secret.txt", 0),
            ("../secret.txt", 0),
            ("store-/../secret.txt", 0),
        ] {
            let p = sample(temp.path(), "a", "audio", json!({"icon":{"file":name}}));
            assert_eq!(p.assets("icon").len(), count, "{name}");
        }
        Ok(())
    }

    #[test]
    fn a_standalone_project_is_the_front_page() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let projects = [sample(temp.path(), "audio", "audio", json!({}))];
        let site = Site {
            repo: "example/daily-voices",
            name: "Daily Voices",
            description: "",
            discord: None,
            additional: &[],
            icon: None,
            projects: &projects,
            standalone: true,
            local: false,
        };
        let out = temp.path().join("site");
        site.build(&out, "https://example.github.io/daily-voices/")?;
        let html = fs::read_to_string(out.join("index.html"))?;
        assert!(html.contains("Install in Manatan") && !html.contains("&amp;project="));
        assert!(!out.join("projects/audio/index.html").exists());
        assert_eq!(repository_title("example/daily-voices"), "Daily Voices");
        Ok(())
    }

    #[test]
    fn readable_dates_and_sizes() {
        assert_eq!(date(0).0, "1970-01-01");
        assert_eq!(date(1_709_164_800).1, "29 Feb 2024");
        assert_eq!(bytes(2_400_000), "2.4 MB");
        assert_eq!(bytes(5 << 30), "5.4 GB");
        assert_eq!(thousands(1_234_567), "1,234,567");
    }
}
