//! The launcher's own updates. Linux (2026-12-04, owner: Linux players get the new launcher too): the list's
//! `nextLauncherLinux` entry names a .tar.gz (the `luka` program and its icon in one folder); it is checked the same way,
//! unpacked beside the running copy, the folders are swapped and the new copy is started.
//! Windows: the signed update list's `nextLauncher` entry names this launcher's installer:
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
    let (key, ext) = if cfg!(windows) { ("nextLauncher", ".exe") } else { ("nextLauncherLinux", ".tar.gz") };
    let e = &manifest[key];
    let entry = Entry { version: util::s(&e["version"]), file: util::s(&e["file"]), url: util::s(&e["url"]), sha512: util::s(&e["sha512"]) };
    let address_ok = entry.url.starts_with("https://") || crate::dev::loopback(&entry.url);
    let complete = !entry.version.is_empty() && entry.sha512.len() == 128 && address_ok;
    (complete && util::safe_name(&entry.file).is_ok() && entry.file.to_lowercase().ends_with(ext)).then_some(entry)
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
    if !cfg!(windows) && !cfg!(target_os = "linux") {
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
    if !cfg!(windows) {
        return linux_apply(&target, &e.version);
    }
    util::log(&format!("launcher update: running the {} installer ({})", e.version, target.display()));
    // an ordinary NSIS run: silent, update mode (keeps settings, no uninstall page), start the launcher again when done
    std::process::Command::new(&target).args(["/S", "/UPDATE", "/R"]).spawn().map_err(|e| format!("Could not start the launcher installer: {e}"))?;
    Ok(e.version)
}

/// Linux: the new copy unpacked beside this one (`<dir>.new`), this folder moved to `<dir>.old`, the new one into its place
/// (renaming over a running program is fine on Linux), then the new `luka` started with the same arguments.
fn linux_apply(archive: &std::path::Path, version: &str) -> Res<String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().ok_or("The launcher's folder is unknown")?.to_path_buf();
    let name = dir.file_name().ok_or("The launcher's folder is unknown")?.to_string_lossy().to_string();
    let fresh = dir.with_file_name(format!("{name}.new"));
    let old = dir.with_file_name(format!("{name}.old"));
    let _ = std::fs::remove_dir_all(&fresh);
    let _ = std::fs::remove_dir_all(&old);
    crate::install::extract_runtime_tar_gz(archive, &fresh)?;
    let program = fresh.join(exe.file_name().ok_or("The launcher's file is unknown")?);
    if !program.is_file() {
        let _ = std::fs::remove_dir_all(&fresh);
        return Err("The launcher update has no program in it".into());
    }
    std::fs::rename(&dir, &old).map_err(|e| format!("Could not replace the launcher: {e}"))?;
    if let Err(e) = std::fs::rename(&fresh, &dir) {
        let _ = std::fs::rename(&old, &dir); // put the running copy back
        return Err(format!("Could not replace the launcher: {e}"));
    }
    util::log(&format!("launcher update: {version} unpacked into {}, starting it", dir.display()));
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::Command::new(dir.join(exe.file_name().unwrap())).args(args).spawn().map_err(|e| format!("Could not start the updated launcher: {e}"))?;
    Ok(version.to_string())
}

/// Linux: a folder left over from the last update (`<dir>.old`) is removed at start.
pub fn clean_old_copy() {
    if cfg!(windows) {
        return;
    }
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_path_buf())) {
        if let Some(name) = dir.file_name() {
            let _ = std::fs::remove_dir_all(dir.with_file_name(format!("{}.old", name.to_string_lossy())));
        }
    }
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
