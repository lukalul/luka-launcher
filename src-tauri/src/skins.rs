//! Real skin heads for Microsoft accounts (2026-12-03, owner: "skin grabbing no work"). The launcher asks Mojang's
//! profile service for the account's skin (the same request the game makes for every player it sees), checks that the
//! picture comes from Mojang's texture host, keeps a copy in <luka>/cache/skins for 6 hours (an older copy is used when
//! Mojang cannot be reached) and gives the page the PNG as a data: URL. Offline accounts keep the drawn head.

use base64::Engine;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

const FRESH: Duration = Duration::from_secs(6 * 60 * 60);
const MAX_PNG: usize = 256 * 1024;

fn cache_file(uuid: &str) -> PathBuf {
    crate::util::root().join("cache").join("skins").join(format!("{uuid}.png"))
}

fn data_url(png: &[u8]) -> String {
    format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png))
}

/// The skin of the account with this UUID as a data: URL, or None (offline UUID, no skin, Mojang down and no copy).
pub fn skin(uuid: &str) -> Option<String> {
    let id: String = uuid.chars().filter(|c| *c != '-').collect::<String>().to_ascii_lowercase();
    if id.len() != 32 || !id.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let file = cache_file(&id);
    let cached = fs::read(&file).ok();
    let age = fs::metadata(&file).and_then(|m| m.modified()).ok().and_then(|t| SystemTime::now().duration_since(t).ok());
    if let (Some(png), Some(age)) = (&cached, age) {
        if age < FRESH {
            return Some(data_url(png));
        }
    }
    match fetch(&id) {
        Some(png) => {
            if let Some(dir) = file.parent() {
                let _ = fs::create_dir_all(dir);
            }
            let _ = fs::write(&file, &png);
            Some(data_url(&png))
        }
        None => cached.map(|png| data_url(&png)),
    }
}

fn fetch(id: &str) -> Option<Vec<u8>> {
    let client = crate::util::client();
    let profile: serde_json::Value = client
        .get(format!("https://sessionserver.mojang.com/session/minecraft/profile/{id}"))
        .timeout(Duration::from_secs(8))
        .send()
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .ok()?;
    let value = profile["properties"].as_array()?.iter().find(|p| p["name"] == "textures")?["value"].as_str()?;
    let decoded = base64::engine::general_purpose::STANDARD.decode(value).ok()?;
    let textures: serde_json::Value = serde_json::from_slice(&decoded).ok()?;
    let url = textures["textures"]["SKIN"]["url"].as_str()?;
    // only Mojang's own texture host: the address comes from a reply, never fetch anything else
    let url = url.replacen("http://", "https://", 1);
    if !url.starts_with("https://textures.minecraft.net/texture/") {
        return None;
    }
    let png = client.get(&url).timeout(Duration::from_secs(8)).send().ok()?.error_for_status().ok()?.bytes().ok()?;
    if png.len() > MAX_PNG || !png.starts_with(&[0x89, b'P', b'N', b'G']) {
        return None;
    }
    Some(png.to_vec())
}
