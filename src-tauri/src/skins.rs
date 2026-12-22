//! Real skin heads for Microsoft accounts. The launcher asks Mojang's
//! profile service for the account's skin (the same request the game makes for every player it sees), checks that the
//! picture comes from Mojang's texture host, keeps a copy in <luka>/cache/skins for 6 hours (an older copy is used when
//! Mojang cannot be reached) and gives the page the PNG as a data: URL. Offline accounts keep the drawn head.
//! The video editor asks the same way for the skin of any player's name.

use base64::Engine;
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

const FRESH: Duration = Duration::from_secs(6 * 60 * 60);
const MAX_PNG: usize = 256 * 1024;

fn cache_file(uuid: &str) -> PathBuf {
    crate::util::root().join("cache").join("skins").join(format!("{uuid}.png"))
}

pub fn data_url(png: &[u8]) -> String {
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
    match worn(&id) {
        Ok(Worn { png, .. }) => {
            if let Some(dir) = file.parent() {
                let _ = fs::create_dir_all(dir);
            }
            let _ = fs::write(&file, &png);
            Some(data_url(&png))
        }
        Err(_) => cached.map(|png| data_url(&png)),
    }
}

/// Why there is no skin.
#[derive(Debug, PartialEq)]
pub enum Trouble {
    /// no account has this name
    Nobody,
    /// the account wears one of the game's own skins
    NoSkin,
    /// asked too often
    Busy,
    Offline,
    /// not a picture, or not on Mojang's texture host
    Odd,
}

pub struct Worn {
    pub png: Vec<u8>,
    /// thin arms
    pub slim: bool,
}

/// At most `max` bytes of what this address answers.
fn get(url: &str, max: usize) -> Result<Vec<u8>, Trouble> {
    let r = crate::util::client().get(url).timeout(Duration::from_secs(8)).send().map_err(|_| Trouble::Offline)?;
    match r.status().as_u16() {
        200 => {}
        204 | 404 => return Err(Trouble::Nobody),
        429 => return Err(Trouble::Busy),
        _ => return Err(Trouble::Offline),
    }
    // the answer has to come from the host that was asked, also after a redirect
    if r.url().scheme() != "https" || r.url().host_str() != url.split('/').nth(2) {
        return Err(Trouble::Odd);
    }
    let mut out = vec![];
    r.take(max as u64 + 1).read_to_end(&mut out).map_err(|_| Trouble::Offline)?;
    if out.len() > max { Err(Trouble::Odd) } else { Ok(out) }
}

/// The UUID (without dashes) of the account with this name.
pub fn id_of(name: &str) -> Result<String, Trouble> {
    let v: serde_json::Value = serde_json::from_slice(&get(&format!("https://api.mojang.com/users/profiles/minecraft/{name}"), MAX_PNG)?).map_err(|_| Trouble::Odd)?;
    let id = v["id"].as_str().ok_or(Trouble::Nobody)?;
    if id.len() == 32 && id.chars().all(|c| c.is_ascii_hexdigit()) { Ok(id.into()) } else { Err(Trouble::Odd) }
}

/// The skin this account wears now.
pub fn worn(id: &str) -> Result<Worn, Trouble> {
    let profile: serde_json::Value = serde_json::from_slice(&get(&format!("https://sessionserver.mojang.com/session/minecraft/profile/{id}"), MAX_PNG)?).map_err(|_| Trouble::Odd)?;
    let (url, slim) = skin_in(&profile)?;
    let png = get(&url, MAX_PNG).map_err(|e| if e == Trouble::Nobody { Trouble::NoSkin } else { e })?;
    if !png.starts_with(&[0x89, b'P', b'N', b'G']) {
        return Err(Trouble::Odd);
    }
    Ok(Worn { png, slim })
}

/// Where the skin of a profile is and whether its arms are thin.
fn skin_in(profile: &serde_json::Value) -> Result<(String, bool), Trouble> {
    let value = profile["properties"].as_array().and_then(|a| a.iter().find(|p| p["name"] == "textures")).and_then(|p| p["value"].as_str()).ok_or(Trouble::NoSkin)?;
    let decoded = base64::engine::general_purpose::STANDARD.decode(value).map_err(|_| Trouble::Odd)?;
    let textures: serde_json::Value = serde_json::from_slice(&decoded).map_err(|_| Trouble::Odd)?;
    let skin = &textures["textures"]["SKIN"];
    // only Mojang's own texture host: the address comes from a reply, never fetch anything else
    let url = skin["url"].as_str().ok_or(Trouble::NoSkin)?.replacen("http://", "https://", 1);
    if !url.starts_with("https://textures.minecraft.net/texture/") {
        return Err(Trouble::Odd);
    }
    Ok((url, skin["metadata"]["model"] == "slim"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(textures: &str) -> serde_json::Value {
        serde_json::json!({ "properties": [{ "name": "textures", "value": base64::engine::general_purpose::STANDARD.encode(textures) }] })
    }

    #[test]
    fn finds_the_skin_in_a_profile() {
        let p = profile(r#"{"textures":{"SKIN":{"url":"http://textures.minecraft.net/texture/ab","metadata":{"model":"slim"}}}}"#);
        assert_eq!(skin_in(&p), Ok(("https://textures.minecraft.net/texture/ab".into(), true)));
        let p = profile(r#"{"textures":{"SKIN":{"url":"https://textures.minecraft.net/texture/ab"}}}"#);
        assert_eq!(skin_in(&p), Ok(("https://textures.minecraft.net/texture/ab".into(), false)));
        assert_eq!(skin_in(&profile(r#"{"textures":{}}"#)), Err(Trouble::NoSkin));
        for url in ["http://example.com/texture/ab", "https://textures.minecraft.net.example.com/texture/ab", "https://textures.minecraft.net@example.com/texture/ab"] {
            assert_eq!(skin_in(&profile(&format!(r#"{{"textures":{{"SKIN":{{"url":"{url}"}}}}}}"#))), Err(Trouble::Odd));
        }
    }
}
