//! idek, luka's own 1.8.9 client written in Rust (Vulkan only), in early access. Everything about it comes from luka's
//! API, never from the public update list: `/v1/idek/access?uuid=` says whether an account has early access (cached per
//! account in `<luka>/idek/access.json`, which shows the version "idek"), and on Play the launcher signs in
//! (lukaapi.rs), asks `/v1/idek` for the current build and downloads it from `/v1/idek/download` (SHA-512 checked).
//! idek then starts with the chosen account and luka's own 1.8.9 client jar and assets when they are installed (else
//! idek fetches and checks Mojang's files itself). There are Windows and Linux builds; the API is asked for this
//! system's one (`?platform=`).

use crate::lukaapi;
use crate::util::{self, Algo, Res};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// The saved version id (`mcVersion=idek`). Older launchers do not know it and start 1.8.9.
pub const ID: &str = "idek";

/// Whether idek exists for this system (Windows and x86-64 Linux builds).
const SUPPORTED: bool = cfg!(windows) || cfg!(all(target_os = "linux", target_arch = "x86_64"));

/// This system's build on luka's API.
const PLATFORM: &str = if cfg!(windows) { "windows" } else { "linux" };

/// The program's file name in `<luka>/idek`.
const PROGRAM: &str = if cfg!(windows) { "idek.exe" } else { "idek" };

fn dashless(uuid: &str) -> String {
    uuid.chars().filter(|c| *c != '-').collect::<String>().to_lowercase()
}

pub fn dir(root: &Path) -> PathBuf {
    root.join("idek")
}

/// idek's own data folder (packs, servers, game files): `%APPDATA%\idek`, or on Linux `$XDG_DATA_HOME/idek`
/// (`~/.local/share/idek`), as idek itself uses.
pub fn data_dir() -> PathBuf {
    if cfg!(windows) {
        return std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default().join("idek");
    }
    let xdg = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    xdg.or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share"))).unwrap_or_default().join("idek")
}

/// Where idek writes client.log, for the message after a crash.
pub fn log_place() -> &'static str {
    if cfg!(windows) {
        "%LOCALAPPDATA%\\idek"
    } else {
        "~/.cache/idek"
    }
}

fn access_file() -> PathBuf {
    dir(util::root()).join("access.json")
}

fn read_access() -> Value {
    std::fs::read_to_string(access_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).filter(Value::is_object).unwrap_or_else(|| json!({}))
}

fn remember(uuid: &str, tester: bool) {
    let mut all = read_access();
    all[dashless(uuid)] = tester.into();
    let _ = std::fs::create_dir_all(dir(util::root()));
    let _ = util::write_atomic(&access_file(), all.to_string().as_bytes());
}

/// The selected account: (profile id, Microsoft or not).
pub fn selected() -> Option<(String, bool)> {
    crate::accounts::selected().ok().flatten().map(|a| (a.uuid.clone(), a.microsoft()))
}

/// Whether the version "idek" is shown for the selected account (the last answer from luka's API, no network).
pub fn offered() -> bool {
    if !SUPPORTED {
        return false;
    }
    match selected() {
        Some((uuid, microsoft)) => (microsoft || lukaapi::local()) && read_access()[dashless(&uuid)].as_bool().unwrap_or(false),
        None => false,
    }
}

/// Asks luka's API again whether the selected account has early access and remembers the answer. Offline accounts never
/// are (they cannot sign in), except against a local test copy of the API.
pub fn refresh_access() -> Res<bool> {
    let Some((uuid, microsoft)) = selected() else { return Ok(false) };
    if !SUPPORTED || (!microsoft && !lukaapi::local()) {
        return Ok(false);
    }
    let (s, v) = lukaapi::call("GET", &format!("/v1/idek/access?uuid={}", dashless(&uuid)), None, None)?;
    if s != 200 {
        return Err(lukaapi::error_of(&v, s));
    }
    let tester = v["tester"].as_bool().unwrap_or(false);
    remember(&uuid, tester);
    Ok(tester)
}

/// The account has no (or no longer has) early access: forget it, so the version disappears.
pub fn refused(uuid: &str) {
    remember(uuid, false);
}

/// The program at the API's current build for this system: kept when its recorded version and hash match, else
/// downloaded with the session (through a `.part` file, SHA-512 checked) and moved into place. On Windows this fails
/// while an older idek.exe still runs.
pub fn install(root: &Path, token: &str, p: crate::install::Progress) -> Res<PathBuf> {
    let (s, build) = lukaapi::call("GET", &format!("/v1/idek?platform={PLATFORM}"), Some(token), None)?;
    if s == 403 {
        return Err(NOT_TESTER.into());
    }
    if s == 404 {
        return Err("There is no idek build for this system yet".into());
    }
    if s != 200 {
        return Err(lukaapi::error_of(&build, s));
    }
    let version = util::s(&build["version"]);
    let sha = util::s(&build["sha512"]).to_lowercase();
    let size = build["size"].as_u64().unwrap_or(0);
    if version.is_empty() || sha.len() != 128 {
        return Err("luka's server sent no idek build".into());
    }
    let exe = dir(root).join(PROGRAM);
    let record = dir(root).join("installed.json");
    let recorded: Value = std::fs::read_to_string(&record).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    let current = exe.is_file()
        && util::s(&recorded["version"]) == version
        && util::s(&recorded["sha512"]) == sha
        && util::s(&recorded["platform"]) == PLATFORM;
    if current && util::hash_matches(&exe, &sha, Algo::Sha512) {
        return Ok(exe);
    }
    let fresh = dir(root).join(format!("idek-{}-{PLATFORM}.new", util::safe_name(&version)?));
    download(token, &version, &sha, size, &fresh, p)?;
    if exe.is_file() {
        std::fs::remove_file(&exe).map_err(|_| "idek is still running: close it, then press Play".to_string())?;
    }
    util::rename_retry(&fresh, &exe).map_err(|e| e.to_string())?;
    util::write_atomic(&record, json!({ "version": version, "sha512": sha, "platform": PLATFORM }).to_string().as_bytes())?;
    util::log(&format!("idek {version} installed"));
    Ok(exe)
}

pub const NOT_TESTER: &str = "idek is for testers only, and this account is not on the list. Switched back to 1.8.9.";

fn download(token: &str, version: &str, sha: &str, size: u64, target: &Path, p: crate::install::Progress) -> Res<()> {
    std::fs::create_dir_all(target.parent().unwrap_or(Path::new("."))).map_err(|e| e.to_string())?;
    let url = format!("{}/v1/idek/download?platform={PLATFORM}&version={version}", lukaapi::base());
    let mut r = util::client()
        .get(&url)
        .header("Authorization", format!("Bearer {token}"))
        .timeout(std::time::Duration::from_secs(600))
        .send()
        .map_err(|_| "Could not reach luka's server".to_string())?;
    let status = r.status().as_u16();
    if status != 200 {
        let v: Value = r.json().unwrap_or(Value::Null);
        return Err(if status == 403 { NOT_TESTER.into() } else { lukaapi::error_of(&v, status) });
    }
    let part = PathBuf::from(format!("{}.part", target.display()));
    {
        let mut out = std::fs::File::create(&part).map_err(|e| e.to_string())?;
        let mut buf = vec![0u8; 64 * 1024];
        let mut done = 0u64;
        let mut shown = 0u64;
        loop {
            let n = r.read(&mut buf).map_err(|e| format!("The idek download stopped: {e}"))?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            done += n as u64;
            if size > 0 && done - shown > 512 * 1024 {
                shown = done;
                p(&format!("Downloading idek {version}"), 0.05 + 0.85 * done as f64 / size as f64);
            }
        }
    }
    if !util::hash_matches(&part, sha, Algo::Sha512) {
        let _ = std::fs::remove_file(&part);
        return Err("The idek download was damaged (hash mismatch); press Play to try again".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&part, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    }
    util::rename_retry(&part, target).map_err(|e| e.to_string())
}

/// The command: the account (an offline name gets token "0"), then luka's 1.8.9 game files when both are there.
pub fn command(root: &Path, exe: &Path, id: &crate::game::Identity) -> Vec<String> {
    let mut c = vec![exe.display().to_string(), "--name".into(), id.name.clone(), "--uuid".into(), id.uuid.clone(), "--token".into()];
    c.push(if id.user_type == "msa" { id.access_token.clone() } else { "0".into() });
    let jar = root.join("libs").join(crate::versions::V1_8_9.client_path());
    let assets = root.join("assets");
    if util::valid_jar(&jar) && assets.join("indexes").join("1.8.json").is_file() {
        c.extend(["--client-jar".into(), jar.display().to_string(), "--assets-dir".into(), assets.display().to_string()]);
    }
    c
}

#[cfg(test)]
mod tests {
    #[test]
    fn ids_without_dashes() {
        assert_eq!(super::dashless("01234567-89AB-cdef-0123-456789abcdef"), "0123456789abcdef0123456789abcdef");
    }
}
