//! Draw the same generated covers as the app, plus the social sharing images.
use anyhow::{Context, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{
    fmt::Write,
    path::Path,
    sync::{Arc, LazyLock},
};

const REGULAR: &[u8] = include_bytes!("../assets/figtree-500.ttf");
const HEAVY: &[u8] = include_bytes!("../assets/figtree-800.ttf");

/// Matches the seeded generator used by the app so a project keeps one cover.
struct Random(u64);
impl Random {
    fn new(seed: u64) -> Self {
        let mut n = seed;
        n = (!n).wrapping_add(n << 21);
        n ^= n >> 24;
        n = n.wrapping_mul(265);
        n ^= n >> 14;
        n = n.wrapping_mul(21);
        n ^= n >> 28;
        n = n.wrapping_add(n << 31);
        let mut random = Self(if n == 0 { 0x5a17 } else { n });
        for _ in 0..4 {
            random.step();
        }
        random
    }
    fn step(&mut self) -> u64 {
        self.0 = 0xffff_da61u64
            .wrapping_mul(self.0 & 0xffff_ffff)
            .wrapping_add(self.0 >> 32);
        self.0 & 0xffff_ffff
    }
    fn next(&mut self) -> f64 {
        let high = self.step() & ((1 << 26) - 1);
        let low = self.step() & ((1 << 27) - 1);
        ((high << 27) + low) as f64 / (1u64 << 53) as f64
    }
}

pub struct Cover<'a> {
    pub repo: &'a str,
    pub kind: &'a str,
    pub id: &'a str,
    pub title: &'a str,
    /// A standalone audio repository has no separate project ID.
    pub standalone: bool,
}

pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c if c.is_control() && c != '\n' && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}

impl Cover<'_> {
    fn seed(&self) -> u64 {
        let key = match self.kind {
            "audio" if self.standalone => format!("audio:{}", self.repo.to_lowercase()),
            "audio" => format!("audio:{}:{}", self.repo.to_lowercase(), self.id),
            "dictionary" => format!("dictionary:{}:{}", self.repo.to_lowercase(), self.id),
            "flashcards" => format!("flashcards:{}", self.id),
            _ => format!("manatan:{}", self.id),
        };
        format!("{}/{key}", self.repo)
            .encode_utf16()
            .fold(17, |h, b| (h * 31 + u64::from(b)) & 0x7fff_ffff)
    }

    /// Contents for a 400 by 200 drawing. IDs are prefixed for reuse in one SVG.
    fn body(&self, prefix: &str) -> String {
        let seed = self.seed();
        let mut rand = Random::new(seed);
        let hue = match self.kind {
            "audio" => 181,
            "flashcards" => 271,
            "novel" => 27,
            "video" => 341,
            "dictionary" => 150,
            _ => 215,
        };
        let shift = (seed % 37) as i32 - 18;
        let color = |h: i32, s: f64, v: f64| {
            let h = f64::from((hue + h + shift).rem_euclid(360)) / 60.0;
            let channel = |n: f64| {
                let k = (n + h) % 6.0;
                let c = v - v * s * k.min(4.0 - k).clamp(0.0, 1.0);
                (c * 255.0).round() as u8
            };
            format!(
                "#{:02x}{:02x}{:02x}",
                channel(5.0),
                channel(3.0),
                channel(1.0)
            )
        };
        let mut o = String::new();
        // Writing to a String cannot fail.
        macro_rules! w { ($($t:tt)*) => { let _ = write!(o, $($t)*); } }
        w!(
            r##"<linearGradient id="{prefix}g" gradientUnits="userSpaceOnUse" x1="0" y1="200" x2="400" y2="0"><stop stop-color="{}"/><stop offset=".5" stop-color="{}"/><stop offset="1" stop-color="{}"/></linearGradient><path fill="url(#{prefix}g)" d="M0 0h400v200H0z"/><g fill="#fff">"##,
            color(26, 0.87, 0.19),
            color(10, 0.83, 0.58),
            color(-12, 0.66, 0.97)
        );
        for _ in 0..65 {
            let (x, y, r, a) = (
                rand.next() * 400.0,
                rand.next() * 180.0,
                rand.next() * 1.1,
                rand.next() * 0.55,
            );
            w!(r#"<circle cx="{x:.1}" cy="{y:.1}" r="{r:.2}" opacity="{a:.2}"/>"#);
        }
        w!("</g>");
        match self.kind {
            "audio" => {
                w!(r##"<g fill="none" stroke="#fff" stroke-width=".8" opacity=".18">"##);
                for i in 0..8 {
                    w!(r#"<circle cx="282" cy="88" r="{}"/>"#, 34 + i * 13);
                }
                w!(
                    r#"</g><g fill="none" stroke="{}" stroke-width=".95" stroke-opacity=".32">"#,
                    color(-26, 0.46, 1.0)
                );
                for layer in 0..28 {
                    let layer = f64::from(layer);
                    w!(r#"<path d="M"#);
                    for x in (0..=400).step_by(5) {
                        let x = f64::from(x);
                        let y = 110.0
                            + layer * 2.1
                            + (x * 0.029 + layer * 0.073).sin() * 32.0
                            + (x * 0.053 + seed as f64).sin() * 11.0;
                        w!("{x} {y:.1} ");
                    }
                    w!(r#""/>"#);
                }
                w!(r#"</g><g stroke-width="3.6" stroke-linecap="round">"#);
                for i in -13..=13 {
                    let i = f64::from(i);
                    let h = 4.0 + (-i * i / 65.0).exp() * (18.0 + rand.next() * 45.0);
                    let x = 282.0 + i * 5.8;
                    let t = rand.next();
                    let mix = |from: f64| (from + (255.0 - from) * t).round() as u8;
                    w!(
                        r##"<path stroke="#{:02x}ff{:02x}" d="M{x:.1} {:.1}V{:.1}"/>"##,
                        mix(188.0),
                        mix(223.0),
                        87.0 - h,
                        87.0 + h
                    );
                }
                w!("</g>");
            }
            "flashcards" => {
                w!(r##"<g fill="none" stroke="#fff" stroke-width=".5" opacity=".24">"##);
                for i in 0..5 {
                    w!(
                        r#"<ellipse cx="284" cy="96" rx="{}" ry="{}"/>"#,
                        130 + i * 24,
                        81.0 + f64::from(i) * 12.5
                    );
                }
                w!("</g>");
                let fills = [color(22, 0.6, 0.9), "#ff9c65".into(), "#fff3da".into()];
                for (i, fill) in fills.iter().enumerate() {
                    let n = i as f64;
                    w!(
                        r##"<g transform="translate({} {}) rotate({:.1})"><rect x="-47" y="-55" width="94" height="124" rx="14" opacity=".12"/><rect x="-46" y="-59" width="92" height="124" rx="12" opacity=".16"/><rect x="-46" y="-62" width="92" height="124" rx="12" fill="{fill}"/>"##,
                        244 + i * 29,
                        95 - i * 3,
                        (-0.38 + n * 0.32f64).to_degrees()
                    );
                    if i == 2 {
                        let first = self.title.chars().find(|c| !c.is_whitespace());
                        w!(
                            r#"<text text-anchor="middle" y="14" font-family="Figtree,system-ui,sans-serif" font-weight="800" font-size="52" fill="{}">{}</text><rect x="-18" y="35" width="36" height="4" rx="2" fill="{}"/>"#,
                            color(8, 0.78, 0.6),
                            escape(&first.unwrap_or('M').to_uppercase().to_string()),
                            color(10, 0.4, 0.86)
                        );
                    }
                    w!("</g>");
                }
            }
            _ => {
                w!(
                    r##"<g fill="#fff"><circle cx="276" cy="73" r="80" opacity=".12"/><circle cx="276" cy="73" r="57" opacity=".24"/></g><circle cx="276" cy="73" r="44" fill="#ffd59c"/>"##
                );
                for i in 0..4 {
                    let n = f64::from(i);
                    w!(
                        r#"<path fill="{}" d="M0 200"#,
                        color(7 + i * 3, 0.65 + n * 0.08, 0.62 - n * 0.125)
                    );
                    for x in (0..=400).step_by(3) {
                        let x = f64::from(x);
                        let y = 112.0
                            + 17.0 * n
                            + 22.0 * (x * 0.024 + seed as f64 + n).sin()
                            + 8.0 * (x * 0.067 + n * 1.7).cos()
                            + rand.next() * 4.0;
                        w!("L{x} {y:.1}");
                    }
                    w!(r#"L400 200z"/>"#);
                }
                w!(r#"<path fill="{}" d=""#, color(22, 0.84, 0.16));
                for _ in 0..55 {
                    let x = rand.next() * 400.0;
                    let h = 12.0 + rand.next() * 62.0 + ((x - 220.0) / 220.0).powi(2) * 47.0;
                    for j in 0..4 {
                        let j = f64::from(j);
                        let (y, half) = (197.0 - h + j * h * 0.19, h * (0.065 + j * 0.027));
                        w!(
                            "M{x:.1} {y:.1}l{:.1} {:.1}h{:.1}z",
                            -half,
                            h * 0.45,
                            half * 2.0
                        );
                    }
                }
                w!(
                    r##""/><path fill="none" stroke="#fff" stroke-opacity=".7" stroke-width="1.5" d=""##
                );
                for _ in 0..4 {
                    let (x, y) = (160.0 + rand.next() * 80.0, 25.0 + rand.next() * 42.0);
                    w!("M{:.1} {:.1}q4 -1 7 3q3 -6 7 -5", x - 7.0, y - 3.0);
                }
                w!(r#""/>"#);
            }
        }
        o
    }

    pub fn svg(&self, square: bool) -> String {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{} 0 {} 200">{}</svg>"#,
            if square { 162 } else { 0 },
            if square { 200 } else { 400 },
            self.body("")
        )
    }
}

/// An illustration for a share image. Publisher artwork wins over the default.
pub enum Art<'a> {
    Generated(Cover<'a>),
    File(&'a Path),
}

fn picture(art: &Art, prefix: &str, w: u32, h: u32) -> Result<String> {
    Ok(match art {
        Art::Generated(cover) => format!(
            r#"<svg width="{w}" height="{h}" viewBox="0 0 400 200" preserveAspectRatio="xMidYMid slice">{}</svg>"#,
            cover.body(prefix)
        ),
        Art::File(path) => format!(
            r#"<image width="{w}" height="{h}" preserveAspectRatio="xMidYMid slice" href="data:image/png;base64,{}"/>"#,
            STANDARD.encode(std::fs::read(path)?)
        ),
    })
}

/// Approximate advance widths. Wide scripts occupy a full em.
fn width(text: &str) -> f64 {
    text.chars()
        .map(|c| match c {
            'i' | 'j' | 'l' | 't' | 'f' | 'r' | ' ' | '.' | ',' | '\'' | 'I' => 0.32,
            'm' | 'w' | 'M' | 'W' => 0.88,
            c if c.is_uppercase() => 0.66,
            c if (c as u32) < 0x1100 => 0.54,
            _ => 1.0,
        })
        .sum()
}

fn wrap(text: &str, size: f64, max: f64, lines: usize) -> Vec<String> {
    let limit = max / size;
    let mut rows = vec![String::new()];
    let mut words = text.split_whitespace().peekable();
    while let Some(word) = words.next() {
        // Scripts without spaces and long identifiers can break anywhere.
        let pieces: Vec<String> = if width(word) > limit {
            word.chars().map(String::from).collect()
        } else {
            vec![word.into()]
        };
        for (i, piece) in pieces.iter().enumerate() {
            let count = rows.len();
            let row = rows.last_mut().unwrap();
            let gap = if i == 0 && !row.is_empty() { " " } else { "" };
            if row.is_empty() || width(row) + width(gap) + width(piece) <= limit {
                row.push_str(gap);
                row.push_str(piece);
            } else if count < lines {
                rows.push(piece.clone());
            } else {
                while !row.is_empty() && width(row) + 0.8 > limit {
                    row.pop();
                }
                *row = format!("{}…", row.trim_end());
                return rows;
            }
        }
        if words.peek().is_none() {
            break;
        }
    }
    rows
}

static FONTS: LazyLock<Arc<resvg::usvg::fontdb::Database>> = LazyLock::new(|| {
    let mut fonts = resvg::usvg::fontdb::Database::new();
    fonts.load_font_data(REGULAR.to_vec());
    fonts.load_font_data(HEAVY.to_vec());
    // Titles can use any script. Fall back to the publisher's installed fonts.
    fonts.load_system_fonts();
    Arc::new(fonts)
});

/// Render a 1200 by 630 image. Messaging apps do not accept SVG previews.
pub fn social(title: &str, text: &str, label: &str, art: &[Art]) -> Result<Vec<u8>> {
    let single = art.len() == 1;
    let mut pictures = String::new();
    // Show one full cover, or fan up to three covers from a multi-project store.
    let spots: &[(i32, i32, u32, f64)] = if single {
        &[(618, 178, 610, -4.0)]
    } else {
        &[
            (792, 30, 470, 7.0),
            (806, 372, 470, -6.0),
            (650, 186, 540, -3.0),
        ]
    };
    for (i, (item, (x, y, w, turn))) in art
        .iter()
        .rev()
        .zip(spots[spots.len() - art.len().min(spots.len())..].iter())
        .enumerate()
    {
        let h = w / 2;
        let _ = write!(
            pictures,
            r#"<g transform="translate({x} {y}) rotate({turn})"><rect x="6" y="18" width="{w}" height="{h}" rx="30" opacity=".3"/><clipPath id="c{i}"><rect width="{w}" height="{h}" rx="28"/></clipPath><g clip-path="url(#c{i})">{}</g></g>"#,
            picture(item, &format!("p{i}"), *w, h)?
        );
    }
    let mut size = 84.0;
    while size > 56.0 && wrap(title, size, 540.0, 9).len() > 3 {
        size -= 7.0;
    }
    let heading = wrap(title, size, 540.0, 3);
    let copy = wrap(text, 30.0, 520.0, 4);
    let tall = heading.len() as f64 * size * 1.04 + 26.0 + copy.len() as f64 * 41.0;
    let mut y = (586.0 - tall) / 2.0 + size * 0.8 - 10.0;
    let mut words = String::new();
    for line in &heading {
        let _ = write!(
            words,
            r##"<text x="68" y="{y:.0}" font-size="{size}" font-weight="800" letter-spacing="-2" fill="#fff">{}</text>"##,
            escape(line)
        );
        y += size * 1.04;
    }
    y += 32.0 - size * 0.38;
    for line in &copy {
        let _ = write!(
            words,
            r##"<text x="70" y="{y:.0}" font-size="30" font-weight="500" fill="#d3daea">{}</text>"##,
            escape(line)
        );
        y += 41.0;
    }
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="630" font-family="Figtree"><path fill="#12161f" d="M0 0h1200v630H0z"/>{pictures}{words}<text x="70" y="572" font-size="25" font-weight="800" fill="#9cc8ff">{}</text></svg>"##,
        escape(label)
    );
    let options = resvg::usvg::Options {
        fontdb: FONTS.clone(),
        ..Default::default()
    };
    let tree = resvg::usvg::Tree::from_str(&svg, &options)?;
    let mut pixels = resvg::tiny_skia::Pixmap::new(1200, 630).context("Cannot draw share image")?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::default(),
        &mut pixels.as_mut(),
    );
    Ok(pixels.encode_png()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Values printed by the generator in the app's runtime.
    #[test]
    fn covers_use_the_same_sequence_as_the_app() {
        for (seed, expected) in [
            (1, [0.5785012864412081, 0.25563430262583553]),
            (1234567, [0.5939926252836359, 0.030066788501746267]),
            (0x7ffffff1, [0.3103922331665183, 0.47139956262106875]),
        ] {
            let mut random = Random::new(seed);
            assert_eq!([random.next(), random.next()], expected);
        }
    }

    #[test]
    fn share_images_render_for_every_kind_and_script() -> Result<()> {
        for kind in ["manga", "video", "novel", "flashcards", "audio"] {
            let cover = |id| Cover {
                repo: "example/library",
                kind,
                id,
                title: "<雪>",
                standalone: false,
            };
            let art = [Art::Generated(cover("a")), Art::Generated(cover("b"))];
            let png = social(
                "<雪> & \"a very long title that keeps going\"",
                "",
                "x",
                &art,
            )?;
            assert_eq!(&png[1..4], b"PNG");
            assert_ne!(cover("a").svg(true), cover("b").svg(true));
        }
        Ok(())
    }

    #[test]
    fn long_titles_wrap_and_end_with_an_ellipsis() {
        let rows = wrap(&"雪".repeat(200), 60.0, 540.0, 3);
        assert_eq!(rows.len(), 3);
        assert!(rows[2].ends_with('…'));
        assert_eq!(wrap("Short title", 60.0, 540.0, 3), ["Short title"]);
    }
}
