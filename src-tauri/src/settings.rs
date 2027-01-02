//! The launcher's own settings: `launcher.properties` in the luka folder, the same file and keys as the Java launcher
//! (`Settings.java`), so a player keeps RAM, renderer, version and Java options when switching launchers.

use crate::props::Props;
use crate::util::{self, Res};
use serde::Serialize;
use std::path::{Path, PathBuf};

pub const DEFAULT_MS_CLIENT_ID: &str = "00000000402b5328";
pub const DEFAULT_UPDATE_URL: &str = "https://client.luka.wtf/update.json";

pub struct Settings {
    values: Props,
}

/// The luka mods a player can do without: setting, and how the jar is named.
pub const OPTIONAL_MODS: [(&str, &str); 3] = [("replays", "subframe-"), ("nowPlaying", "nowplaying-"), ("schematics", "schematics-")];

fn file() -> PathBuf {
    util::root().join("launcher.properties")
}

impl Settings {
    /// Read fresh every time: the Java launcher (or a second window) may have changed the file.
    pub fn load() -> Settings {
        Settings { values: Props::load(&file()) }
    }

    pub fn get(&self, key: &str, fallback: &str) -> String {
        self.values.get_or(key, fallback).to_string()
    }

    pub fn ram_mb(&self) -> u32 {
        self.values.get("ramMb").and_then(|v| v.trim().parse::<u32>().ok()).unwrap_or_else(default_ram_mb)
    }

    /// The saved choice; without one Vulkan, or Normal on a PC that has no Vulkan driver.
    pub fn renderer(&self) -> &'static str {
        renderer_for(self.values.get("renderer"), crate::diagnosis::vulkan_driver_present)
    }

    /// Whether a renderer was ever saved: by the player, by a first Play, or by the switch back to Normal.
    pub fn renderer_saved(&self) -> bool {
        self.values.get("renderer").is_some_and(|v| !v.trim().is_empty())
    }

    /// The saved version id; `GameVersion::of` maps anything unknown to 1.8.9 as the Java launcher does.
    pub fn version_id(&self) -> String {
        self.values.get_or("mcVersion", "1.8.9").trim().to_string()
    }

    pub fn update_url(&self) -> String {
        if let Ok(v) = std::env::var("LUKA_MANIFEST") {
            if !v.trim().is_empty() {
                return v.trim().to_string();
            }
        }
        self.values.get_or("updateUrl", DEFAULT_UPDATE_URL).trim().to_string()
    }

    pub fn seen_changelog(&self) -> String {
        self.values.get_or("seenChangelog", "").trim().to_string()
    }

    pub fn ms_client_id(&self) -> String {
        self.values.get_or("msClientId", DEFAULT_MS_CLIENT_ID).to_string()
    }

    /// True when the sign-in app only works through login.live.com (the default client ID does).
    pub fn ms_live_flow(&self) -> bool {
        match self.values.get("msLiveFlow") {
            Some(v) => v.trim().eq_ignore_ascii_case("true"),
            None => self.ms_client_id() == DEFAULT_MS_CLIENT_ID,
        }
    }

    /// "keep", "hide" or "close": what the launcher does once the game runs.
    pub fn on_launch(&self) -> String {
        let v = self.values.get_or("onLaunch", "keep");
        if v == "hide" || v == "close" { v.to_string() } else { "keep".into() }
    }

    /// "No hit delay": removing the 1.8.9 miss penalty is chosen only here (or by a server's Apollo
    /// settings), not in the game; passed to the game as -Dluka.noHitDelay. Off unless set.
    pub fn no_hit_delay(&self) -> bool {
        self.values.get_or("noHitDelay", "false").trim() == "true"
    }

    /// "Frame decoupling": the game draws frames without waiting for the screen, and a fast frame the window has no
    /// room for yet is drawn but not shown. On unless switched off; off shows every frame that is drawn.
    pub fn frame_decoupling(&self) -> bool {
        self.values.get_or("frameDecoupling", "true").trim() != "false"
    }

    /// "Old overlay support": luka Vulkan answers overlays made for the original 1.8.9 (names, OpenGL functions). Off
    /// unless switched on.
    pub fn old_overlays(&self) -> bool {
        self.values.get_or("oldOverlays", "false").trim() == "true"
    }

    /// luka mods the player switched off (`replays=false`, `nowPlaying=false`, `schematics=false`), as their jars' names begin. They are kept
    /// in this file, not in the mods folder, so an update that brings a new jar does not bring them back.
    pub fn mods_off(&self) -> Vec<&'static str> {
        OPTIONAL_MODS.iter().filter(|(key, _)| self.values.get_or(key, "true").trim() == "false").map(|(_, jar)| *jar).collect()
    }

    pub fn java_args_text(&self) -> String {
        self.values.get_or("javaArgs", "").trim().to_string()
    }

    pub fn java_args(&self) -> Vec<String> {
        joined(&self.java_args_text()).into_iter().filter(|a| !ignored_arg(a)).collect()
    }

    pub fn username(&self) -> String {
        let fallback: String = std::env::var("USERNAME")
            .or_else(|_| std::env::var("USER"))
            .unwrap_or_else(|_| "Player".into())
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        self.values.get("username").map(|s| s.to_string()).unwrap_or(fallback)
    }

    /// Changes one key and saves at once (read again first, so nothing another program wrote meanwhile is lost).
    pub fn set(key: &str, value: &str) -> Res<()> {
        set_in(&file(), key, value)
    }
}

/// Nothing is written when the file is there but cannot be read: saving then would drop every other setting.
fn set_in(file: &Path, key: &str, value: &str) -> Res<()> {
    let mut read = Props::load_strict(file);
    for _ in 0..5 {
        if read.is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100)); // a virus scanner may hold it for a moment
        read = Props::load_strict(file);
    }
    let mut fresh = read.map_err(|e| format!("Could not read the settings, so nothing was changed: {e}"))?;
    fresh.set(key, value);
    fresh.save(file, "luka launcher").map_err(|e| format!("Could not save the settings: {e}"))
}

/// Below this much memory a PC counts as small: 8 GB laptops, whose built-in graphics also take their memory from it.
const SMALL_PC_MB: u64 = 12 * 1024;

/// RAM for a player who never moved the slider: 3 GB, but at most half of this PC's memory in 512 MB steps, at least 1 GB.
/// A small PC gets 2 GB (a Pentium N6000 with Intel UHD graphics and 8 GB of RAM, given 3 GB, had its graphics driver run
/// out of memory while the game was running).
pub fn default_ram_mb() -> u32 {
    let total = util::total_memory_mb();
    if total == 0 {
        return 3072;
    }
    let half = total / 2 / 512 * 512;
    let cap = if total < SMALL_PC_MB { 2048 } else { 3072 };
    half.clamp(1024, cap) as u32
}

/// The heap the game takes at start (-Xms). The whole RAM setting on most PCs (no pauses while the heap grows), but on a
/// small PC at most 1 GB, so the rest stays free for Windows and the graphics driver until the game needs it.
pub fn start_heap_mb(ram: u32) -> u32 {
    start_heap_for(ram, util::total_memory_mb())
}

fn start_heap_for(ram: u32, total_mb: u64) -> u32 {
    if total_mb > 0 && total_mb < SMALL_PC_MB { ram.min(1024) } else { ram }
}

// ---- typed Java options (ported from Settings.java, same rules) ----

const TWO_WORD: &[&str] = &[
    "--add-opens",
    "--add-exports",
    "--add-reads",
    "--add-modules",
    "--enable-native-access",
    "--limit-modules",
    "--patch-module",
    "--upgrade-module-path",
    "--module-path",
    "-p",
];
const QUITS: &[&str] = &[
    "-version",
    "--version",
    "-help",
    "--help",
    "-h",
    "-?",
    "-X",
    "--help-extra",
    "--dry-run",
    "--list-modules",
    "--describe-module",
    "-d",
    "--validate-modules",
];

/// Splits typed Java options at spaces; "double quotes" keep spaces inside one option (the quotes are dropped).
pub fn split_args(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut arg = String::new();
    let (mut quoted, mut any) = (false, false);
    for c in text.chars() {
        if c == '"' {
            quoted = !quoted;
            any = true;
        } else if c.is_whitespace() && !quoted {
            if any {
                out.push(std::mem::take(&mut arg));
            }
            arg.clear();
            any = false;
        } else {
            arg.push(c);
            any = true;
        }
    }
    if any {
        out.push(arg);
    }
    out
}

fn is_class_path_opt(a: &str) -> bool {
    a == "-cp" || a == "-classpath" || a == "--class-path" || a == "-jar"
}

pub fn ignored_arg(a: &str) -> bool {
    a.starts_with("-Xmx")
        || a.starts_with("-Xms")
        || a == "-cp"
        || a == "-classpath"
        || a == "--class-path"
        || a.starts_with("--class-path=")
        || a == "-jar"
        || !a.starts_with('-')
        || QUITS.contains(&a)
}

fn joined(text: &str) -> Vec<String> {
    let all = split_args(text);
    let mut out = Vec::new();
    let mut i = 0;
    while i < all.len() {
        let a = &all[i];
        if TWO_WORD.contains(&a.as_str()) && i + 1 < all.len() && !all[i + 1].starts_with('-') {
            let name = if a == "-p" { "--module-path" } else { a.as_str() };
            out.push(format!("{name}={}", all[i + 1]));
            i += 2;
            continue;
        }
        if is_class_path_opt(a) && i + 1 < all.len() {
            out.push(a.clone());
            i += 2; // its value goes too (both left out)
            continue;
        }
        out.push(a.clone());
        i += 1;
    }
    out
}

/// A short warning naming every typed option Play leaves out, or "" when all are used.
pub fn java_args_warning(text: &str) -> String {
    let (mut memory, mut quits, mut class_path, mut other) = (vec![], vec![], vec![], vec![]);
    for a in joined(text) {
        if !ignored_arg(&a) {
            continue;
        }
        if a.starts_with("-Xmx") || a.starts_with("-Xms") {
            memory.push(a);
        } else if QUITS.contains(&a.as_str()) {
            quits.push(a);
        } else if a.starts_with('-') {
            class_path.push(a);
        } else {
            other.push(a);
        }
    }
    let mut parts = vec![];
    if !memory.is_empty() {
        parts.push(format!("{}: memory is set with the RAM slider", memory.join(" ")));
    }
    if !quits.is_empty() {
        parts.push(format!("{}: would stop the game from starting", quits.join(" ")));
    }
    if !class_path.is_empty() {
        parts.push(format!("{}: the launcher sets the class path and main class", class_path.join(" ")));
    }
    if !other.is_empty() {
        parts.push(format!("{}: Java options start with -", other.join(" ")));
    }
    if parts.is_empty() { String::new() } else { format!("Ignored: {}.", parts.join("; ")) }
}

fn renderer_for(saved: Option<&str>, driver: impl Fn() -> bool) -> &'static str {
    match saved.map(str::trim).filter(|v| !v.is_empty()) {
        Some("vulkan") => "vulkan",
        Some(_) => "normal",
        None if driver() => "vulkan",
        None => "normal",
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    pub ram_mb: u32,
    pub ram_default_mb: u32,
    pub total_memory_mb: u64,
    pub renderer: String,
    pub version: String,
    pub java_args: String,
    pub java_args_warning: String,
    pub on_launch: String,
    pub discord_status: bool,
    pub nv_optimize: bool,
    pub no_hit_delay: bool,
    pub frame_decoupling: bool,
    pub old_overlays: bool,
    pub replays: bool,
    pub now_playing: bool,
    pub schematics: bool,
    pub custom_ms_app: bool,
    /// The branch the next Play uses ("" = the normal version) and the ones this account has (branches.rs).
    pub branch: String,
    pub branches: Vec<crate::branches::Branch>,
    pub launcher_dir: String,
    pub game_dir: String,
}

pub fn view() -> SettingsView {
    let s = Settings::load();
    let version = crate::versions::GameVersion::of(&s.version_id());
    let idek = s.version_id() == crate::idek::ID;
    SettingsView {
        ram_mb: s.ram_mb(),
        ram_default_mb: default_ram_mb(),
        total_memory_mb: util::total_memory_mb(),
        renderer: s.renderer().into(),
        version: if idek { crate::idek::ID.into() } else { version.id.into() },
        java_args: s.java_args_text(),
        java_args_warning: java_args_warning(&s.java_args_text()),
        on_launch: s.on_launch(),
        discord_status: s.get("discordStatus", "true").trim() == "true",
        nv_optimize: s.get("nvOptimize", "true").trim() == "true",
        no_hit_delay: s.no_hit_delay(),
        frame_decoupling: s.frame_decoupling(),
        old_overlays: s.old_overlays(),
        replays: !s.mods_off().contains(&"subframe-"),
        now_playing: !s.mods_off().contains(&"nowplaying-"),
        schematics: !s.mods_off().contains(&"schematics-"),
        custom_ms_app: s.ms_client_id() != DEFAULT_MS_CLIENT_ID,
        branch: crate::branches::chosen().map(|b| b.id).unwrap_or_default(),
        branches: crate::branches::offered(),
        launcher_dir: util::root().display().to_string(),
        // idek keeps its options, packs and screenshots in its own folder
        game_dir: if idek { crate::idek::data_dir().display().to_string() } else { version.home(util::root()).join("game").display().to_string() },
    }
}

/// The settings the window may change, each checked before it is written.
pub fn set_from_ui(key: &str, value: &str) -> Res<()> {
    match key {
        "ramMb" => {
            let mb: u32 = value.parse().map_err(|_| "RAM must be a number of MB".to_string())?;
            if !(1024..=16384).contains(&mb) || !mb.is_multiple_of(512) {
                return Err("RAM must be 1 to 16 GB in 512 MB steps".into());
            }
            Settings::set("ramMb", &mb.to_string())
        }
        "renderer" => {
            if value != "normal" && value != "vulkan" {
                return Err("Unknown renderer".into());
            }
            Settings::set("renderer", value)
        }
        "mcVersion" => {
            if value != crate::idek::ID && crate::versions::GameVersion::known(value).is_none() {
                return Err("Unknown Minecraft version".into());
            }
            Settings::set("mcVersion", value)
        }
        "branch" => crate::branches::choose(value),
        "javaArgs" => Settings::set("javaArgs", value.trim()),
        "onLaunch" => {
            if !["keep", "hide", "close"].contains(&value) {
                return Err("Unknown choice".into());
            }
            Settings::set("onLaunch", value)
        }
        "discordStatus" | "nvOptimize" | "noHitDelay" | "frameDecoupling" | "oldOverlays" | "replays" | "nowPlaying" | "schematics" => {
            if value != "true" && value != "false" {
                return Err("Expected true or false".into());
            }
            Settings::set(key, value)
        }
        "seenChangelog" => Settings::set("seenChangelog", value),
        _ => Err(format!("{key} cannot be changed here")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vulkan_is_the_default_and_a_saved_choice_stays() {
        assert_eq!(renderer_for(None, || true), "vulkan");
        assert_eq!(renderer_for(Some(" "), || true), "vulkan");
        assert_eq!(renderer_for(None, || false), "normal");
        assert_eq!(renderer_for(Some("normal"), || true), "normal");
        assert_eq!(renderer_for(Some("something"), || true), "normal");
        // a saved Vulkan without a driver is told apart at Play, with the reason
        assert_eq!(renderer_for(Some("vulkan"), || false), "vulkan");
    }

    #[test]
    fn an_unreadable_file_is_not_overwritten() {
        let dir = std::env::temp_dir().join(format!("luka-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("launcher.properties");
        set_in(&file, "ramMb", "4096").unwrap(); // not there yet: made
        set_in(&file, "renderer", "vulkan").unwrap();
        let p = Props::load(&file);
        assert_eq!((p.get("ramMb"), p.get("renderer")), (Some("4096"), Some("vulkan")));
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let before = std::fs::read(&file).unwrap();
            // opened by another program that shares nothing
            let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&file).unwrap();
            assert!(set_in(&file, "onLaunch", "hide").is_err());
            drop(held);
            assert_eq!(std::fs::read(&file).unwrap(), before);
        }
        // a folder in its place cannot be read on any system
        let odd = dir.join("odd.properties");
        std::fs::create_dir_all(&odd).unwrap();
        assert!(set_in(&odd, "ramMb", "2048").is_err());
        assert!(odd.is_dir());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn java_args_rules() {
        assert_eq!(split_args("-Da=\"x y\"  -Xmx2G"), vec!["-Da=x y", "-Xmx2G"]);
        assert_eq!(joined("--add-opens java.base/java.lang=ALL-UNNAMED -cp foo -XX:+UseZGC"), vec![
            "--add-opens=java.base/java.lang=ALL-UNNAMED",
            "-cp",
            "-XX:+UseZGC"
        ]);
        let w = java_args_warning("-Xmx4G -version foo");
        assert!(w.contains("-Xmx4G: memory") && w.contains("-version: would stop") && w.contains("foo: Java options"));
        assert_eq!(java_args_warning("-XX:+UseZGC"), "");
    }

    #[test]
    fn start_heap_on_small_pcs() {
        assert_eq!(start_heap_for(3072, 7939), 1024);
        assert_eq!(start_heap_for(768, 7939), 768);
        assert_eq!(start_heap_for(3072, 16_000), 3072);
        assert_eq!(start_heap_for(3072, 0), 3072);
    }
}
