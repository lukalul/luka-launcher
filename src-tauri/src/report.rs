//! Send logs (ported from LogReport.java): the logs luka's team needs, zipped, sign-in secrets and personal details
//! taken out of every file, and sent to api.luka.wtf (/v1/report/logs) only when the player presses Send.

use crate::scrub;
use crate::settings::Settings;
use crate::util::{self, Res};
use crate::versions::GameVersion;
use serde::Serialize;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const API: &str = "https://api.luka.wtf";
const MAX_ZIP: usize = 7 * 1024 * 1024;
const MAX_TEXT: u64 = 2 * 1024 * 1024;
/// How much of an unpacked .gz log is taken.
const MAX_UNPACKED: u64 = 64 * 1024 * 1024;
const WEEK_MS: u128 = 7 * 24 * 3600 * 1000;

/// The console (stdout and stderr) of the last game that ended with an error.
pub static LAST_CONSOLE: Mutex<String> = Mutex::new(String::new());
/// The console of the failed game before it, e.g. the Vulkan run that ended in the switch to Normal.
pub static PREVIOUS_CONSOLE: Mutex<String> = Mutex::new(String::new());
/// What the Vulkan renderer writes into the game folder when it dies.
pub const VULKAN_CRASH_FILE: &str = "luka-vulkan-crash.txt";

/// Keeps the console of a game that ended with an error; the one kept before moves to `PREVIOUS_CONSOLE`.
pub fn keep_console(tail: &str, renderer: &str, code: i32) {
    let text = format!("[luka launcher] renderer {renderer}, exit code {code}\n{tail}");
    let mut last = LAST_CONSOLE.lock().unwrap();
    let before = std::mem::replace(&mut *last, text);
    if !before.is_empty() {
        *PREVIOUS_CONSOLE.lock().unwrap() = before;
    }
}

pub const PARTS: &[(&str, &str)] = &[
    ("game_log", "Game log (last 3 sessions, without chat)"),
    ("crashes", "Crash reports (last week)"),
    ("profiler", "FPS Profiler results"),
    ("renders", "Replay render logs"),
    ("launcher_log", "Launcher log"),
    ("settings", "Video and replay settings"),
    ("system", "System and mod list (OS, CPU and GPU names, memory, mod files)"),
];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Built {
    pub files: Vec<String>,
    pub bytes: usize,
}

struct Zip {
    w: zip::ZipWriter<std::io::Cursor<Vec<u8>>>,
    files: Vec<String>,
}

impl Zip {
    fn put(&mut self, name: &str, text: &str) -> Res<()> {
        let text = scrub::personal(&scrub::clean(text));
        self.w.start_file(name, zip::write::SimpleFileOptions::default()).map_err(|e| e.to_string())?;
        self.w.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
        self.files.push(name.to_string());
        Ok(())
    }

    /// A text file's last 2 MB; `chat_free`: lines of game chat taken out. A file that cannot be read is left out.
    fn text(&mut self, name: &str, f: &Path, chat_free: bool) -> Res<()> {
        if !f.is_file() {
            return Ok(());
        }
        let buf = match tail(f) {
            Ok(b) => b,
            Err(e) => {
                util::log(&format!("Send logs: {name} left out ({e})"));
                return Ok(());
            }
        };
        let mut text = String::from_utf8_lossy(&buf).into_owned();
        if chat_free {
            text = scrub::without_chat(&text);
        }
        self.put(name, &text)
    }

    /// An older gzipped game log: unpacked, chat and secrets out, packed again. Of a damaged one, what can be read.
    fn gz(&mut self, name: &str, f: &Path) -> Res<()> {
        if !f.is_file() || std::fs::metadata(f).map(|m| m.len() > MAX_TEXT).unwrap_or(true) {
            return Ok(());
        }
        let Some(text) = std::fs::read(f).ok().and_then(|raw| scrub::gunzip_readable(&raw, MAX_UNPACKED)) else {
            util::log(&format!("Send logs: {name} left out (not readable)"));
            return Ok(());
        };
        let data = scrub::gzip(&scrub::personal(&scrub::clean(&scrub::without_chat(&text)))).map_err(|e| e.to_string())?;
        self.w.start_file(name, zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored)).map_err(|e| e.to_string())?;
        self.w.write_all(&data).map_err(|e| e.to_string())?;
        self.files.push(name.to_string());
        Ok(())
    }
}

/// The last 2 MB of a file.
fn tail(f: &Path) -> std::io::Result<Vec<u8>> {
    let mut file = std::fs::File::open(f)?;
    let len = file.metadata()?.len();
    let n = len.min(MAX_TEXT);
    file.seek(SeekFrom::Start(len - n))?;
    let mut buf = Vec::new();
    file.take(n).read_to_end(&mut buf)?;
    Ok(buf)
}

/// The newest files in `dir` whose name passes, at most `count`, none older than `max_age` (0: any age).
fn newest(dir: &Path, test: impl Fn(&str) -> bool, count: usize, max_age: u128) -> Vec<PathBuf> {
    let mut files: Vec<(u128, PathBuf)> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.path().is_file() && test(&e.file_name().to_string_lossy()))
                .map(|e| (util::modified_ms(&e.path()), e.path()))
                .collect()
        })
        .unwrap_or_default();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    let now = util::now_ms();
    files.into_iter().filter(|(t, _)| max_age == 0 || now.saturating_sub(*t) <= max_age).take(count).map(|(_, p)| p).collect()
}

fn names(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".jar")).collect())
        .unwrap_or_default();
    out.sort();
    out
}

/// The newest luka version in the saved update list (its first changelog entry), or "".
pub fn luka_version() -> String {
    crate::manifest::load_cached()
        .and_then(|m| m["changelog"][0]["version"].as_str().map(String::from))
        .filter(|v| v.chars().all(|c| c.is_ascii_digit() || c == '.'))
        .unwrap_or_default()
}

/// Builds the zip. `note`: what the player wrote; `parts`: what they chose to send.
pub fn build(note: &str, parts: &[String]) -> Res<(Vec<u8>, Built)> {
    let root = util::root();
    let settings = Settings::load();
    let version = GameVersion::of(&settings.version_id());
    let home = version.home(root);
    let game = home.join("game");
    let has = |p: &str| parts.iter().any(|x| x == p);
    let mut z = Zip { w: zip::ZipWriter::new(std::io::Cursor::new(Vec::new())), files: vec![] };
    if has("game_log") {
        z.text("game/latest.log", &game.join("logs/latest.log"), true)?;
        // what every frozen frame was waiting for (cbui's StallLog)
        z.text("game/luka-stalls.log", &game.join("logs/luka-stalls.log"), true)?;
        for f in newest(&game.join("logs"), |n| n.ends_with(".log.gz"), 2, 0) {
            z.gz(&format!("game/{}", util::file_name(&f)), &f)?;
        }
        for (name, console) in [("game/console.txt", &LAST_CONSOLE), ("game/console-previous.txt", &PREVIOUS_CONSOLE)] {
            let console = console.lock().unwrap().clone();
            if !console.is_empty() {
                z.put(name, &scrub::without_chat(&console))?;
            }
        }
    }
    if has("crashes") {
        for f in newest(&game.join("crash-reports"), |n| n.ends_with(".txt"), 3, WEEK_MS) {
            z.text(&format!("crash-reports/{}", util::file_name(&f)), &f, false)?;
        }
        for f in newest(&game, |n| n.starts_with("hs_err_pid") && n.ends_with(".log"), 2, WEEK_MS) {
            z.text(&format!("java-crashes/{}", util::file_name(&f)), &f, false)?;
        }
        for f in newest(&game, |n| n == VULKAN_CRASH_FILE, 1, WEEK_MS) {
            z.text(&format!("game/{VULKAN_CRASH_FILE}"), &f, false)?;
        }
    }
    if has("profiler") {
        for f in newest(&game.join("config"), |n| n.starts_with("luka-profile-") && n.ends_with(".txt"), 3, 0) {
            z.text(&format!("fps-profiler/{}", util::file_name(&f)), &f, false)?;
        }
    }
    if has("renders") {
        for f in newest(&game.join("subframe/logs"), |n| n.ends_with(".log"), 5, 0) {
            z.text(&format!("replay-renders/{}", util::file_name(&f)), &f, false)?;
        }
    }
    if has("settings") {
        z.text("settings/options.txt", &game.join("options.txt"), false)?;
        z.text("settings/subframe.properties", &game.join("config/subframe.properties"), false)?;
    }
    if has("launcher_log") {
        z.text("launcher/launcher.log", &root.join("launcher.log"), false)?;
    }
    let system = has("system");
    let mut report = serde_json::Map::new();
    let mut kv = |k: &str, v: String| {
        report.insert(k.into(), serde_json::Value::String(v));
    };
    kv("created", chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string());
    kv("source", "launcher".into());
    kv("launcher", format!("next-{}", env!("CARGO_PKG_VERSION")));
    kv("minecraft", version.id.into());
    kv("renderer", settings.renderer().into());
    kv("frameDecoupling", settings.frame_decoupling().to_string());
    kv("oldOverlays", settings.old_overlays().to_string());
    kv("luka", luka_version());
    if let Some(b) = crate::branches::chosen() {
        kv("branch", format!("{} {}", b.id, b.version));
    }
    if system {
        kv("os", format!("{} {}", std::env::consts::OS, std::env::consts::ARCH));
        kv("hardware", format!("{} / {}", crate::diagnosis::cpu_name(), crate::diagnosis::gpu_name()));
        kv("memoryMb", util::total_memory_mb().to_string());
        kv("gameRamMb", settings.ram_mb().to_string());
    }
    kv("note", note.trim().to_string());
    report.insert("parts".into(), serde_json::json!(parts));
    let mut mods = vec![];
    if system {
        mods.extend(names(&game.join("mods")));
        mods.extend(names(&home.join("renderers").join(settings.renderer())));
    }
    report.insert("mods".into(), serde_json::json!(mods));
    report.insert("files".into(), serde_json::json!(z.files.clone()));
    let json = serde_json::to_string_pretty(&serde_json::Value::Object(report)).map_err(|e| e.to_string())?;
    z.put("report.json", &json)?;
    let files = z.files.clone();
    let bytes = z.w.finish().map_err(|e| e.to_string())?.into_inner();
    if bytes.len() > MAX_ZIP {
        return Err(format!("The logs are too large to send ({} MB)", bytes.len() >> 20));
    }
    let size = bytes.len();
    Ok((bytes, Built { files, bytes: size }))
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

/// Sends the zip; returns the report id luka's team asks for.
pub fn send(zip: Vec<u8>, crash: bool) -> Res<String> {
    let install_id = crate::game::install_id(util::root());
    let url = format!(
        "{API}/v1/report/logs?installId={}&version={}&source=launcher{}",
        enc(&install_id),
        enc(&luka_version()),
        if crash { "&kind=crash" } else { "" }
    );
    let r = util::client()
        .post(url)
        .header("Content-Type", "application/zip")
        .timeout(std::time::Duration::from_secs(60))
        .body(zip)
        .send()
        .map_err(|e| format!("Could not reach luka's server: {e}"))?;
    let code = r.status().as_u16();
    let body: serde_json::Value = serde_json::from_str(&r.text().unwrap_or_default()).unwrap_or_default();
    if code != 200 {
        let e = util::s(&body["error"]);
        return Err(if e.is_empty() { format!("The service answered {code}") } else { e });
    }
    let id = util::s(&body["report"]);
    if id.is_empty() {
        return Err("The service gave no report id".into());
    }
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damaged_logs_do_not_stop_the_report() {
        let dir = std::env::temp_dir().join(format!("luka-report-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // lines that do not pack well, so half the file still holds some of them
        let lines: String = (0..20_000u64).map(|i| format!("line {i} {:x}\n", i.wrapping_mul(0x9E37_79B9_7F4A_7C15))).collect();
        let whole = scrub::gzip(&lines).unwrap();
        let cut = dir.join("cut.log.gz");
        std::fs::write(&cut, &whole[..whole.len() / 2]).unwrap();
        let junk = dir.join("junk.log.gz");
        std::fs::write(&junk, b"not a gzip file").unwrap();
        let bytes = dir.join("latest.log");
        std::fs::write(&bytes, b"first\n\xff\xfe\x80 broken\nlast\n").unwrap();
        let mut z = Zip { w: zip::ZipWriter::new(std::io::Cursor::new(Vec::new())), files: vec![] };
        z.gz("cut.log.gz", &cut).unwrap();
        z.gz("junk.log.gz", &junk).unwrap();
        z.text("latest.log", &bytes, true).unwrap();
        assert_eq!(z.files, vec!["cut.log.gz", "latest.log"]);
        let mut out = zip::ZipArchive::new(z.w.finish().unwrap()).unwrap();
        let mut packed = Vec::new();
        out.by_name("cut.log.gz").unwrap().read_to_end(&mut packed).unwrap();
        let text = scrub::gunzip(&packed).unwrap();
        assert!(text.starts_with("line 0 ") && text.contains("line 1000 "));
        let mut text = String::new();
        out.by_name("latest.log").unwrap().read_to_string(&mut text).unwrap();
        assert!(text.contains("first") && text.contains("broken") && text.contains("last"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Builds a report from `LUKA_HOME` (a test folder) and writes it next to it; skipped without LUKA_TEST_REPORT.
    #[test]
    fn builds_a_scrubbed_report() {
        let Ok(out) = std::env::var("LUKA_TEST_REPORT") else { return };
        let parts: Vec<String> = PARTS.iter().map(|(k, _)| k.to_string()).collect();
        let (zip, built) = build("test note", &parts).expect("report builds");
        assert!(built.files.contains(&"report.json".to_string()));
        std::fs::write(out, zip).unwrap();
    }
}
