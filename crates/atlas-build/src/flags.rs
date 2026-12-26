//! Flags from Wikimedia Commons.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;

use anyhow::{Context, Result};
use serde::Deserialize;

use crate::http;

#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    url: String,
    /// Set when the licence asks for attribution.
    credit: Option<String>,
    sha1: String,
}

pub struct Flag {
    pub png: Vec<u8>,
    pub credit: Option<String>,
    /// Of the file on Commons, which changes when somebody uploads another picture.
    pub sha1: String,
}

const API: &str = "https://commons.wikimedia.org/w/api.php";
/// One of the widths Wikimedia keeps ready.
const WIDTH: &str = "250";
const BATCH: usize = 45;

/// Fetches flags by the file names Wikidata gives, keyed by those names.
pub fn fetch(files: &[String], cache: &Path) -> Result<HashMap<String, Flag>> {
    let names: Vec<String> =
        files.iter().map(|f| file_name(f)).collect::<BTreeSet<_>>().into_iter().collect();
    let mut images = HashMap::new();
    for batch in names.chunks(BATCH) {
        let titles = batch.iter().map(|n| format!("File:{n}")).collect::<Vec<_>>().join("|");
        let json = http::daily(&format!("{API} sha1 {titles}"), cache, || {
            http::send(|| {
                let form = [
                    ("action", "query"),
                    ("format", "json"),
                    ("prop", "imageinfo"),
                    ("iiprop", "url|sha1|extmetadata"),
                    ("iiextmetadatafilter", "LicenseShortName|Artist"),
                    ("iiurlwidth", WIDTH),
                    ("titles", titles.as_str()),
                ];
                http::agent().post(API).send_form(form)
            })
            .context("asking Wikimedia Commons")
        })?;
        images.extend(parse(&json)?);
    }
    let wanted: Vec<(&String, &Image)> =
        files.iter().filter_map(|f| Some((f, images.get(&file_name(f))?))).collect();
    let flags = http::parallel(&wanted, 3, |(file, image)| {
        let png = http::daily(&image.url, cache, || http::get(&image.url))?;
        anyhow::ensure!(png.starts_with(b"\x89PNG"), "{} is not a PNG image", image.url);
        Ok(((*file).clone(), Flag { png, credit: image.credit.clone(), sha1: image.sha1.clone() }))
    })?;
    Ok(flags.into_iter().collect())
}

#[derive(Deserialize)]
struct Answer {
    query: Query,
}

#[derive(Deserialize)]
struct Query {
    pages: HashMap<String, Page>,
}

#[derive(Deserialize)]
struct Page {
    title: String,
    #[serde(default)]
    imageinfo: Vec<Info>,
}

#[derive(Deserialize)]
struct Info {
    thumburl: Option<String>,
    #[serde(default)]
    sha1: String,
    #[serde(default)]
    extmetadata: HashMap<String, Meta>,
}

#[derive(Deserialize)]
struct Meta {
    value: serde_json::Value,
}

fn parse(json: &[u8]) -> Result<HashMap<String, Image>> {
    let answer: Answer = serde_json::from_slice(json).context("reading Commons' answer")?;
    let mut out = HashMap::new();
    for page in answer.query.pages.into_values() {
        let Some(info) = page.imageinfo.into_iter().next() else { continue };
        let meta = |k: &str| {
            info.extmetadata
                .get(k)
                .and_then(|m| m.value.as_str())
                .map(plain_text)
                .unwrap_or_default()
        };
        let licence = meta("LicenseShortName");
        let lower = licence.to_lowercase();
        let free = ["public domain", "cc0", "pd"].iter().any(|l| lower.starts_with(l));
        let attribution = (lower.starts_with("cc by") || lower.starts_with("ogl"))
            && !lower.contains("nc")
            && !lower.contains("nd");
        if let (Some(url), true) = (info.thumburl, free || attribution) {
            let credit = (!free).then(|| match meta("Artist") {
                artist if artist.is_empty() => format!("Wikimedia Commons, {licence}"),
                artist => format!("{artist}, {licence}"),
            });
            let image = Image { url, credit, sha1: info.sha1 };
            out.insert(page.title.trim_start_matches("File:").to_string(), image);
        }
    }
    Ok(out)
}

/// Strips tags and the few entities Commons uses.
fn plain_text(html: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    let out = out.replace("&amp;", "&").replace("&quot;", "\"").replace("&#039;", "'");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Undoes percent-encoding and underscores, giving the title Commons uses.
pub fn file_name(encoded: &str) -> String {
    let bytes = encoded.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let hex = encoded.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok());
        match (bytes[i], hex) {
            (b'%', Some(byte)) => {
                out.push(byte);
                i += 2;
            }
            (b'_', _) => out.push(b' '),
            (byte, _) => out.push(byte),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_thumbnails_and_licences() {
        let json = r#"{"query":{"normalized":[{"from":"File:Flag_of_A.svg","to":"File:Flag of A.svg"}],
          "pages":{"1":{"title":"File:Flag of A.svg","imageinfo":[{"thumburl":"https://x/a.png","sha1":"a1",
            "extmetadata":{"LicenseShortName":{"value":"Public domain"}}}]},
          "2":{"title":"File:Flag of B.svg","imageinfo":[{"thumburl":"https://x/b.png",
            "extmetadata":{"LicenseShortName":{"value":"CC BY-SA 3.0"},"Artist":{"value":"<a href=\"x\">Ann &amp; Bo</a>"}}}]},
          "3":{"title":"File:Flag of C.svg","imageinfo":[{"thumburl":"https://x/c.png",
            "extmetadata":{"LicenseShortName":{"value":"Fair use"}}}]},
          "4":{"title":"File:Flag of D.svg","imageinfo":[{"thumburl":"https://x/d.png",
            "extmetadata":{"LicenseShortName":{"value":"OGL-om 1.0"}}}]},
          "-1":{"title":"File:Gone.svg","missing":""}}}}"#;
        let found = parse(json.as_bytes()).unwrap();
        let a = Image { url: "https://x/a.png".into(), credit: None, sha1: "a1".into() };
        assert_eq!(found["Flag of A.svg"], a);
        assert_eq!(found["Flag of B.svg"].credit.as_deref(), Some("Ann & Bo, CC BY-SA 3.0"));
        assert_eq!(found["Flag of D.svg"].credit.as_deref(), Some("Wikimedia Commons, OGL-om 1.0"));
        assert_eq!(found.len(), 3, "unclear licences are left out");
    }

    #[test]
    fn file_names_are_decoded() {
        assert_eq!(file_name("Flag%20of%20Cura%C3%A7ao.svg"), "Flag of Curaçao.svg");
        assert_eq!(file_name("Flag_of_A.svg"), "Flag of A.svg");
    }
}
