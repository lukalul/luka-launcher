//! Java's start-up cache (JEP 483, `-XX:AOTCache`) for 1.8.9 and 1.7.10. After a game has closed the launcher runs the same
//! Java command once more with `-Dluka.warm=true`: the game then only loads its classes and ends before it opens a window
//! (`dev.cbui.Warm` in luka's own mod). A second Java run turns that recording into the cache, and later starts use it.
//! Both runs have the lowest priority, and Play stops them. Everything here may fail without the player noticing: the game
//! then starts as it always did.

use crate::util;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Where the files of one version live: `<home>/warm`.
pub struct Files {
    pub dir: PathBuf,
}

/// What a cache depends on, as 16 hex digits: the Java program and every class path entry (path, size, changed when) and the
/// Java options before `-cp`, but not `-D...`, `-Xmx...`, `-Xms...` and `-XX:AOTCache=...`. None: this command gets no cache
/// (no `-cp`, a class path entry is missing, or the player's options already deal with such caches or load an agent:
/// `-XX:AOT...`, `-XX:SharedArchiveFile...`, `-XX:+AutoCreateSharedArchive`, `-Xshare...`, `-agent...`, `-javaagent...`).
pub fn stamp(command: &[String]) -> Option<String> {
    use sha2::{Digest, Sha256};
    let cp = command.iter().position(|a| a == "-cp")?;
    if cp == 0 {
        return None;
    }
    let classpath = command.get(cp + 1)?;
    let java = command.first()?;
    let mut h = Sha256::new();
    add_file(&mut h, Path::new(java))?;
    for entry in classpath.split(util::path_sep()) {
        if entry.is_empty() {
            return None;
        }
        add_file(&mut h, Path::new(entry))?;
    }
    for opt in &command[1..cp] {
        if opt.starts_with("-XX:AOT")
            || opt.starts_with("-XX:SharedArchiveFile")
            || opt.starts_with("-XX:+AutoCreateSharedArchive")
            || opt.starts_with("-Xshare")
            || opt.starts_with("-agent")
            || opt.starts_with("-javaagent")
        {
            return None;
        }
        if opt.starts_with("-D") || opt.starts_with("-Xmx") || opt.starts_with("-Xms") {
            continue;
        }
        h.update(opt.as_bytes());
        h.update(b"\n");
    }
    let hex = hex::encode(h.finalize());
    Some(hex[..16].to_string())
}

fn add_file(h: &mut sha2::Sha256, path: &Path) -> Option<()> {
    use sha2::Digest;
    let m = std::fs::metadata(path).ok()?;
    if !m.is_file() {
        return None;
    }
    h.update(path.display().to_string().as_bytes());
    h.update(b"\0");
    h.update(m.len().to_le_bytes());
    h.update(util::modified_ms(path).to_le_bytes());
    h.update(b"\n");
    Some(())
}

/// The command of the recording run, from the one the game starts with.
pub fn recording(command: &[String], files: &Files, mods: &Path, stamp: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(command.len() + 8);
    let mut i = 0;
    while i < command.len() {
        let a = &command[i];
        if a == "-cp" {
            // the warm options go before the class path, like the game's own Java options
            out.push("-Xms256m".into());
            out.push("-Xmx1024m".into());
            out.push("-Dluka.warm=true".into());
            out.push("-Ddev.live.off=true".into()); // no live updates into a run that ends at once
            out.push("-XX:AOTMode=record".into());
            out.push(format!("-XX:AOTConfiguration={}", files.dir.join(format!("{stamp}.conf")).display()));
            out.push(format!("-Dfabric.modsFolder={}", mods.display()));
            out.push(a.clone());
            i += 1;
            continue;
        }
        if a.starts_with("-Xms") || a.starts_with("-Xmx") || a.starts_with("-Dluka.join=") || a.starts_with("-XX:AOTCache=") {
            i += 1;
            continue;
        }
        if a == "--username" || a == "--uuid" || a == "--accessToken" || a == "--gameDir" {
            out.push(a.clone());
            let value = match a.as_str() {
                "--username" => "Player".to_string(),
                "--uuid" => "0".repeat(32),
                "--accessToken" => "0".to_string(),
                "--gameDir" => files.dir.join("run").display().to_string(),
                _ => String::new(),
            };
            out.push(value);
            i += 2;
            continue;
        }
        out.push(a.clone());
        i += 1;
    }
    out
}

/// The command that makes the cache from the recording.
pub fn creating(command: &[String], files: &Files, stamp: &str) -> Vec<String> {
    let Some(cp) = command.iter().position(|a| a == "-cp") else { return vec![] };
    let classpath = command.get(cp + 1).cloned().unwrap_or_default();
    let mut out = vec![command[0].clone()];
    for opt in &command[1..cp] {
        if opt.starts_with("-D") || opt.starts_with("-Xms") || opt.starts_with("-Xmx") || opt.starts_with("-XX:AOTCache=") {
            continue;
        }
        out.push(opt.clone());
    }
    out.push("-Xms256m".into());
    out.push("-Xmx1024m".into());
    out.push("-XX:AOTMode=create".into());
    out.push(format!("-XX:AOTConfiguration={}", files.dir.join(format!("{stamp}.conf")).display()));
    out.push(format!("-XX:AOTCache={}", files.dir.join(format!("{stamp}.part")).display()));
    out.push("-cp".into());
    out.push(classpath);
    out
}

/// Adds the cache to the game's command when there is one that fits it.
pub fn apply(command: &mut Vec<String>, home: &Path) {
    let Some(stamp) = stamp(command) else { return };
    let cache = home.join("warm").join(format!("{stamp}.aot"));
    if !cache.is_file() {
        return;
    }
    command.insert(1, format!("-XX:AOTCache={}", cache.display()));
}

/// Whether luka's own mod in this folder knows `luka.warm`. With an older one the recording run would open the real game.
pub fn supported(mods: &Path) -> bool {
    let Ok(rd) = std::fs::read_dir(mods) else { return false };
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if !name.starts_with("cbui-ornithe-") || !name.ends_with(".jar") {
            continue;
        }
        let Ok(f) = std::fs::File::open(entry.path()) else { continue };
        if let Ok(mut z) = zip::ZipArchive::new(f) {
            if z.by_name("dev/cbui/Warm.class").is_ok() {
                return true;
            }
        }
    }
    false
}

// ---------------------------------------------------------------- making the cache

static BUSY: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);
static CHILD: Mutex<Option<Child>> = Mutex::new(None);

struct Busy;
impl Busy {
    fn take() -> Option<Busy> {
        if BUSY.swap(true, Ordering::SeqCst) {
            None
        } else {
            Some(Busy)
        }
    }
}
impl Drop for Busy {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::SeqCst);
    }
}

enum Outcome {
    Exited(ExitStatus),
    TimedOut,
    Stopped,
    Failed,
}

#[cfg(windows)]
const IDLE_PRIORITY_CLASS: u32 = 0x0000_0040;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Makes the cache for this command in the background. Everything may fail without the player noticing.
pub fn make(command: Vec<String>, home: PathBuf, mods: PathBuf) {
    let Some(_guard) = Busy::take() else { return };
    STOP.store(false, Ordering::SeqCst);
    let files = Files { dir: home.join("warm") };
    cleanup(&files);
    let Some(key) = stamp(&command) else { return };
    if !supported(&mods) {
        return;
    }
    let cache = files.dir.join(format!("{key}.aot"));
    if cache.exists() || files.dir.join(format!("{key}.failed")).exists() {
        return;
    }
    if !enough_space(&home) {
        return;
    }
    let started = Instant::now();
    if std::fs::create_dir_all(files.dir.join("run")).is_err() {
        return;
    }
    let conf = files.dir.join(format!("{key}.conf"));
    let rec = recording(&command, &files, &mods, &key);
    let outcome = run_limited(&rec, &files.dir.join("run"), Duration::from_secs(120));
    if matches!(outcome, Outcome::Stopped) {
        cleanup(&files);
        util::log(&format!("warm: stopped after {:.1} s", started.elapsed().as_secs_f64()));
        return;
    }
    let rec_ok = !matches!(outcome, Outcome::TimedOut | Outcome::Failed) && nonempty(&conf);
    if !rec_ok {
        fail(&files, &key, started);
        return;
    }
    if stamp(&command).as_deref() != Some(key.as_str()) {
        cleanup(&files);
        util::log(&format!("warm: files changed during recording, skipped ({:.1} s)", started.elapsed().as_secs_f64()));
        return;
    }
    let create = creating(&command, &files, &key);
    let part = files.dir.join(format!("{key}.part"));
    let outcome = run_limited(&create, &files.dir.join("run"), Duration::from_secs(120));
    if matches!(outcome, Outcome::Stopped) {
        cleanup(&files);
        util::log(&format!("warm: stopped after {:.1} s", started.elapsed().as_secs_f64()));
        return;
    }
    let made = matches!(outcome, Outcome::Exited(ref s) if s.success()) && nonempty(&part);
    if made && util::rename_retry(&part, &cache).is_ok() {
        cleanup(&files);
        keep_only(&files, &cache);
        util::log(&format!("warm: cache ready in {:.1} s", started.elapsed().as_secs_f64()));
        return;
    }
    fail(&files, &key, started);
}

/// Stops a running make (Play was pressed). A stop is not a failure.
pub fn stop() {
    STOP.store(true, Ordering::SeqCst);
    let mut slot = CHILD.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(mut child) = slot.take() {
        let _ = child.kill();
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
                _ => break,
            }
        }
    }
}

/// A start with the cache went wrong: drop every cache and remember not to make it again.
pub fn spoiled(home: &Path) {
    let dir = home.join("warm");
    let Ok(rd) = std::fs::read_dir(&dir) else { return };
    for entry in rd.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("aot") {
            let _ = std::fs::remove_file(&path);
            let _ = std::fs::write(path.with_extension("failed"), "");
        }
    }
}

fn fail(files: &Files, stamp: &str, started: Instant) {
    cleanup(files);
    let _ = std::fs::write(files.dir.join(format!("{stamp}.failed")), "");
    util::log(&format!("warm: no cache after {:.1} s", started.elapsed().as_secs_f64()));
}

fn nonempty(path: &Path) -> bool {
    std::fs::metadata(path).map(|m| m.is_file() && m.len() > 0).unwrap_or(false)
}

/// Removes the temporary files of a run: the recording, the half-written cache and the run folder.
fn cleanup(files: &Files) {
    let Ok(rd) = std::fs::read_dir(&files.dir) else { return };
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.ends_with(".conf") || name.ends_with(".part") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    let _ = std::fs::remove_dir_all(files.dir.join("run"));
}

/// After a new cache is in place, older caches and failure marks are no longer needed.
fn keep_only(files: &Files, keep: &Path) {
    let Ok(rd) = std::fs::read_dir(&files.dir) else { return };
    for entry in rd.flatten() {
        let path = entry.path();
        if path == keep {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.ends_with(".aot") || name.ends_with(".failed") {
            let _ = std::fs::remove_file(&path);
        }
    }
}

fn build_command(cmd: &[String]) -> Command {
    #[cfg(unix)]
    {
        let mut c = Command::new("nice");
        c.arg("-n").arg("19").arg(&cmd[0]).args(&cmd[1..]);
        c
    }
    #[cfg(not(unix))]
    {
        let mut c = Command::new(&cmd[0]);
        c.args(&cmd[1..]);
        c
    }
}

fn run_limited(cmd: &[String], cwd: &Path, limit: Duration) -> Outcome {
    if cmd.is_empty() {
        return Outcome::Failed;
    }
    if STOP.load(Ordering::SeqCst) {
        return Outcome::Stopped;
    }
    let mut c = build_command(cmd);
    c.current_dir(cwd).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(IDLE_PRIORITY_CLASS | CREATE_NO_WINDOW);
    }
    let child = match c.spawn() {
        Ok(ch) => ch,
        Err(_) => return Outcome::Failed,
    };
    *CHILD.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);
    let started = Instant::now();
    loop {
        if STOP.load(Ordering::SeqCst) {
            kill_child();
            return Outcome::Stopped;
        }
        {
            let mut slot = CHILD.lock().unwrap_or_else(|e| e.into_inner());
            match slot.as_mut() {
                Some(child) => match child.try_wait() {
                    Ok(Some(status)) => {
                        *slot = None;
                        return Outcome::Exited(status);
                    }
                    Ok(None) => {}
                    Err(_) => {
                        let _ = child.kill();
                        let _ = child.wait();
                        *slot = None;
                        return Outcome::Failed;
                    }
                },
                None => return Outcome::Stopped,
            }
        }
        if started.elapsed() >= limit {
            kill_child();
            return Outcome::TimedOut;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn kill_child() {
    let mut slot = CHILD.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(mut child) = slot.take() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[cfg(windows)]
fn enough_space(dir: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let mut free: u64 = 0;
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
    ok == 0 || free >= 1_073_741_824
}

#[cfg(not(windows))]
fn enough_space(_dir: &Path) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch(PathBuf);
    impl Scratch {
        fn new(name: &str) -> Scratch {
            let dir = std::env::temp_dir().join(format!("luka-warm-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("game/mods")).unwrap();
            for f in ["java.exe", "a.jar", "b.jar"] {
                std::fs::write(dir.join(f), f).unwrap();
            }
            Scratch(dir)
        }
        fn path(&self, name: &str) -> String {
            self.0.join(name).display().to_string()
        }
        fn command(&self) -> Vec<String> {
            let cp = format!("{}{}{}", self.path("a.jar"), crate::util::path_sep(), self.path("b.jar"));
            ["-Djava.net.preferIPv4Stack=true", "-XX:+UseG1GC", "-Xms1024m", "-Xmx4096m", "-Dluka.home=x", "-Dluka.join=eu.example.org", "-Dfabric.addMods=r/vulkan"]
                .iter()
                .map(|s| s.to_string())
                .fold(vec![self.path("java.exe")], |mut all, a| {
                    all.push(a);
                    all
                })
                .into_iter()
                .chain(["-cp".into(), cp, crate::game::MAIN_CLASS.into()])
                .chain(["--username", "Somebody", "--version", "luka", "--gameDir", "g", "--assetsDir", "as", "--uuid", "1234abcd", "--accessToken", "SECRET.TOKEN", "--userProperties", "{}", "--userType", "msa"].map(String::from))
                .collect()
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn swap(c: &[String], from: &str, to: &str) -> Vec<String> {
        c.iter().map(|a| if a == from { to.to_string() } else { a.clone() }).collect()
    }

    #[test]
    fn the_stamp_follows_java_its_options_and_the_class_path_only() {
        let s = Scratch::new("stamp");
        let c = s.command();
        let first = stamp(&c).unwrap();
        assert_eq!(first.len(), 16);
        assert!(first.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(Some(&first), stamp(&swap(&c, "-Xmx4096m", "-Xmx2048m")).as_ref());
        assert_eq!(Some(&first), stamp(&swap(&c, "-Xms1024m", "-Xms512m")).as_ref());
        assert_eq!(Some(&first), stamp(&swap(&c, "-Dluka.join=eu.example.org", "-Dluka.noHitDelay=true")).as_ref());
        assert_eq!(Some(&first), stamp(&swap(&c, "SECRET.TOKEN", "OTHER")).as_ref());
        assert_ne!(Some(&first), stamp(&swap(&c, "-XX:+UseG1GC", "-XX:+UseZGC")).as_ref());
        std::fs::write(s.0.join("b.jar"), "another size").unwrap();
        assert_ne!(Some(&first), stamp(&c).as_ref());
        std::fs::remove_file(s.0.join("b.jar")).unwrap();
        assert_eq!(None, stamp(&c));
    }

    #[test]
    fn the_players_own_cache_options_and_agents_switch_it_off() {
        let s = Scratch::new("own");
        for own in ["-XX:AOTCache=mine", "-XX:AOTMode=off", "-XX:SharedArchiveFile=x", "-XX:+AutoCreateSharedArchive", "-Xshare:off", "-agentlib:jdwp", "-javaagent:x.jar"] {
            assert_eq!(None, stamp(&swap(&s.command(), "-Dluka.home=x", own)), "{own}");
        }
        assert_eq!(None, stamp(&["java".to_string()]));
    }

    #[test]
    fn the_recording_run_has_no_secrets_and_its_own_folder() {
        let s = Scratch::new("record");
        let files = Files { dir: s.0.join("warm") };
        let mods = s.0.join("game/mods");
        let r = recording(&s.command(), &files, &mods, "0123456789abcdef");
        let text = r.join(" ");
        for no in ["SECRET.TOKEN", "1234abcd", "Somebody", "luka.join", "-Xms1024m", "-Xmx4096m"] {
            assert!(!text.contains(no), "{no}");
        }
        let after = |k: &str| r[r.iter().position(|a| a == k).unwrap() + 1].clone();
        assert_eq!(after("--accessToken"), "0");
        assert_eq!(after("--gameDir"), s.path("warm/run").replace('/', std::path::MAIN_SEPARATOR_STR));
        assert_eq!(after("-cp"), s.command()[s.command().iter().position(|a| a == "-cp").unwrap() + 1]);
        let options = &r[1..r.iter().position(|a| a == "-cp").unwrap()];
        let has = |a: String| options.contains(&a);
        assert!(has("-Dluka.warm=true".into()) && has("-XX:AOTMode=record".into()) && has("-XX:+UseG1GC".into()) && has("-Dfabric.addMods=r/vulkan".into()));
        assert!(has(format!("-XX:AOTConfiguration={}", files.dir.join("0123456789abcdef.conf").display())));
        assert!(has(format!("-Dfabric.modsFolder={}", mods.display())));
        assert!(has("-Ddev.live.off=true".into()));
        assert!(has("-Xms256m".into()) && has("-Xmx1024m".into()));
        assert!(r.contains(&crate::game::MAIN_CLASS.to_string()));
    }

    #[test]
    fn the_cache_is_made_from_the_recording_with_the_same_options() {
        let s = Scratch::new("create");
        let files = Files { dir: s.0.join("warm") };
        let c = creating(&s.command(), &files, "0123456789abcdef");
        let text = c.join(" ");
        assert!(!text.contains("SECRET.TOKEN") && !text.contains("--gameDir") && !text.contains("luka.warm"));
        assert!(c.contains(&"-XX:AOTMode=create".to_string()) && c.contains(&"-XX:+UseG1GC".to_string()) && c.contains(&"-Xmx1024m".to_string()));
        assert!(c.contains(&format!("-XX:AOTConfiguration={}", files.dir.join("0123456789abcdef.conf").display())));
        // written beside and renamed once it is whole
        assert!(c.contains(&format!("-XX:AOTCache={}", files.dir.join("0123456789abcdef.part").display())));
        assert_eq!(c[c.len() - 2], "-cp");
    }

    #[test]
    fn only_a_cache_that_fits_is_used() {
        let s = Scratch::new("apply");
        let plain = s.command();
        let mut c = plain.clone();
        apply(&mut c, &s.0);
        assert_eq!(c, plain);
        let warm = s.0.join("warm");
        std::fs::create_dir_all(&warm).unwrap();
        std::fs::write(warm.join("0000000000000000.aot"), "old").unwrap();
        apply(&mut c, &s.0);
        assert_eq!(c, plain);
        let cache = warm.join(format!("{}.aot", stamp(&plain).unwrap()));
        std::fs::write(&cache, "x").unwrap();
        apply(&mut c, &s.0);
        assert_eq!(c[1], format!("-XX:AOTCache={}", cache.display()));
        assert_eq!(c[2..], plain[1..]);
    }

    /// The whole thing with a real install: LUKA_HOME=<a copy> LUKA_TEST_WARM=1.8.9|1.7.10; skipped otherwise. Opens no window.
    #[test]
    fn a_real_install_gets_its_cache() {
        let Ok(version) = std::env::var("LUKA_TEST_WARM") else { return };
        let root = crate::util::root();
        let v = crate::versions::GameVersion::of(&version);
        let id = crate::game::Identity { name: "Player".into(), uuid: "0".repeat(32), access_token: "0".into(), user_type: "legacy".into() };
        let java = crate::install::find_usable_runtime(root).unwrap();
        let mut p = crate::game::prepare(root, &v, &crate::settings::Settings::load(), &id, &java, &|_, _| {}, &|_| {}).unwrap();
        make(p.command.clone(), v.home(root), p.game_dir.join("mods"));
        apply(&mut p.command, &v.home(root));
        assert!(p.command[1].starts_with("-XX:AOTCache="), "no cache");
        assert!(!v.home(root).join("warm/run").exists());
    }

    #[test]
    fn an_older_luka_is_never_asked_to_warm_up() {
        let s = Scratch::new("old");
        let mods = s.0.join("game/mods");
        assert!(!supported(&mods));
        let jar = |class: &str| {
            use std::io::Write;
            let mut z = zip::ZipWriter::new(std::fs::File::create(mods.join("cbui-ornithe-0.1.0.jar")).unwrap());
            z.start_file(class, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(b"x").unwrap();
            z.finish().unwrap();
        };
        jar("dev/cbui/Cbui.class");
        assert!(!supported(&mods));
        jar("dev/cbui/Warm.class");
        assert!(supported(&mods));
    }
}
