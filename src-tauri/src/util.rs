//! Small shared pieces: the luka folder, the launcher log, HTTP with retries, hashing and system facts.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

pub type Res<T> = Result<T, String>;

pub const USER_AGENT: &str = "luka-launcher/1.0";
const ATTEMPTS: u32 = 4;

/// The luka folder shared with the Java launcher: `LUKA_HOME`, else `--home <dir>`, else `%LOCALAPPDATA%\Luka\luka`
/// (where Luka.exe points the Java launcher with -Dluka.home).
pub fn root() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        let chosen = choose_root();
        if cfg!(windows) { PathBuf::from(chosen.to_string_lossy().replace('/', "\\")) } else { chosen }
    })
}

fn choose_root() -> PathBuf {
    if let Ok(home) = std::env::var("LUKA_HOME") {
        if !home.trim().is_empty() {
            return PathBuf::from(home.trim());
        }
    }
    let args: Vec<String> = std::env::args().collect();
    if let Some(dir) = args.iter().position(|a| a == "--home").and_then(|i| args.get(i + 1)) {
        return PathBuf::from(dir);
    }
    default_root()
}

#[cfg(windows)]
fn default_root() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    Path::new(&base).join("Luka").join("luka")
}

#[cfg(not(windows))]
fn default_root() -> PathBuf {
    let base = std::env::var("XDG_DATA_HOME")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(&std::env::var("HOME").unwrap_or_else(|_| ".".into())).join(".local/share"));
    base.join("luka")
}

/// Whether this start uses the folder luka has when nothing names another one.
#[cfg(target_os = "linux")]
pub fn usual_root() -> bool {
    root() == default_root()
}

/// A line in `launcher.log` (the file the Java launcher writes too), with sign-in secrets taken out first.
pub fn log(line: &str) {
    let clean = crate::scrub::clean(line);
    let stamp = chrono::Local::now().format("%a %b %d %H:%M:%S %Y");
    let path = root().join("launcher.log");
    let _ = fs::create_dir_all(root());
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{stamp}  [next] {clean}");
    }
}

pub fn client() -> &'static reqwest::blocking::Client {
    static CLIENT: OnceLock<reqwest::blocking::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::blocking::Client::builder()
            .user_agent(USER_AGENT)
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(600))
            .build()
            .expect("http client")
    })
}

fn backoff(attempt: u32) {
    std::thread::sleep(Duration::from_millis(1000u64 << attempt));
}

/// GET as text, with retries. `missing_ok`: a 404/403 answers None instead of failing.
pub fn get_text_opt(url: &str, missing_ok: bool) -> Res<Option<String>> {
    let mut last = String::new();
    for attempt in 0..ATTEMPTS {
        match client().get(url).timeout(Duration::from_secs(45)).send() {
            Ok(r) => {
                let code = r.status().as_u16();
                if missing_ok && (code == 404 || code == 403) {
                    return Ok(None);
                }
                if code != 200 {
                    last = format!("HTTP {code} from {url}");
                } else {
                    return r.text().map(Some).map_err(|e| e.to_string());
                }
            }
            Err(e) => last = e.to_string(),
        }
        if attempt + 1 < ATTEMPTS {
            backoff(attempt);
        }
    }
    Err(last)
}

pub fn get_text(url: &str) -> Res<String> {
    get_text_opt(url, false).map(|t| t.unwrap_or_default())
}

pub fn get_json(url: &str) -> Res<serde_json::Value> {
    serde_json::from_str(&get_text(url)?).map_err(|e| format!("Unreadable answer from {url}: {e}"))
}

#[derive(Clone, Copy)]
pub enum Algo {
    Sha1,
    Sha256,
    Sha512,
}

pub fn hash_file(path: &Path, algo: Algo) -> Res<String> {
    use sha1::Digest;
    let mut f = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; 64 * 1024];
    macro_rules! run {
        ($h:expr) => {{
            let mut h = $h;
            loop {
                let n = f.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                h.update(&buf[..n]);
            }
            hex::encode(h.finalize())
        }};
    }
    Ok(match algo {
        Algo::Sha1 => run!(sha1::Sha1::new()),
        Algo::Sha256 => run!(sha2::Sha256::new()),
        Algo::Sha512 => run!(sha2::Sha512::new()),
    })
}

pub fn hash_matches(path: &Path, expected: &str, algo: Algo) -> bool {
    path.is_file() && hash_file(path, algo).map(|h| h.eq_ignore_ascii_case(expected.trim())).unwrap_or(false)
}

/// True for a jar that opens as a zip with at least one entry.
pub fn valid_jar(path: &Path) -> bool {
    let Ok(f) = fs::File::open(path) else { return false };
    if f.metadata().map(|m| m.len() == 0).unwrap_or(true) {
        return false;
    }
    zip::ZipArchive::new(f).map(|z| !z.is_empty()).unwrap_or(false)
}

/// A file that is gone for good (404/403/410): asking the same server again will not help.
pub const GONE: &str = "GONE:";

/// Downloads `url` to `target` through `<target>.part`: hash checked (when given), jars opened once, then moved into place.
/// `progress` gets (bytes so far, total or 0).
pub fn download(url: &str, target: &Path, expected: &str, algo: Algo, jar: bool, progress: &mut dyn FnMut(u64, u64)) -> Res<()> {
    download_as(url, None, target, expected, algo, jar, progress)
}

/// `download` with a session token for luka's API.
pub fn download_as(url: &str, token: Option<&str>, target: &Path, expected: &str, algo: Algo, jar: bool, progress: &mut dyn FnMut(u64, u64)) -> Res<()> {
    let mut last = String::new();
    for attempt in 0..ATTEMPTS {
        match download_once(url, token, target, expected, algo, jar, progress) {
            Ok(()) => return Ok(()),
            Err(e) if e.starts_with(GONE) => return Err(e[GONE.len()..].to_string()),
            Err(e) => last = e,
        }
        if attempt + 1 < ATTEMPTS {
            backoff(attempt);
        }
    }
    Err(last)
}

fn download_once(url: &str, token: Option<&str>, target: &Path, expected: &str, algo: Algo, jar: bool, progress: &mut dyn FnMut(u64, u64)) -> Res<()> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let part = PathBuf::from(format!("{}.part", target.display()));
    let mut request = client().get(url);
    if let Some(t) = token {
        request = request.bearer_auth(t);
    }
    let mut r = request.send().map_err(|e| e.to_string())?;
    let code = r.status().as_u16();
    if code == 404 || code == 403 || code == 410 {
        return Err(format!("{GONE}HTTP {code} from {url}"));
    }
    if code != 200 {
        return Err(format!("HTTP {code} from {url}"));
    }
    let total = r.content_length().unwrap_or(0);
    {
        let mut out = fs::File::create(&part).map_err(|e| e.to_string())?;
        let mut buf = vec![0u8; 64 * 1024];
        let mut done = 0u64;
        loop {
            let n = r.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            done += n as u64;
            progress(done, total);
        }
    }
    let len = fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    if len == 0 {
        let _ = fs::remove_file(&part);
        return Err(format!("Empty download from {url}"));
    }
    if !expected.trim().is_empty() && !hash_matches(&part, expected, algo) {
        let _ = fs::remove_file(&part);
        return Err(format!("Hash mismatch for {}", file_name(target)));
    }
    if jar && !valid_jar(&part) {
        let _ = fs::remove_file(&part);
        return Err(format!("Empty or broken jar {}", file_name(target)));
    }
    rename_retry(&part, target).map_err(|e| e.to_string())
}

pub fn file_name(p: &Path) -> String {
    p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> Res<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let part = PathBuf::from(format!("{}.part", path.display()));
    fs::write(&part, bytes).map_err(|e| e.to_string())?;
    rename_retry(&part, path).map_err(|e| e.to_string())
}

/// Non-empty, non-comment lines of a list file (classpath.txt, jvmargs.txt ...), backslashes as slashes.
pub fn lines(path: &Path) -> Vec<String> {
    fs::read_to_string(path)
        .map(|t| {
            t.lines()
                .map(|l| l.trim())
                .filter(|l| !l.is_empty() && !l.starts_with('#'))
                .map(|l| l.replace('\\', "/"))
                .collect()
        })
        .unwrap_or_default()
}

/// A plain file name from the update list (no folders, no ..).
pub fn safe_name(name: &str) -> Res<String> {
    let ok = !name.is_empty()
        && !name.contains("..")
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains(':')
        && Path::new(name).file_name().map(|f| f == name).unwrap_or(false);
    if ok { Ok(name.to_string()) } else { Err(format!("Unsafe file name: {name}")) }
}

pub fn safe_path(path: &str) -> Res<String> {
    if path.is_empty() || path.contains("..") || path.starts_with('/') || path.contains('\\') || path.contains(':') {
        return Err(format!("Unsafe library path: {path}"));
    }
    Ok(path.to_string())
}

/// A rename that waits out a virus scanner or indexer briefly holding a fresh file (Windows answers "Access is denied").
pub fn rename_retry(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut last = None;
    for attempt in 0..20u64 {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last = Some(e);
                std::thread::sleep(Duration::from_millis(250 + attempt * 100));
            }
        }
    }
    Err(last.unwrap())
}

pub fn delete_tree(path: &Path) {
    if path.is_dir() {
        let _ = fs::remove_dir_all(path);
    } else if path.exists() {
        let _ = fs::remove_file(path);
    }
}

/// This PC's memory in MB (0 when unknown).
#[cfg(windows)]
pub fn total_memory_mb() -> u64 {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    unsafe {
        let mut status: MEMORYSTATUSEX = std::mem::zeroed();
        status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut status) != 0 {
            return status.ullTotalPhys / 1_048_576;
        }
    }
    0
}

#[cfg(not(windows))]
pub fn total_memory_mb() -> u64 {
    fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|t| {
            t.lines()
                .find(|l| l.starts_with("MemTotal:"))
                .and_then(|l| l.split_whitespace().nth(1).and_then(|kb| kb.parse::<u64>().ok()))
        })
        .map(|kb| kb / 1024)
        .unwrap_or(0)
}

/// Runs a small helper program without flashing a console window.
pub fn quiet_command(program: &str) -> std::process::Command {
    #[allow(unused_mut)]
    let mut c = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

/// The key of this system in the update list's per-system Java map.
pub fn platform_id() -> &'static str {
    if cfg!(windows) {
        "windows-x64"
    } else if cfg!(target_os = "linux") {
        "linux-x64"
    } else {
        "other"
    }
}

/// Mojang's name for this system in library rules.
pub fn rule_name() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        "osx"
    }
}

pub fn javaw_name() -> &'static str {
    if cfg!(windows) { "javaw.exe" } else { "java" }
}

pub fn java_cli_name() -> &'static str {
    if cfg!(windows) { "java.exe" } else { "java" }
}

pub fn path_sep() -> char {
    if cfg!(windows) { ';' } else { ':' }
}

pub fn now_ms() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
}

pub fn modified_ms(path: &Path) -> u128 {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// The `str` of a JSON value, or "".
pub fn s(v: &serde_json::Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

pub fn arr(v: &serde_json::Value) -> &[serde_json::Value] {
    v.as_array().map(|a| a.as_slice()).unwrap_or(&[])
}
