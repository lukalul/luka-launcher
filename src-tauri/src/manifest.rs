//! The signed update list (ported from Manifests.java and Installer.manifest). `update.json` is
//! `{"signature": base64, "manifest": "<JSON as a string>"}`; the signature is Ed25519 over the manifest string's UTF-8
//! bytes, checked with the release key's public half below. Only verifying happens here: nothing can sign.
//! A list older (lower `sequence`) than the last accepted copy (`manifest.json`, checked again) is refused.

use crate::settings::Settings;
use crate::util::{self, Res};
use base64::Engine;
use ed25519_dalek::{Signature, VerifyingKey};
use serde::Serialize;
use serde_json::Value;
use std::path::Path;

/// The public half of the release key (X.509 SubjectPublicKeyInfo, base64), as in Manifests.PUBLIC_KEY.
const PUBLIC_KEY: &str = "MCowBQYDK2VwAyEAHPyd06dCDCobjc1fNfbHnunJtLszznHCY+fi7PJu18o=";
/// The fixed DER prefix of an Ed25519 SubjectPublicKeyInfo; the 32 key bytes follow it.
const SPKI_PREFIX: [u8; 12] = [0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00];
/// How long luka still starts from the last list when client.luka.wtf cannot be reached.
const OFFLINE_GRACE_MS: u128 = 24 * 60 * 60 * 1000;

fn key() -> Res<VerifyingKey> {
    parse_key(PUBLIC_KEY)
}

fn parse_key(spki: &str) -> Res<VerifyingKey> {
    let der = base64::engine::general_purpose::STANDARD.decode(spki).map_err(|e| e.to_string())?;
    if der.len() != 44 || der[..12] != SPKI_PREFIX {
        return Err("The update key is not an Ed25519 key".into());
    }
    let bytes: [u8; 32] = der[12..].try_into().map_err(|_| "bad key length".to_string())?;
    VerifyingKey::from_bytes(&bytes).map_err(|e| e.to_string())
}

/// The release key, plus a test key while the list comes from this PC (`dev::manifest_key`).
fn keys() -> Vec<VerifyingKey> {
    let mut out: Vec<VerifyingKey> = key().into_iter().collect();
    if let Some(test) = crate::dev::manifest_key(&Settings::load().update_url()) {
        match parse_key(&test) {
            Ok(k) => out.push(k),
            Err(e) => util::log(&format!("test update key ignored: {e}")),
        }
    }
    out
}

/// Checks the signature (release key, or a loopback list's test key) and returns the manifest string inside.
fn verify_list(signed: &str) -> Res<String> {
    verify_with(signed, &keys())
}

/// Checks the signature against the release key only and returns the manifest string inside (tests).
#[cfg(test)]
fn verify(signed: &str) -> Res<String> {
    verify_with(signed, &[key()?])
}

fn verify_with(signed: &str, keys: &[VerifyingKey]) -> Res<String> {
    let envelope: Value = serde_json::from_str(signed).map_err(|_| "The update list is not readable".to_string())?;
    let (Some(signature), Some(manifest)) = (envelope["signature"].as_str(), envelope["manifest"].as_str()) else {
        return Err("The update list is not signed".into());
    };
    let sig_bytes = base64::engine::general_purpose::STANDARD
        .decode(signature)
        .map_err(|e| format!("The update list's signature could not be checked: {e}"))?;
    let sig = Signature::from_slice(&sig_bytes).map_err(|e| format!("The update list's signature could not be checked: {e}"))?;
    if !keys.iter().any(|k| k.verify_strict(manifest.as_bytes(), &sig).is_ok()) {
        return Err("The update list's signature is wrong".into());
    }
    Ok(manifest.to_string())
}

fn sequence(body: &str) -> f64 {
    serde_json::from_str::<Value>(body).ok().and_then(|v| v["sequence"].as_f64()).unwrap_or(0.0)
}

/// verify + the age check against the last accepted copy.
pub fn open(signed: &str, seen: &Path) -> Res<String> {
    let body = verify_list(signed)?;
    if seen.is_file() {
        let known = std::fs::read_to_string(seen).ok().and_then(|t| verify_list(&t).ok()).map(|b| sequence(&b)).unwrap_or(0.0);
        if sequence(&body) < known {
            return Err("The update list is older than the one this launcher already has".into());
        }
    }
    Ok(body)
}

/// A branch's list (branches.rs): signed like the public one, for this branch, and not older than the last one seen.
pub fn open_branch(signed: &str, id: &str, seen: &Path) -> Res<Value> {
    let list = parse(&open(signed, seen)?)?;
    if list["branch"] != id {
        return Err("The branch's list is not for this branch".into());
    }
    util::write_atomic(seen, signed.as_bytes())?;
    Ok(list)
}

/// A branch's list never stands in for the public one, although the same key signs both.
fn parse_public(body: &str) -> Res<Value> {
    let list = parse(body)?;
    if list["branch"].is_null() { Ok(list) } else { Err("The update list is a branch's list".into()) }
}

pub struct Loaded {
    pub json: Value,
    pub from_cache: bool,
}

/// The list: fetched and checked, saved as `manifest.json` for the next start; without a connection the saved copy
/// (checked again) when it is less than a day old.
pub fn load() -> Res<Loaded> {
    let settings = Settings::load();
    let address = settings.update_url();
    let cached = util::root().join("manifest.json");
    let loopback = address.starts_with("http://127.0.0.1") || address.starts_with("http://localhost");
    if !address.starts_with("https://") && !loopback {
        return Err("The download list must use HTTPS".into());
    }
    let text = match util::get_text(&address) {
        Ok(t) => t,
        Err(offline) => {
            if cached.is_file() && util::now_ms().saturating_sub(util::modified_ms(&cached)) < OFFLINE_GRACE_MS {
                let saved = std::fs::read_to_string(&cached).map_err(|e| e.to_string())?;
                let body = open(&saved, &cached)?;
                util::log("update list: offline, using the saved copy");
                return Ok(Loaded { json: parse_public(&body)?, from_cache: true });
            }
            return Err(format!("Could not reach the luka download server: {offline}"));
        }
    };
    let json = parse_public(&open(&text, &cached)?)?;
    util::write_atomic(&cached, text.as_bytes())?;
    Ok(Loaded { json, from_cache: false })
}

/// The saved copy only (signature checked), for showing versions and notes before the first fetch finishes.
pub fn load_cached() -> Option<Value> {
    let cached = util::root().join("manifest.json");
    let text = std::fs::read_to_string(&cached).ok()?;
    parse(&verify_list(&text).ok()?).ok()
}

fn parse(body: &str) -> Res<Value> {
    serde_json::from_str(body).map_err(|e| format!("The update list is not readable: {e}"))
}

/// The part of the list for one version: the list itself for 1.8.9, its entry under "versions" otherwise.
pub fn section<'a>(manifest: &'a Value, version: &crate::versions::GameVersion) -> Res<&'a Value> {
    if version.primary() {
        return Ok(manifest);
    }
    let set = &manifest["versions"][version.id];
    if !set.is_object() || set.as_object().map(|o| o.is_empty()).unwrap_or(true) {
        return Err(format!("luka for Minecraft {} is not out yet. Pick 1.8.9 to play.", version.id));
    }
    Ok(set)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    pub version: String,
    pub notes: Vec<String>,
    /// Headings, each with how many of the notes belong to it. Empty on older lists.
    pub sections: Vec<Section>,
    /// Which notes have a picture (news.rs loads it).
    pub pictures: Vec<NotePicture>,
}

#[derive(Serialize)]
pub struct Section {
    pub title: String,
    pub count: u64,
}

#[derive(Serialize)]
pub struct NotePicture {
    pub note: u64,
    pub alt: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestView {
    pub sequence: f64,
    pub latest: String,
    pub launcher_version: String,
    pub versions: Vec<String>,
    pub changelog: Vec<Release>,
    pub from_cache: bool,
    /// A newer version of this launcher on the list (`nextLauncher`), see selfupdate.rs.
    pub launcher_update: Option<String>,
}

pub fn view(json: &Value, from_cache: bool) -> ManifestView {
    let changelog: Vec<Release> = util::arr(&json["changelog"])
        .iter()
        .map(|r| Release {
            version: match &r["version"] {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            },
            notes: util::arr(&r["notes"]).iter().map(|n| n.as_str().map(|s| s.to_string()).unwrap_or_else(|| n.to_string())).collect(),
            sections: util::arr(&r["sections"]).iter().map(|s| Section { title: util::s(&s["title"]), count: s["count"].as_u64().unwrap_or(0) }).collect(),
            pictures: util::arr(&r["pictures"])
                .iter()
                .filter(|p| crate::news::picture(p).is_some())
                .filter_map(|p| Some(NotePicture { note: p["note"].as_u64()?, alt: util::s(&p["alt"]) }))
                .collect(),
        })
        .collect();
    let mut versions = vec!["1.8.9".to_string()];
    for v in crate::versions::ALL.iter().filter(|v| !v.primary() && v.offered()) {
        if json["versions"][v.id].is_object() {
            versions.push(v.id.to_string());
        }
    }
    if crate::idek::offered() {
        versions.push(crate::idek::ID.to_string());
    }
    ManifestView {
        sequence: json["sequence"].as_f64().unwrap_or(0.0),
        latest: changelog.first().map(|r| r.version.clone()).unwrap_or_default(),
        launcher_version: util::s(&json["launcher"]["version"]),
        versions,
        changelog,
        from_cache,
        launcher_update: crate::selfupdate::available(json),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_tampering() {
        assert!(key().is_ok());
        let fake = r#"{"signature":"AAAA","manifest":"{\"sequence\":1}"}"#;
        assert!(verify(fake).is_err());
        assert!(verify(r#"{"manifest":"{}"}"#).is_err());
    }

    /// The live list saved by a test run (scratch copy); skipped when absent.
    #[test]
    fn accepts_a_real_list() {
        if let Ok(path) = std::env::var("LUKA_TEST_UPDATE_JSON") {
            let text = std::fs::read_to_string(path).unwrap();
            let body = verify(&text).expect("live list verifies");
            assert!(sequence(&body) > 0.0);
            let tampered = text.replacen("sequence", "sequencf", 1);
            assert!(verify(&tampered).is_err());
        }
    }
}
