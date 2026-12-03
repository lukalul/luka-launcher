//! The launcher's own updates (Windows). The signed update list's `nextLauncher` entry names this launcher's installer:
//! `{"version": "2.0.1", "file": "luka-launcher-setup.exe", "url": "https://client.luka.wtf/...", "sha512": "..."}`.
//! The Java launcher uses the same entry to move players here (`NextLauncher.java`). When the entry is newer than this
//! build, the installer is downloaded, its SHA-512 checked against the signed list, and run as an ordinary silent update
//! (`/S /UPDATE /R`: Tauri's NSIS installer replaces the exe and starts it again); this launcher then closes.
//! A version that was tried once and did not take (the restarted launcher is still older) is not tried again.

use crate::settings::Settings;
use crate::util::{self, Algo, Res};
use serde_json::Value;

const TRIED_KEY: &str = "launcherUpdateTried";

pub struct Entry {
    pub version: String,
    pub file: String,
    pub url: String,
    pub sha512: String,
}

/// The list's `nextLauncher` entry when it is complete and usable.
pub fn entry(manifest: &Value) -> Option<Entry> {
    let e = &manifest["nextLauncher"];
    let entry = Entry { version: util::s(&e["version"]), file: util::s(&e["file"]), url: util::s(&e["url"]), sha512: util::s(&e["sha512"]) };
    let address_ok = entry.url.starts_with("https://") || crate::dev::loopback(&entry.url);
    let complete = !entry.version.is_empty() && entry.sha512.len() == 128 && address_ok;
    (complete && util::safe_name(&entry.file).is_ok() && entry.file.to_lowercase().ends_with(".exe")).then_some(entry)
}

/// True when `candidate` is a higher version than `current` (numbers compared part by part, "2.0.10" > "2.0.9").
pub fn newer(candidate: &str, current: &str) -> bool {
    let parts = |v: &str| -> Vec<u64> { v.split(['.', '-', '+']).map(|p| p.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap_or(0)).collect() };
    let (a, b) = (parts(candidate), parts(current));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

/// The version this launcher should update to, if any (Windows only; never one that already failed to apply).
pub fn available(manifest: &Value) -> Option<String> {
    if !cfg!(windows) {
        return None;
    }
    let e = entry(manifest)?;
    let tried = Settings::load().get(TRIED_KEY, "");
    (newer(&e.version, env!("CARGO_PKG_VERSION")) && tried != e.version).then_some(e.version)
}

/// Downloads and checks the installer, starts it as a silent update and returns; the caller closes the launcher.
pub fn start(manifest: &Value) -> Res<String> {
    let e = entry(manifest).ok_or("The update list has no launcher update")?;
    let target = util::root().join("downloads").join(util::safe_name(&e.file)?);
    if !util::hash_matches(&target, &e.sha512, Algo::Sha512) {
        util::download(&e.url, &target, &e.sha512, Algo::Sha512, false, &mut |_, _| {})?;
    }
    Settings::set(TRIED_KEY, &e.version)?;
    util::log(&format!("launcher update: running the {} installer ({})", e.version, target.display()));
    // an ordinary NSIS run: silent, update mode (keeps settings, no uninstall page), start the launcher again when done
    std::process::Command::new(&target).args(["/S", "/UPDATE", "/R"]).spawn().map_err(|e| format!("Could not start the launcher installer: {e}"))?;
    Ok(e.version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(newer("2.0.1", "2.0.0"));
        assert!(newer("2.0.10", "2.0.9"));
        assert!(newer("2.1", "2.0.5"));
        assert!(!newer("2.0.0", "2.0.0"));
        assert!(!newer("1.9.5", "2.0.0"));
        assert!(!newer("", "2.0.0"));
    }

    #[test]
    fn entries() {
        let sha = "a".repeat(128);
        let ok = serde_json::json!({"nextLauncher": {"version": "2.0.0", "file": "luka-launcher-setup.exe", "url": "https://client.luka.wtf/luka-launcher-setup.exe", "sha512": sha}});
        assert!(entry(&ok).is_some());
        let http = serde_json::json!({"nextLauncher": {"version": "2.0.0", "file": "x.exe", "url": "http://example.com/x.exe", "sha512": sha}});
        assert!(entry(&http).is_none());
        let path = serde_json::json!({"nextLauncher": {"version": "2.0.0", "file": "../x.exe", "url": "https://client.luka.wtf/x.exe", "sha512": sha}});
        assert!(entry(&path).is_none());
        assert!(entry(&serde_json::json!({})).is_none());
    }
}
