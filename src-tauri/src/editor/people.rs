//! Other names and skins for the players in a recording, and who is not drawn. It only changes the video: the recording
//! and every account stay as they are.
//!
//! The page sends the changes of a clip along with its look options, as `cast.0.who`, `cast.0.name`, `cast.0.skin`,
//! `cast.0.slim`, `cast.0.hide` ... and `cast.hide`. A clip without changes sends none of them, so its preview copy keeps
//! the name it always had. Skins are kept in `<editor>/skins`, named by their content; a project only holds that name.

use crate::skins;
use crate::util::{self, Res};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const MAX_FILE: u64 = 4 << 20;

fn folder() -> PathBuf {
    super::dir().join("skins")
}

/// Only names this file gave out, whatever a project file says.
fn skin_file(folder: &Path, name: &str) -> Option<PathBuf> {
    let hash = name.strip_suffix(".png")?;
    (hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit())).then(|| folder.join(name))
}

/// The part of a clip's look that is about its players.
pub fn part(look: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    look.iter().filter(|(k, _)| k.starts_with("cast.")).map(|(k, v)| (k.clone(), v.clone())).collect()
}

/// The same in the words of SubFrame's render job, for the one clip a job has.
pub fn job_keys(look: &BTreeMap<String, String>) -> Res<BTreeMap<String, String>> {
    keys_in(&folder(), look)
}

fn keys_in(folder: &Path, look: &BTreeMap<String, String>) -> Res<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    let mut n = 0;
    while let Some(who) = look.get(&format!("cast.{n}.who")) {
        let to = format!("clip.0.cast.{n}");
        out.insert(format!("{to}.who"), who.clone());
        for k in ["name", "slim", "hide"] {
            if let Some(v) = look.get(&format!("cast.{n}.{k}")) {
                out.insert(format!("{to}.{k}"), v.clone());
            }
        }
        if let Some(skin) = look.get(&format!("cast.{n}.skin")) {
            let file = skin_file(folder, skin).filter(|f| f.is_file()).ok_or_else(|| format!("The new skin of {who} is not there any more. Choose it again under Players."))?;
            out.insert(format!("{to}.skin"), file.display().to_string());
        }
        n += 1;
    }
    if n > 0 {
        out.insert("clip.0.cast".into(), n.to_string());
    }
    if let Some(groups) = look.get("cast.hide") {
        out.insert("clip.0.hide".into(), groups.clone());
    }
    Ok(out)
}

/// Copies a picture into the editor's folder, so the original can be moved or deleted.
pub fn from_file(path: &Path) -> Res<Value> {
    let size = std::fs::metadata(path).map_err(|_| format!("{} is not there any more", util::file_name(path)))?.len();
    if size > MAX_FILE {
        return Err("This picture is too big for a skin".into());
    }
    keep(&folder(), &std::fs::read(path).map_err(|e| format!("The picture cannot be read: {e}"))?)
}

/// The skin the player with this name wears now.
pub fn from_player(name: &str) -> Res<Value> {
    let name = name.trim();
    if !(1..=16).contains(&name.len()) || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return Err("A player name has up to 16 letters, numbers or _".into());
    }
    let found = skins::id_of(name).and_then(|id| skins::worn(&id)).map_err(|e| match e {
        skins::Trouble::Nobody => format!("There is no player named {name}"),
        skins::Trouble::NoSkin => format!("{name} has no skin of their own"),
        skins::Trouble::Busy => "Too many skins were asked for. Try again in a minute.".into(),
        skins::Trouble::Offline => "Could not get the skin. Check your internet connection and try again.".into(),
        skins::Trouble::Odd => format!("The skin of {name} cannot be used"),
    })?;
    let mut v = keep(&folder(), &found.png)?;
    v["slim"] = json!(found.slim);
    Ok(v)
}

/// A kept skin for the page to show.
pub fn picture(name: &str) -> Value {
    skin_file(&folder(), name).and_then(|f| std::fs::read(f).ok()).map(|b| json!(skins::data_url(&b))).unwrap_or(Value::Null)
}

fn keep(folder: &Path, png: &[u8]) -> Res<Value> {
    use sha2::Digest;
    let (w, h) = png_size(png).ok_or("This is not a working PNG picture")?;
    if (w, h) != (64, 64) && (w, h) != (64, 32) {
        return Err(format!("This picture is {w}x{h}. A skin has to be 64x64 or 64x32."));
    }
    let name = format!("{}.png", &hex::encode(sha2::Sha256::digest(png))[..40]);
    let file = folder.join(&name);
    // one that was damaged later is written again
    if std::fs::read(&file).map(|b| b != png).unwrap_or(true) {
        util::write_atomic(&file, png)?;
    }
    Ok(json!({ "skin": name, "picture": skins::data_url(png) }))
}

/// Width and height of a PNG that is all there: every part of it is followed to the end and its checksum compared.
fn png_size(b: &[u8]) -> Option<(u32, u32)> {
    let u32_at = |at: usize| b.get(at..at + 4).map(|x| u32::from_be_bytes(x.try_into().unwrap()));
    if !b.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    let (mut at, mut size, mut pixels) = (8, None, false);
    loop {
        let len = u32_at(at)? as usize;
        let body = b.get(at + 4..at.checked_add(8)?.checked_add(len)?)?;
        let mut sum = flate2::Crc::new();
        sum.update(body);
        if sum.sum() != u32_at(at + 8 + len)? {
            return None;
        }
        match &body[..4] {
            b"IHDR" if at == 8 && len == 13 => size = Some((u32_at(16)?, u32_at(20)?)),
            b"IDAT" => pixels = true,
            b"IEND" => return size.filter(|_| pixels),
            _ => {}
        }
        at += 12 + len;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        use std::io::Write;
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut part = |kind: &[u8; 4], data: &[u8]| {
            let body = [&kind[..], data].concat();
            let mut sum = flate2::Crc::new();
            sum.update(&body);
            out.extend((data.len() as u32).to_be_bytes());
            out.extend(&body);
            out.extend(sum.sum().to_be_bytes());
        };
        part(b"IHDR", &[&w.to_be_bytes()[..], &h.to_be_bytes(), &[8, 6, 0, 0, 0]].concat());
        let mut z = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::fast());
        z.write_all(&vec![0; ((w * 4 + 1) * h) as usize]).unwrap();
        part(b"IDAT", &z.finish().unwrap());
        part(b"IEND", &[]);
        out
    }

    fn look(list: &[(&str, &str)]) -> BTreeMap<String, String> {
        list.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn checks_pictures() {
        let good = png(64, 64);
        assert_eq!(png_size(&good), Some((64, 64)));
        assert_eq!(png_size(&good[..good.len() - 1]), None);
        assert_eq!(png_size(b"GIF89a"), None);
        let mut broken = good.clone();
        broken[50] ^= 1;
        assert_eq!(png_size(&broken), None);
        let mut endless = good[..8].to_vec();
        endless.extend([255; 40]);
        assert_eq!(png_size(&endless), None);
    }

    #[test]
    fn keeps_a_skin_under_the_name_of_its_content() {
        let dir = std::env::temp_dir().join(format!("luka-skins-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let name = |v: Value| v["skin"].as_str().unwrap().to_string();
        let a = name(keep(&dir, &png(64, 64)).unwrap());
        assert_eq!(a, name(keep(&dir, &png(64, 64)).unwrap()));
        assert_ne!(a, name(keep(&dir, &png(64, 32)).unwrap()));
        assert_eq!(std::fs::read(dir.join(&a)).unwrap(), png(64, 64));
        assert!(keep(&dir, &png(128, 128)).unwrap_err().contains("128x128"));
        assert!(keep(&dir, b"hello").is_err());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);

        // the job gets the whole path
        let keys = keys_in(&dir, &look(&[("cast.0.who", "Steve"), ("cast.0.skin", &a), ("cast.0.slim", "true")])).unwrap();
        assert_eq!(keys["clip.0.cast.0.skin"], dir.join(&a).display().to_string());
        assert_eq!(keys["clip.0.cast.0.slim"], "true");
        std::fs::remove_file(dir.join(&a)).unwrap();
        assert!(keys_in(&dir, &look(&[("cast.0.who", "Steve"), ("cast.0.skin", &a)])).unwrap_err().contains("Steve"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn writes_the_job_keys() {
        let dir = Path::new("nowhere");
        let l = look(&[("look.fov", "90"), ("cast.0.who", "Alex"), ("cast.0.name", "&aSam"), ("cast.1.who", "Steve"), ("cast.1.hide", "true"), ("cast.hide", "players,items")]);
        let want = look(&[("clip.0.cast", "2"), ("clip.0.cast.0.who", "Alex"), ("clip.0.cast.0.name", "&aSam"), ("clip.0.cast.1.who", "Steve"), ("clip.0.cast.1.hide", "true"), ("clip.0.hide", "players,items")]);
        assert_eq!(keys_in(dir, &l).unwrap(), want);
        assert_eq!(keys_in(dir, &look(&[("cast.hide", "mobs")])).unwrap(), look(&[("clip.0.hide", "mobs")]));
        assert!(keys_in(dir, &look(&[("look.fov", "90"), ("hide.hud", "true")])).unwrap().is_empty());
        // a skin is one of the kept ones, never a path
        for bad in ["../../x.png", "C:\\x.png", "x.png"] {
            assert!(keys_in(dir, &look(&[("cast.0.who", "Alex"), ("cast.0.skin", bad)])).is_err());
        }
    }
}
