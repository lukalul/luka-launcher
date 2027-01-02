//! Builds the game's command line and runs it (ported from GameRunner.java): the same Java flags, `-Dluka.*`
//! properties, class path, main class and game arguments for 1.8.9, 1.7.10 and the modern 1.21.11.

use crate::install;
use crate::settings::Settings;
use crate::util::{self, Res};
use crate::versions::GameVersion;
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

pub const MAIN_CLASS: &str = "net.fabricmc.loader.impl.launch.knot.KnotClient";
const ENCRYPTED: &str = ".jar.enc";
/// Output lines kept from the running game (stdout and stderr together, in the order they arrive).
pub const TAIL_LINES: usize = 4000;

/// Who the game starts as. The access token is "0" for offline names.
pub struct Identity {
    pub name: String,
    pub uuid: String,
    pub access_token: String,
    pub user_type: String,
}

pub struct Prepared {
    pub command: Vec<String>,
    pub game_dir: PathBuf,
    /// Environment variables for the game only.
    pub env: Vec<(&'static str, &'static str)>,
}

/// Settings > Frame decoupling, for 1.8.9 and 1.7.10: luka Vulkan reads an environment variable, the Normal renderer a
/// Java property. The game itself shows every frame when neither is given.
fn decoupling(on: bool, renderer: &str) -> (Option<&'static str>, Vec<(&'static str, &'static str)>) {
    match (on, renderer) {
        (false, _) => (None, vec![]),
        (true, "vulkan") => (None, vec![("ASTATINE_PRESENT_DEFER", "1")]),
        (true, _) => (Some("-Dluka.swapGapUs=1000"), vec![]),
    }
}

/// Settings > Old overlay support: read by luka Vulkan for 1.8.9 on Windows.
fn old_overlays(on: bool, renderer: &str, version: &str) -> Option<(&'static str, &'static str)> {
    (on && cfg!(windows) && renderer == "vulkan" && version == "1.8.9").then_some(("ASTATINE_COMPAT", "1"))
}

/// Generated once per luka folder; the game's crash reports carry it (never an account).
pub fn install_id(root: &Path) -> String {
    let file = root.join("install-id.txt");
    if let Ok(t) = std::fs::read_to_string(&file) {
        let t = t.trim().to_lowercase();
        if t.len() == 36 && t.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
            return t;
        }
    }
    let id = uuid::Uuid::new_v4().to_string();
    let _ = std::fs::write(&file, &id);
    id
}

/// The Java launcher's jar, which the game opens for its account window (`--accounts`); both share accounts.properties.
fn java_launcher_jar(root: &Path) -> Option<PathBuf> {
    let jar = root.parent()?.join("app").join("luka-launcher.jar");
    jar.is_file().then_some(jar)
}

fn encrypted_jars(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .map(|rd| rd.flatten().any(|e| e.file_name().to_string_lossy().to_lowercase().ends_with(ENCRYPTED)))
        .unwrap_or(false)
}

/// Whether the file at `path` has this size and CRC-32 (the zip's own record of an entry).
fn same_file(path: &Path, size: u64, crc: u32) -> bool {
    if std::fs::metadata(path).map(|m| !m.is_file() || m.len() != size).unwrap_or(true) {
        return false;
    }
    let mut sum = flate2::Crc::new();
    std::fs::read(path).map(|bytes| sum.update(&bytes)).is_ok() && sum.sum() == crc
}

/// Unpacks the platform libraries of natives/*.jar (old versions) into natives-unpacked. A library already there is kept
/// when it is the jar's, byte for byte; a damaged or half-written one is replaced.
fn unpack_natives(home: &Path) -> Res<PathBuf> {
    let target = home.join("natives-unpacked");
    std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
    let Ok(rd) = std::fs::read_dir(home.join("natives")) else { return Ok(target) };
    let mut done = HashSet::new();
    for jar in rd.flatten() {
        if !jar.file_name().to_string_lossy().ends_with(".jar") {
            continue;
        }
        let f = std::fs::File::open(jar.path()).map_err(|e| e.to_string())?;
        let mut zip = zip::ZipArchive::new(f).map_err(|e| e.to_string())?;
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
            let name = entry.name().to_string();
            if entry.is_dir() || name.starts_with("META-INF") || name.contains('/') {
                continue;
            }
            let out = target.join(&name);
            // the first jar with a name wins; a right copy is left alone (it may be in use)
            if !done.insert(name.clone()) || same_file(&out, entry.size(), entry.crc32()) {
                continue;
            }
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).map_err(|e| format!("{} is damaged ({e}). Use Repair.", util::file_name(&jar.path())))?;
            util::write_atomic(&out, &bytes).map_err(|e| format!("Could not unpack {name} (is the game still running?): {e}"))?;
        }
    }
    Ok(target)
}

fn fill(arg: &str, vars: &HashMap<&str, String>) -> String {
    let mut out = String::new();
    let mut at = 0;
    while let Some(start) = arg[at..].find("${").map(|i| i + at) {
        let Some(end) = arg[start..].find('}').map(|i| i + start) else { break };
        let key = &arg[start + 2..end];
        out.push_str(&arg[at..start]);
        match vars.get(key) {
            Some(v) => out.push_str(v),
            None => out.push_str(&arg[start..=end]),
        }
        at = end + 1;
    }
    out.push_str(&arg[at..]);
    out
}

/// The Java options typed under Settings, after luka's own so a -D the player sets wins. A collector the player picks
/// replaces luka's (Java refuses two), and unknown -XX options are skipped instead of stopping the game.
fn add_player_java_args(command: &mut Vec<String>, settings: &Settings, log: &dyn Fn(&str)) {
    let args = settings.java_args();
    let warning = crate::settings::java_args_warning(&settings.java_args_text());
    if !warning.is_empty() {
        log(&format!("Java arguments: {warning}"));
    }
    if args.is_empty() {
        return;
    }
    log(&format!("Java arguments from Settings: {}", args.join(" ")));
    let is_gc = |a: &str| a.starts_with("-XX:+Use") && a.ends_with("GC") && a[8..a.len() - 2].chars().all(|c| c.is_alphanumeric() || c == '_');
    if args.iter().any(|a| is_gc(a)) {
        command.retain(|a| !is_gc(a));
    }
    command.push("-XX:+IgnoreUnrecognizedVMOptions".into());
    command.extend(args);
}

fn luka_properties(command: &mut Vec<String>, root: &Path) {
    if let Some(jar) = java_launcher_jar(root) {
        command.push(format!("-Dluka.launcher={}", jar.display()));
    }
    command.push(format!("-Dluka.home={}", root.display()));
    command.push(format!("-Dluka.accounts={}", root.join("accounts.properties").display()));
    command.push(format!("-Dluka.installId={}", install_id(root)));
}

fn classpath(home: &Path) -> String {
    let libs = home.join("libs");
    util::lines(&home.join("classpath.txt"))
        .iter()
        .map(|e| libs.join(e).display().to_string())
        .collect::<Vec<_>>()
        .join(&util::path_sep().to_string())
}

/// Everything Play needs before starting: assets, natives, Java, then the command.
pub fn prepare(root: &Path, v: &GameVersion, settings: &Settings, id: &Identity, java: &Path, p: install::Progress, log: &dyn Fn(&str)) -> Res<Prepared> {
    let home = v.home(root);
    if !home.join("libs").is_dir() {
        return Err(format!("Missing the game files ({}). Press Play again to install them.", home.join("libs").display()));
    }
    p("Checking game files", 0.02);
    let launch = install::launch_properties(&home);
    let (index_id, index_url) = if v.modern {
        (launch.get_or("assetIndex", "").to_string(), launch.get_or("assetIndexUrl", "").to_string())
    } else {
        (v.asset_index.unwrap_or("").to_string(), v.asset_index_url.unwrap_or("").to_string())
    };
    install::ensure_assets(root, &index_id, &index_url, p)?;
    p("Unpacking natives", 0.9);
    let natives = if v.modern {
        let n = home.join("natives");
        std::fs::create_dir_all(&n).map_err(|e| e.to_string())?;
        n
    } else {
        unpack_natives(&home)?
    };
    p("Starting luka", 0.95);
    let game_dir = install::game_dir(&home);
    let assets = root.join("assets");
    let renderer_dir = home.join("renderers").join(settings.renderer());
    if encrypted_jars(&game_dir.join("mods")) || encrypted_jars(&renderer_dir) {
        return Err("This luka download is from an older release. Press Play again in a few minutes, or use Repair.".into());
    }
    let ram = settings.ram_mb().max(1024);
    let mut c: Vec<String> = vec![java.display().to_string()];
    let mut env = vec![];
    // IPv4 sockets, so ping tunnels (ExitLag and the like) see the game's connections; the player's options come later and win
    c.push("-Djava.net.preferIPv4Stack=true".into());
    if v.modern {
        let vars: HashMap<&str, String> = HashMap::from([
            ("natives_directory", natives.display().to_string()),
            ("launcher_name", "luka".to_string()),
            ("launcher_version", env!("CARGO_PKG_VERSION").to_string()),
            ("library_directory", home.join("libs").display().to_string()),
            ("classpath_separator", util::path_sep().to_string()),
            ("version_name", "luka".to_string()),
        ]);
        let natives_str = natives.display().to_string();
        for arg in util::lines(&home.join("jvmargs.txt")) {
            if !cfg!(windows) && arg.contains("sun.awt.windows") {
                continue;
            }
            let filled = fill(&arg, &vars);
            if let (true, Some(eq)) = (filled.starts_with("-D"), filled.find('=')) {
                if filled[eq + 1..].starts_with(&natives_str) {
                    let _ = std::fs::create_dir_all(&filled[eq + 1..]);
                }
            }
            c.push(filled);
        }
        c.push(format!("-Xms{}m", crate::settings::start_heap_mb(ram)));
        c.push(format!("-Xmx{ram}m"));
        c.push("-XX:MetaspaceSize=256m".into());
        c.push("-XX:ReservedCodeCacheSize=512m".into());
        if !c.iter().any(|a| a.starts_with("-XX:StackShadowPages=")) {
            c.push("-XX:StackShadowPages=32".into());
        }
        // Generational ZGC instead of Java's default G1 (2026-12-03, rig travel test on 1.21.11: G1 paused 10-15 ms
        // every ~2 s while chunks loaded, ZGC never went over 10 ms at the same average FPS, also with 2 GB). A GC the
        // player picks in Settings replaces it (add_player_java_args), as in the Java launcher's GameRunner. Only with 8+
        // CPU threads: on 4 threads ZGC stuttered as much as G1 and was ~5 % slower.
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
        if threads >= 8 && !c.iter().any(|a| a.starts_with("-XX:+Use") && a.ends_with("GC")) {
            c.push("-XX:+UseZGC".into());
        }
        luka_properties(&mut c, root);
        if renderer_dir.is_dir() {
            c.push(format!("-Dfabric.addMods={}", renderer_dir.display()));
        }
        add_player_java_args(&mut c, settings, log);
        c.push("-cp".into());
        c.push(classpath(&home));
        c.push(launch.get_or("mainClass", MAIN_CLASS).to_string());
        for (k, val) in [
            ("--username", id.name.clone()),
            ("--version", "luka".into()),
            ("--gameDir", game_dir.display().to_string()),
            ("--assetsDir", assets.display().to_string()),
            ("--assetIndex", index_id.clone()),
            ("--uuid", id.uuid.clone()),
            ("--accessToken", id.access_token.clone()),
            ("--versionType", launch.get_or("versionType", "release").to_string()),
        ] {
            c.push(k.into());
            c.push(val);
        }
        for arg in util::lines(&home.join("gameargs.txt")) {
            c.push(fill(&arg, &vars));
        }
        c.extend(util::lines(&home.join(format!("gameargs-{}.txt", settings.renderer()))));
    } else {
        for arg in util::lines(&home.join("jvmargs.txt")) {
            if (!cfg!(windows) && arg.contains("sun.awt.windows")) || arg.starts_with("-Djava.net.preferIPv4Stack") {
                continue;
            }
            c.push(arg);
        }
        c.push(format!("-Xms{}m", crate::settings::start_heap_mb(ram)));
        c.push(format!("-Xmx{ram}m"));
        c.push(format!("-Djava.library.path={}", natives.display()));
        luka_properties(&mut c, root);
        let (property, variables) = decoupling(settings.frame_decoupling(), settings.renderer());
        c.extend(property.map(String::from)); // before the player's own Java arguments: theirs win
        env = variables;
        env.extend(old_overlays(settings.old_overlays(), settings.renderer(), v.id));
        if settings.no_hit_delay() {
            // Settings > No hit delay: the only place a player turns the 1.8.9 miss penalty off (Envoy's CombatState)
            c.push("-Dluka.noHitDelay=true".into());
        }
        if renderer_dir.is_dir() {
            c.push(format!("-Dfabric.addMods={}", renderer_dir.display()));
        }
        add_player_java_args(&mut c, settings, log);
        c.push("-cp".into());
        c.push(classpath(&home));
        c.push(MAIN_CLASS.into());
        for (k, val) in [
            ("--username", id.name.clone()),
            ("--version", "luka".into()),
            ("--gameDir", game_dir.display().to_string()),
            ("--assetsDir", assets.display().to_string()),
            ("--assetIndex", index_id.clone()),
            ("--uuid", id.uuid.clone()),
            ("--accessToken", id.access_token.clone()),
            ("--userProperties", "{}".into()),
            ("--userType", id.user_type.clone()),
        ] {
            c.push(k.into());
            c.push(val);
        }
    }
    Ok(Prepared { command: c, game_dir, env })
}

/// The game joins this server as soon as its title screen is up (luka's own `luka.join`; the modern game can do it
/// itself).
pub fn join(command: &mut Vec<String>, v: &GameVersion, address: &str) {
    if v.modern {
        command.extend(["--quickPlayMultiplayer".to_string(), address.to_string()]);
    } else if let Some(at) = command.iter().position(|a| a == "-cp") {
        command.insert(at, format!("-Dluka.join={address}"));
    }
}

/// The running game: its process, and the last `TAIL_LINES` lines of stdout and stderr together (Java's own start-up
/// errors and the renderer's lines land there).
pub struct Running {
    pub child: Child,
    pub tail: Arc<Mutex<VecDeque<String>>>,
    readers: Vec<std::thread::JoinHandle<()>>,
}

/// Starts the game in its folder; every output line (secrets taken out) goes to `on_line`. Without `read_output`
/// (the launcher closes right after the start) the game's output goes nowhere instead of into a pipe whose reader
/// is about to exit: a game writing to a pipe nobody reads gets "broken pipe" errors.
pub fn start(prepared: &Prepared, on_line: Arc<dyn Fn(String) + Send + Sync>, read_output: bool) -> Res<Running> {
    std::fs::create_dir_all(&prepared.game_dir).map_err(|e| e.to_string())?;
    let scrubbed = crate::scrub::scrub_game_folder(&prepared.game_dir);
    if scrubbed > 0 {
        on_line(format!("Removed sign-in secrets from {scrubbed} old log file(s)"));
    }
    let mut cmd = Command::new(&prepared.command[0]);
    cmd.args(&prepared.command[1..]).current_dir(&prepared.game_dir).stdin(Stdio::null());
    for (key, value) in &prepared.env {
        if std::env::var_os(key).is_none() {
            cmd.env(key, value); // one the player set on the PC wins
        }
    }
    if read_output {
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    } else {
        cmd.stdout(Stdio::null()).stderr(Stdio::null());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: javaw has none anyway; no console flashes for java
    }
    let mut child = cmd.spawn().map_err(|e| format!("Could not start Java: {e}"))?;
    let tail: Arc<Mutex<VecDeque<String>>> = Arc::new(Mutex::new(VecDeque::new()));
    let mut readers = vec![];
    fn pump<R: Read + Send + 'static>(r: R, tail: Arc<Mutex<VecDeque<String>>>, on_line: Arc<dyn Fn(String) + Send + Sync>) -> std::thread::JoinHandle<()> {
        std::thread::spawn(move || {
            let mut reader = BufReader::new(r);
            let mut buf = Vec::new();
            while reader.read_until(b'\n', &mut buf).map(|n| n > 0).unwrap_or(false) {
                let line = crate::scrub::clean(String::from_utf8_lossy(&buf).trim_end_matches(['\r', '\n']));
                buf.clear();
                {
                    let mut t = tail.lock().unwrap();
                    t.push_back(line.clone());
                    if t.len() > TAIL_LINES {
                        t.pop_front();
                    }
                }
                on_line(line);
            }
        })
    }
    if let Some(out) = child.stdout.take() {
        readers.push(pump(out, tail.clone(), on_line.clone()));
    }
    if let Some(err) = child.stderr.take() {
        readers.push(pump(err, tail.clone(), on_line));
    }
    Ok(Running { child, tail, readers })
}

impl Running {
    /// Waits for the game to close; returns its exit code and output tail.
    pub fn wait(mut self) -> (i32, String) {
        let code = self.child.wait().ok().and_then(|s| s.code()).unwrap_or(-1);
        for r in self.readers.drain(..) {
            let _ = r.join();
        }
        let tail = self.tail.lock().unwrap().iter().cloned().collect::<Vec<_>>().join("\n");
        (code, tail)
    }
}

/// The texture atlas line comes after the window exists: seeing it means the renderer got going.
pub fn game_got_going(game_dir: &Path) -> bool {
    match std::fs::read(game_dir.join("logs/latest.log")) {
        Ok(b) => String::from_utf8_lossy(&b).contains("Created: "),
        Err(_) => true,
    }
}

/// The command for the log, with the access token hidden.
pub fn printable(command: &[String], token: &str) -> String {
    let joined = command.join(" ");
    if token.len() > 1 { joined.replace(token, "***") } else { joined }
}

#[cfg(test)]
mod tests {
    #[test]
    fn old_overlay_support_is_for_vulkan_on_1_8_9_only() {
        assert_eq!(old_overlays(true, "vulkan", "1.8.9"), cfg!(windows).then_some(("ASTATINE_COMPAT", "1")));
        assert_eq!(old_overlays(false, "vulkan", "1.8.9"), None);
        assert_eq!(old_overlays(true, "normal", "1.8.9"), None);
        assert_eq!(old_overlays(true, "vulkan", "1.7.10"), None);
    }

    use super::*;

    #[test]
    fn damaged_natives_are_unpacked_again() {
        use std::io::Write;
        let home = std::env::temp_dir().join(format!("luka-natives-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join("natives")).unwrap();
        let library: Vec<u8> = (0..5000u32).map(|i| (i % 251) as u8).collect();
        let mut zip = zip::ZipWriter::new(std::fs::File::create(home.join("natives/lib.jar")).unwrap());
        for name in ["META-INF/MANIFEST.MF", "lwjgl.dll", "other.dll"] {
            zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(&library).unwrap();
        }
        zip.finish().unwrap();
        let dir = unpack_natives(&home).unwrap();
        let (a, b) = (dir.join("lwjgl.dll"), dir.join("other.dll"));
        assert!(std::fs::read(&a).unwrap() == library && !dir.join("META-INF").exists());
        std::fs::write(&a, &library[..1200]).unwrap(); // half-written
        let mut flipped = library.clone();
        flipped[4000] ^= 1; // the right size, one wrong bit
        std::fs::write(&b, &flipped).unwrap();
        unpack_natives(&home).unwrap();
        assert!(std::fs::read(&a).unwrap() == library && std::fs::read(&b).unwrap() == library);
        // a right copy is not written again
        let before = std::fs::metadata(&a).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));
        unpack_natives(&home).unwrap();
        assert_eq!(std::fs::metadata(&a).unwrap().modified().unwrap(), before);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn frame_decoupling_reaches_the_renderer_in_use() {
        assert_eq!(decoupling(true, "vulkan"), (None, vec![("ASTATINE_PRESENT_DEFER", "1")]));
        assert_eq!(decoupling(true, "normal"), (Some("-Dluka.swapGapUs=1000"), vec![]));
        assert_eq!(decoupling(false, "vulkan"), (None, vec![]));
        assert_eq!(decoupling(false, "normal"), (None, vec![]));
    }

    #[test]
    fn the_game_gets_its_variables() {
        let dir = std::env::temp_dir().join(format!("luka-env-{}", std::process::id()));
        let shell: &[&str] = if cfg!(windows) { &["cmd", "/c", "set LUKA_ENV_TEST"] } else { &["sh", "-c", "env | grep LUKA_ENV_TEST"] };
        let prepared = Prepared { command: shell.iter().map(|s| s.to_string()).collect(), game_dir: dir.clone(), env: vec![("LUKA_ENV_TEST", "1")] };
        let lines = Arc::new(Mutex::new(vec![]));
        let seen = lines.clone();
        let mut running = start(&prepared, Arc::new(move |l| seen.lock().unwrap().push(l)), true).unwrap();
        running.child.wait().unwrap();
        for reader in running.readers.drain(..) {
            reader.join().unwrap();
        }
        assert!(lines.lock().unwrap().iter().any(|l| l.trim() == "LUKA_ENV_TEST=1"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fills_placeholders() {
        let vars = HashMap::from([("natives_directory", "N".to_string())]);
        assert_eq!(fill("-Djava.library.path=${natives_directory}/x ${unknown}", &vars), "-Djava.library.path=N/x ${unknown}");
    }
}
