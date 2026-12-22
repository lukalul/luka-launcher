//! The launcher's own updates. Linux: the list's
//! `nextLauncherLinux` entry names a .tar.gz (the `luka` program and its icon in one folder); it is checked the same way,
//! unpacked into a folder inside the program's own, its files are moved over the old ones and the new copy is started.
//! Anything else in that folder is left alone: the program may lie in a folder with other files, as Downloads.
//! Windows: the signed update list's `nextLauncher` entry names this launcher's installer:
//! `{"version": "2.0.1", "file": "luka-launcher-setup.exe", "url": "https://client.luka.wtf/...", "sha512": "..."}`.
//! The Java launcher uses the same entry to move players here (`NextLauncher.java`). When the entry is newer than this
//! build, the installer is downloaded, its SHA-512 checked against the signed list, and run as an ordinary silent update
//! (`/S /UPDATE /R`: Tauri's NSIS installer replaces the exe and starts it again); this launcher then closes.
//! A version that was tried and did not take (the restarted launcher is still older) is tried again after a day.

use crate::settings::Settings;
use crate::util::{self, Algo, Res};
use serde_json::Value;
use std::path::{Path, PathBuf};

const TRIED_KEY: &str = "launcherUpdateTried";
/// When it was tried, in milliseconds since 1970 (not written by launchers up to 2.0.11).
const TRIED_AT_KEY: &str = "launcherUpdateTriedAt";
const RETRY_AFTER_MS: u128 = 24 * 60 * 60 * 1000;
/// The unpacked update while its files are moved into place, inside the program's folder.
const STAGING: &str = ".luka-update";
/// The launcher's files on Linux besides the program (tools/build-linux.sh).
const ICON: &str = "luka.png";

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

/// Whether `version` was tried less than a day ago. A clock set back does not block it for longer.
fn tried_lately(version: &str, tried: &str, tried_at: &str, now: u128) -> bool {
    tried == version && tried_at.trim().parse::<u128>().is_ok_and(|at| now.abs_diff(at) < RETRY_AFTER_MS)
}

/// The version this launcher should update to, if any (Windows and Linux; not one that failed to apply in the last day).
pub fn available(manifest: &Value) -> Option<String> {
    if !cfg!(windows) && !cfg!(target_os = "linux") {
        return None;
    }
    let e = entry(manifest)?;
    let settings = Settings::load();
    let lately = tried_lately(&e.version, &settings.get(TRIED_KEY, ""), &settings.get(TRIED_AT_KEY, ""), util::now_ms());
    (newer(&e.version, env!("CARGO_PKG_VERSION")) && !lately).then_some(e.version)
}

/// Downloads and checks the installer, starts it as a silent update and returns; the caller closes the launcher.
pub fn start(manifest: &Value) -> Res<String> {
    let e = entry(manifest).ok_or("The update list has no launcher update")?;
    let target = util::root().join("downloads").join(util::safe_name(&e.file)?);
    if !util::hash_matches(&target, &e.sha512, Algo::Sha512) {
        util::download(&e.url, &target, &e.sha512, Algo::Sha512, false, &mut |_, _| {})?;
    }
    Settings::set(TRIED_AT_KEY, &util::now_ms().to_string())?;
    Settings::set(TRIED_KEY, &e.version)?;
    if !cfg!(windows) {
        return linux_apply(&target, &e.version);
    }
    util::log(&format!("launcher update: running the {} installer ({})", e.version, target.display()));
    // an ordinary NSIS run: silent, update mode (keeps settings, no uninstall page), start the launcher again when done
    std::process::Command::new(&target).args(["/S", "/UPDATE", "/R"]).spawn().map_err(|e| format!("Could not start the launcher installer: {e}"))?;
    Ok(e.version)
}

/// Linux: the update unpacked inside the program's folder, its files moved over the old ones (renaming over a running
/// program is fine on Linux), then the new program started with the same arguments.
fn linux_apply(archive: &Path, version: &str) -> Res<String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().ok_or("The launcher's folder is unknown")?;
    let program = exe.file_name().ok_or("The launcher's file is unknown")?.to_string_lossy().to_string();
    let staging = dir.join(STAGING);
    let _ = std::fs::remove_dir_all(&staging);
    let replaced = crate::install::extract_runtime_tar_gz(archive, &staging).and_then(|()| replace_files(&staging, dir, &program));
    let _ = std::fs::remove_dir_all(&staging);
    replaced?;
    util::log(&format!("launcher update: {version} put into {}, starting it", dir.display()));
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::Command::new(&exe).args(args).spawn().map_err(|e| format!("Could not start the updated launcher: {e}"))?;
    Ok(version.to_string())
}

/// Moves the update's files from `staging` over the ones in `dir`, the program last: when anything before it fails, the
/// old program stays. The archive calls the program `luka`; it keeps the name it has here.
fn replace_files(staging: &Path, dir: &Path, program: &str) -> Res<()> {
    let fail = |e: std::io::Error| format!("Could not replace the launcher: {e}");
    let fresh = [program, "luka"].iter().map(|n| staging.join(n)).find(|p| p.is_file()).ok_or("The launcher update has no program in it")?;
    for entry in std::fs::read_dir(staging).map_err(fail)? {
        let from = entry.map_err(fail)?.path();
        if from.is_file() && from != fresh {
            std::fs::rename(&from, dir.join(util::file_name(&from))).map_err(fail)?;
        }
    }
    std::fs::rename(&fresh, dir.join(program)).map_err(fail)
}

/// Linux: tidies up after an update at start.
pub fn clean_old_copy() {
    if cfg!(windows) {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let Some(dir) = exe.parent() else { return };
    let _ = std::fs::remove_dir_all(dir.join(STAGING));
    let kept = give_back(dir, &util::file_name(&exe));
    if kept > 0 {
        util::log(&format!("launcher update: {kept} file(s) of yours moved back into {}", dir.display()));
    }
}

/// Launchers up to 2.0.11 moved the program's whole folder to `<dir>.old` for an update. When that folder is there and
/// holds the program, everything else in it is moved back into `dir` and only the launcher's own files are deleted.
/// Returns how many entries were moved back.
fn give_back(dir: &Path, program: &str) -> usize {
    let Some(name) = dir.file_name() else { return 0 };
    let old: PathBuf = dir.with_file_name(format!("{}.old", name.to_string_lossy()));
    if !old.join(program).is_file() {
        return 0;
    }
    let Ok(entries) = std::fs::read_dir(&old) else { return 0 };
    let (mut moved, mut left) = (0, false);
    for entry in entries.flatten() {
        let file = entry.file_name();
        if file == program || file == ICON {
            continue;
        }
        let to = dir.join(&file);
        if to.symlink_metadata().is_err() && std::fs::rename(entry.path(), &to).is_ok() {
            moved += 1;
        } else {
            left = true;
        }
    }
    // The program goes last: while it is there, the next start tries again what could not be moved.
    if !left {
        let _ = std::fs::remove_file(old.join(ICON));
        let _ = std::fs::remove_file(old.join(program));
        let _ = std::fs::remove_dir(&old);
    }
    moved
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
    fn a_failed_version_is_tried_again_after_a_day() {
        let day = RETRY_AFTER_MS;
        assert!(tried_lately("2.0.1", "2.0.1", "1000", 1000 + day - 1));
        assert!(!tried_lately("2.0.1", "2.0.1", "1000", 1000 + day));
        assert!(!tried_lately("2.0.2", "2.0.1", "1000", 1001)); // another version
        assert!(!tried_lately("2.0.1", "2.0.1", "", 1001)); // tried by a launcher that kept no time
        assert!(!tried_lately("2.0.1", "2.0.1", &(3 * day).to_string(), day)); // the clock was set back
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("luka-selfupdate-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn put(p: &Path, text: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    #[test]
    fn an_update_touches_only_the_launchers_files() {
        let root = folder("replace");
        let dir = root.join("Downloads");
        for (f, text) in [("luka", "old"), ("luka.png", "old icon"), ("photo.jpg", "mine"), ("work/notes.txt", "mine")] {
            put(&dir.join(f), text);
        }
        let staging = dir.join(STAGING);
        put(&staging.join("luka.png"), "new icon");
        // no program in the update: nothing changes
        assert!(replace_files(&staging, &dir, "luka").is_err());
        assert_eq!(std::fs::read_to_string(dir.join("luka.png")).unwrap(), "old icon");
        put(&staging.join("luka"), "new");
        replace_files(&staging, &dir, "luka").unwrap();
        for (f, text) in [("luka", "new"), ("luka.png", "new icon"), ("photo.jpg", "mine"), ("work/notes.txt", "mine")] {
            assert_eq!(std::fs::read_to_string(dir.join(f)).unwrap(), text, "{f}");
        }
        // a program the player renamed keeps its name
        put(&dir.join("luka-launcher"), "old");
        put(&staging.join("luka"), "newer");
        replace_files(&staging, &dir, "luka-launcher").unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("luka-launcher")).unwrap(), "newer");
        assert_eq!(std::fs::read_to_string(dir.join("luka")).unwrap(), "new");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The archive as tools/build-linux.sh packs it: one folder with the program and its icon.
    #[cfg(unix)]
    #[test]
    fn an_archive_replaces_the_program() {
        use std::os::unix::fs::PermissionsExt;
        let root = folder("archive");
        let (dir, archive) = (root.join("Downloads"), root.join("update.tar.gz"));
        put(&dir.join("luka"), "old");
        put(&dir.join("photo.jpg"), "mine");
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(std::fs::File::create(&archive).unwrap(), flate2::Compression::default()));
        for (name, text, mode) in [("luka-launcher/luka", "new", 0o755), ("luka-launcher/luka.png", "icon", 0o644)] {
            let mut h = tar::Header::new_gnu();
            h.set_size(text.len() as u64);
            h.set_mode(mode);
            h.set_cksum();
            tar.append_data(&mut h, name, text.as_bytes()).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap();
        let staging = dir.join(STAGING);
        crate::install::extract_runtime_tar_gz(&archive, &staging).unwrap();
        replace_files(&staging, &dir, "luka").unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("luka")).unwrap(), "new");
        assert_eq!(std::fs::metadata(dir.join("luka")).unwrap().permissions().mode() & 0o777, 0o755);
        assert_eq!(std::fs::read_to_string(dir.join("luka.png")).unwrap(), "icon");
        assert_eq!(std::fs::read_to_string(dir.join("photo.jpg")).unwrap(), "mine");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn files_moved_away_by_an_older_update_come_back() {
        let root = folder("give-back");
        let (dir, old) = (root.join("Downloads"), root.join("Downloads.old"));
        put(&dir.join("luka"), "new");
        put(&dir.join("luka.png"), "new icon");
        // a folder of that name without the program is not the launcher's
        put(&old.join("photo.jpg"), "mine");
        assert_eq!(give_back(&dir, "luka"), 0);
        assert!(old.join("photo.jpg").is_file());
        put(&old.join("luka"), "old");
        put(&old.join("luka.png"), "old icon");
        put(&old.join("work/notes.txt"), "mine");
        assert_eq!(give_back(&dir, "luka"), 2);
        assert_eq!(std::fs::read_to_string(dir.join("photo.jpg")).unwrap(), "mine");
        assert_eq!(std::fs::read_to_string(dir.join("work/notes.txt")).unwrap(), "mine");
        assert_eq!(std::fs::read_to_string(dir.join("luka")).unwrap(), "new");
        assert!(!old.exists());
        // a name that exists in both places stays in the old folder
        put(&dir.join("list.txt"), "new");
        put(&old.join("list.txt"), "old");
        put(&old.join("luka"), "old");
        assert_eq!(give_back(&dir, "luka"), 0);
        assert_eq!(std::fs::read_to_string(old.join("list.txt")).unwrap(), "old");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn entries() {
        let sha = "a".repeat(128);
        let (key, setup, name) = if cfg!(windows) { ("nextLauncher", "luka-launcher-setup.exe", "x.exe") } else { ("nextLauncherLinux", "luka-launcher-linux-x64.tar.gz", "x.tar.gz") };
        let list = |file: &str, url: String| serde_json::json!({ key: {"version": "2.0.0", "file": file, "url": url, "sha512": sha} });
        let ok = list(setup, format!("https://client.luka.wtf/{setup}"));
        assert!(entry(&ok).is_some());
        let http = list(name, format!("http://example.com/{name}"));
        assert!(entry(&http).is_none());
        let path = list(&format!("../{name}"), format!("https://client.luka.wtf/{name}"));
        assert!(entry(&path).is_none());
        assert!(entry(&serde_json::json!({})).is_none());
    }
}
