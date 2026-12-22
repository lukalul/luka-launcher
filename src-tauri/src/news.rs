//! The pictures of the News page. The signed list names each one with its address, SHA-256 and size; the window itself
//! may load nothing from the web, so a picture is downloaded once, checked, kept in `news/` and handed over as data.

use crate::util::{self, Algo, Res};
use base64::Engine;
use serde_json::Value;
use std::path::PathBuf;

const SITE: &str = "https://client.luka.wtf/changelog/";
const LARGEST: u64 = 1024 * 1024;

pub struct Picture {
    pub url: String,
    pub sha256: String,
    kind: &'static str,
}

/// Only luka's own pictures, with a hash that is safe as a file name.
pub fn picture(entry: &Value) -> Option<Picture> {
    let (url, sha256) = (util::s(&entry["url"]), util::s(&entry["sha256"]).to_lowercase());
    // a test list from this PC names its pictures there too (dev.rs)
    let rest = url.strip_prefix(SITE).or_else(|| if crate::dev::loopback(&url) { url.split_once("/changelog/").map(|(_, r)| r) } else { None })?;
    let kind = if rest.ends_with(".jpg") {
        "jpeg"
    } else if rest.ends_with(".webp") {
        "webp"
    } else {
        return None;
    };
    let plain = !rest.contains("..") && rest.bytes().all(|b| b.is_ascii_alphanumeric() || b"/.-".contains(&b));
    let hash = sha256.len() == 64 && sha256.bytes().all(|b| b.is_ascii_hexdigit());
    let size = entry["size"].as_u64().unwrap_or(0);
    (plain && hash && size > 0 && size <= LARGEST).then_some(Picture { url, sha256, kind })
}

fn all(list: &Value) -> impl Iterator<Item = (&Value, &Value)> {
    util::arr(&list["changelog"]).iter().flat_map(|r| util::arr(&r["pictures"]).iter().map(move |p| (r, p)))
}

fn find(list: &Value, version: &str, note: u64) -> Option<Picture> {
    all(list).find(|(r, p)| r["version"].as_str() == Some(version) && p["note"].as_u64() == Some(note)).and_then(|(_, p)| picture(p))
}

fn dir() -> PathBuf {
    util::root().join("news")
}

/// The picture of one note as a `data:` address.
pub fn load(list: &Value, version: &str, note: u64) -> Res<String> {
    let p = find(list, version, note).ok_or("No picture for this note")?;
    let file = dir().join(&p.sha256);
    if !util::hash_matches(&file, &p.sha256, Algo::Sha256) {
        util::download(&p.url, &file, &p.sha256, Algo::Sha256, false, &mut |_, _| {})?;
        tidy(list);
    }
    let bytes = std::fs::read(&file).map_err(|e| e.to_string())?;
    Ok(format!("data:image/{};base64,{}", p.kind, base64::engine::general_purpose::STANDARD.encode(bytes)))
}

/// Pictures of releases that are no longer on the list go.
fn tidy(list: &Value) {
    let keep: Vec<String> = all(list).filter_map(|(_, p)| picture(p)).map(|p| p.sha256).collect();
    for entry in std::fs::read_dir(dir()).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.len() == 64 && !keep.contains(&name) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn entry(url: &str, sha: &str, size: u64) -> Value {
        json!({ "note": 1, "alt": "x", "url": url, "sha256": sha, "size": size })
    }

    #[test]
    fn only_lukas_own_pictures() {
        let sha = "ab".repeat(32);
        let good = "https://client.luka.wtf/changelog/4.0.0/pack-maker.jpg";
        assert!(picture(&entry(good, &sha, 1000)).is_some());
        for url in [
            "http://client.luka.wtf/changelog/4.0.0/a.jpg",
            "https://client.luka.wtf.example.com/changelog/a.jpg",
            "https://client.luka.wtf/changelog/../a.jpg",
            "https://client.luka.wtf/changelog/a.svg",
            "https://client.luka.wtf/changelog/a.jpg?x=.jpg",
            "http://127.0.0.1.example.com/changelog/a.jpg",
            "http://127.0.0.1:8797/other/a.jpg",
            "",
        ] {
            assert!(picture(&entry(url, &sha, 1000)).is_none(), "{url}");
        }
        assert!(picture(&entry("http://127.0.0.1:8797/changelog/4.0.0/a.jpg", &sha, 1000)).is_some());
        assert!(picture(&entry(good, "..\\..\\x", 1000)).is_none());
        assert!(picture(&entry(good, &sha, LARGEST + 1)).is_none());
        assert!(picture(&entry(good, &sha, 0)).is_none());
    }

    #[test]
    fn finds_the_note_of_the_right_release() {
        let sha = "cd".repeat(32);
        let url = "https://client.luka.wtf/changelog/4.0.0/fps.webp";
        let list = json!({ "changelog": [{ "version": "4.0.0", "notes": ["a", "b"], "pictures": [entry(url, &sha, 5)] }, { "version": "3.4.2", "notes": ["c"] }] });
        assert_eq!(find(&list, "4.0.0", 1).unwrap().url, url);
        assert!(find(&list, "4.0.0", 0).is_none());
        assert!(find(&list, "3.4.2", 1).is_none());
    }

    #[test]
    fn the_page_gets_headings_and_pictures_also_from_older_lists() {
        let sha = "ef".repeat(32);
        let list = json!({ "changelog": [
            { "version": "4.0.0", "notes": ["a", "b"], "sections": [{ "title": "Highlights", "count": 1 }, { "title": "Fixed", "count": 1 }],
              "pictures": [entry("https://client.luka.wtf/changelog/4.0.0/a.jpg", &sha, 5), entry("https://example.com/a.jpg", &sha, 5)] },
            { "version": "3.4.2", "notes": ["c"] }
        ] });
        let view = crate::manifest::view(&list, false);
        assert_eq!(view.changelog[0].sections.len(), 2);
        assert_eq!(view.changelog[0].pictures.len(), 1);
        assert_eq!(view.changelog[1].notes, ["c"]);
        assert!(view.changelog[1].sections.is_empty() && view.changelog[1].pictures.is_empty());
    }

    /// `LUKA_TEST_NEWS=<changelog as JSON>` with `LUKA_HOME=<scratch folder>` whose `news/` holds the pictures; skipped when absent.
    #[test]
    fn loads_every_picture_of_a_real_list() {
        let Ok(path) = std::env::var("LUKA_TEST_NEWS") else { return };
        let list: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let mut count = 0;
        for (r, p) in all(&list) {
            let data = load(&list, r["version"].as_str().unwrap(), p["note"].as_u64().unwrap()).unwrap();
            assert!(data.starts_with("data:image/jpeg;base64,/9j/"));
            count += 1;
        }
        println!("{count} pictures");
        assert!(count > 0);
    }
}
