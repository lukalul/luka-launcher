//! Plain-words reasons for the problems players hit most (ported from Diagnosis.java, same texts and matches). Reads
//! what the game left behind (its output, latest.log, crash reports, Java crash files and the Vulkan renderer's crash file written since the start) and
//! returns None when nothing known matched, so the caller keeps its general text.

use serde::Serialize;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::OnceLock;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    pub title: String,
    pub help: String,
    /// True when the problem is Vulkan itself, so the Normal renderer is the way out.
    pub vulkan: bool,
}

fn problem(title: &str, help: &str, vulkan: bool) -> Option<Problem> {
    Some(Problem { title: title.into(), help: help.into(), vulkan })
}

pub fn vulkan_unsupported() -> Problem {
    let gpu = gpu_name();
    let who = if gpu.is_empty() { "Your graphics card".to_string() } else { gpu.clone() };
    let card = if gpu.is_empty() { "Your graphics card".to_string() } else { format!("Your graphics card ({gpu})") };
    Problem {
        title: format!("{who} does not support Vulkan"),
        help: format!(
            "{card} or its driver does not support Vulkan, so luka uses the Normal renderer. Normal works on every PC and \
             plays the same. If your card is from 2016 or newer, updating its driver from NVIDIA, AMD or Intel may add \
             Vulkan; then pick Vulkan again."
        ),
        vulkan: true,
    }
}

pub fn vulkan_start_failed() -> Problem {
    Problem {
        title: "Vulkan could not start on this PC".into(),
        help: "The Vulkan renderer stopped before the game window opened. Updating your graphics driver (NVIDIA, AMD or \
               Intel) often fixes it; the Normal renderer works on every PC."
            .into(),
        vulkan: true,
    }
}

pub fn windows_blocked() -> Problem {
    Problem {
        title: "Windows blocked luka's Vulkan renderer".into(),
        help: "Smart App Control (or a policy set by your school or work) only lets signed files run, and the Vulkan \
               renderer's file is not signed yet. The Normal renderer plays the same and is not blocked. \
               To use Vulkan anyway, open Windows Security > App & browser control > Smart App Control settings \
               and turn it off, then pick Vulkan again. On many Windows 11 PCs Smart App Control cannot be turned back on \
               without resetting Windows. On a school or work PC only its admin can change this."
            .into(),
        vulkan: true,
    }
}

fn renderer_stopped() -> Problem {
    Problem {
        title: "luka's Vulkan renderer stopped".into(),
        help: "luka's Vulkan renderer stopped with an error on your graphics card. Pick Normal under Renderer to keep \
               playing, update your graphics driver (NVIDIA, AMD or Intel), and use Send logs so luka's team can fix it."
            .into(),
        vulkan: true,
    }
}

fn any(t: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| t.contains(n))
}

/// Whether the text holds "vkresult <code>" with exactly that number (so -1 does not match -11).
fn result_code(t: &str, code: i32) -> bool {
    let needle = format!("vkresult {code}");
    t.match_indices(&needle).any(|(i, _)| !t[i + needle.len()..].starts_with(|c: char| c.is_ascii_digit()))
}

/// The matching itself, kept apart so it can be checked without a game.
pub fn matches(text: &str) -> Option<Problem> {
    let t = text.to_lowercase();
    if any(&t, &[
        "no vulkan device can present",
        "vkcreateinstance failed",
        "vkenumeratephysicaldevices failed",
        "vk_error_incompatible_driver",
        "vkresult -9",
        "vkcreatedevice failed with vkresult -7",
        "vkcreatedevice failed with vkresult -8",
        "could not load vulkan",
    ]) || (t.contains("unsatisfiedlinkerror") && any(&t, &["vulkan-1", "libvulkan"]))
    {
        return Some(vulkan_unsupported());
    }
    if any(&t, &["vkresult -4", "vk_error_device_lost", "dxgi_error_device_removed", "dxgi_error_device_hung"]) {
        return problem(
            "The graphics driver stopped responding",
            "The graphics driver stopped responding (the screen may have flickered black). Update your graphics driver \
             from NVIDIA, AMD or Intel. If it keeps happening on Vulkan, pick Normal under Renderer.",
            false,
        );
    }
    if any(&t, &["vkresult -2", "vk_error_out_of_device_memory"]) {
        return problem(
            "Your graphics card ran out of memory",
            "Your graphics card ran out of its own memory. Lower the render distance or use a smaller resource pack, \
             and close other games or video apps.",
            false,
        );
    }
    // the driver could not finish the list of drawing commands it was given: that is its own limit, not the PC's memory
    if t.contains("vkendcommandbuffer failed") {
        return Some(renderer_stopped());
    }
    // "vkCreateImage failed with VkResult -1" on an 8 GB laptop with Intel UHD graphics,
    // whose driver takes its memory from the PC's own memory
    if result_code(&t, -1) || t.contains("vk_error_out_of_host_memory") {
        return problem(
            "This PC ran out of memory",
            "The graphics driver could not get memory from this PC. Lower RAM in Settings to 2 GB (that is plenty for \
             1.8.9), close programs you do not need such as browsers, then press Play.",
            false,
        );
    }
    if any(&t, &[
        "pixel format not accelerated",
        "does not appear to support opengl",
        "glfw error 65542",
        "glfw error 65543",
        "wgl: the driver",
        "opengl 2.1 is not supported",
        "no opengl context",
    ]) {
        return problem(
            "Your graphics driver is missing or too old",
            "Minecraft could not use your graphics card: its driver is missing or too old. Install the newest driver \
             from your graphics card's maker (NVIDIA, AMD or Intel; on a laptop, the laptop maker's site), then press Play.",
            false,
        );
    }
    if any(&t, &[
        "could not reserve enough space for",
        "insufficient memory for the java runtime",
        "native memory allocation (malloc) failed",
        "native memory allocation (mmap) failed",
    ]) {
        return problem(
            "This PC ran out of free memory",
            "This PC had no free memory left for the game. Close programs you do not need, such as browsers, then press \
             Play. If RAM in Settings is above 2 GB, lower it: 2 GB is plenty for most players.",
            false,
        );
    }
    if t.contains("java.lang.outofmemoryerror") {
        return problem(
            "The game ran out of memory",
            "The game ran out of memory. Raise RAM in Settings a little (3-4 GB is enough even with big resource packs), \
             or use a smaller resource pack.",
            false,
        );
    }
    if any(&t, &["there is not enough space on the disk", "no space left on device"]) {
        return problem(
            "Your disk is full",
            "Your disk is full. Free up some space (empty the Recycle Bin, delete old downloads), then press Play.",
            false,
        );
    }
    if any(&t, &[
        "unrecognized vm option",
        "invalid maximum heap size",
        "invalid initial heap size",
        "could not create the java virtual machine",
        "unrecognized option:",
    ]) {
        return problem(
            "Java refused one of your Java arguments",
            "Java refused one of the Java arguments typed under Settings. Clear Settings > Java arguments and press Play.",
            false,
        );
    }
    if t.contains("render thread failed") {
        return Some(renderer_stopped());
    }
    if t.contains("exception_access_violation") && any(&t, &["atio6axx", "nvoglv", "ig9icd", "ig7icd", "ig75icd", "ig8icd", "amdxc"]) {
        return problem(
            "The graphics driver crashed",
            "The game crashed inside your graphics driver. Update the driver from NVIDIA, AMD or Intel; if it keeps \
             happening, try the other renderer.",
            false,
        );
    }
    None
}

fn files_in(dir: &Path, keep: impl Fn(&str) -> bool) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(dir)
        .map(|rd| rd.flatten().filter(|e| keep(&e.file_name().to_string_lossy())).map(|e| e.path()).collect())
        .unwrap_or_default()
}

fn written_since(f: &Path, started: u128) -> bool {
    f.is_file() && crate::util::modified_ms(f) + 2000 >= started
}

fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|b| *b as char).collect()
}

/// The last 256 KB of a file changed since the start.
fn tail(f: &Path, started: u128) -> String {
    if !written_since(f, started) {
        return String::new();
    }
    let Ok(mut file) = std::fs::File::open(f) else { return String::new() };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let size = len.min(256 * 1024);
    let _ = file.seek(SeekFrom::Start(len - size));
    let mut buf = Vec::with_capacity(size as usize);
    let _ = file.take(size).read_to_end(&mut buf);
    latin1(&buf)
}

/// The first 16 KB of a Java crash file written since the start.
fn head(f: &Path, started: u128) -> String {
    if !written_since(f, started) {
        return String::new();
    }
    let Ok(file) = std::fs::File::open(f) else { return String::new() };
    let mut buf = Vec::new();
    let _ = file.take(16 * 1024).read_to_end(&mut buf);
    latin1(&buf)
}

/// What went wrong in the game that just closed, or None. `started`: when Play started the game (ms).
pub fn explain(game_dir: &Path, started: u128, output: &str) -> Option<Problem> {
    let mut text = String::from(output);
    text.push('\n');
    text.push_str(&tail(&game_dir.join("logs/latest.log"), started));
    for f in files_in(&game_dir.join("crash-reports"), |n| n.ends_with(".txt")) {
        text.push('\n');
        text.push_str(&tail(&f, started));
    }
    for f in files_in(game_dir, |n| n.starts_with("hs_err_pid") && n.ends_with(".log")) {
        text.push('\n');
        text.push_str(&head(&f, started));
    }
    let crash_file = game_dir.join(crate::report::VULKAN_CRASH_FILE);
    text.push('\n');
    text.push_str(&head(&crash_file, started));
    let found = matches(&text);
    let Some(line) = vulkan_crash_line(&crash_file, started) else { return found };
    let mut why = found.unwrap_or_else(renderer_stopped);
    why.help = format!("{} Renderer error: {line}", why.help);
    Some(why)
}

/// The first line of the Vulkan renderer's crash file (at most 200 characters), when it was written since the start.
fn vulkan_crash_line(f: &Path, started: u128) -> Option<String> {
    if !written_since(f, started) {
        return None;
    }
    let mut buf = Vec::new();
    std::fs::File::open(f).ok()?.take(4096).read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf);
    let line = text.trim_start_matches('\u{feff}').lines().map(str::trim).find(|l| !l.is_empty())?;
    Some(line.chars().take(200).collect())
}

/// Why the game that just closed counts as crashed, or None for a normal close.
pub fn crash_of(game_dir: &Path, code: i32, started: u128) -> Option<String> {
    for f in files_in(&game_dir.join("crash-reports"), |n| n.ends_with(".txt")) {
        if written_since(&f, started) {
            return Some(format!("crash report {}", crate::util::file_name(&f)));
        }
    }
    for f in files_in(game_dir, |n| n.starts_with("hs_err_pid") && n.ends_with(".log")) {
        if written_since(&f, started) {
            return Some(format!("Java crashed, exit code {code}"));
        }
    }
    if code != 0 { Some(format!("exit code {code}")) } else { None }
}

/// True when a crash report written since the start blames something other than the renderer, so switching to Normal
/// would not help: neither its error nor its stack names the renderer, a graphics library or a mod that failed to load.
pub fn crashed_elsewhere(game_dir: &Path, started: u128) -> bool {
    files_in(&game_dir.join("crash-reports"), |n| n.ends_with(".txt"))
        .iter()
        .any(|f| written_since(f, started) && not_the_renderer(&head(f, started)))
}

fn not_the_renderer(report: &str) -> bool {
    let t = report.to_lowercase();
    let Some(from) = t.find("description:") else { return false };
    let Some(len) = t[from..].find("a detailed walkthrough") else { return false };
    let error = &t[from..from + len];
    error.contains("\tat ") && !any(error, &["vulkan", "astatine", "lwjgl", "glfw", "opengl", "mixin.transformer", "mixin apply", "unsatisfiedlink"])
}

/// True when a crash report written since the start says Windows refused one of the game's DLLs.
pub fn is_windows_blocked(game_dir: &Path, started: u128) -> bool {
    files_in(&game_dir.join("crash-reports"), |n| n.ends_with(".txt")).iter().any(|f| {
        written_since(f, started)
            && std::fs::metadata(f).map(|m| m.len() <= 4_000_000).unwrap_or(false)
            && std::fs::read(f).map(|b| String::from_utf8_lossy(&b).contains("Application Control policy has blocked")).unwrap_or(false)
    })
}

/// The graphics card's name as the system lists it ("" when unknown); several cards are joined with " / ".
pub fn gpu_name() -> String {
    static GPU: OnceLock<String> = OnceLock::new();
    GPU.get_or_init(|| {
        if !cfg!(windows) {
            return crate::linux::gpu_name();
        }
        let out = crate::util::quiet_command("reg")
            .args([
                "query",
                r"HKLM\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}",
                "/s",
                "/v",
                "DriverDesc",
            ])
            .output();
        let Ok(out) = out else { return String::new() };
        let mut names: Vec<String> = vec![];
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            let line = line.trim();
            if !line.starts_with("DriverDesc") {
                continue;
            }
            let Some(at) = line.find("REG_SZ") else { continue };
            let name = line[at + 6..].trim().to_string();
            if name.is_empty() || name.contains("Basic Display") || name.contains("Basic Render") || name.contains("Remote") || names.contains(&name) {
                continue;
            }
            names.push(name);
        }
        names.join(" / ")
    })
    .clone()
}

/// The processor's name ("" when unknown).
pub fn cpu_name() -> String {
    if !cfg!(windows) {
        return std::fs::read_to_string("/proc/cpuinfo")
            .ok()
            .and_then(|t| t.lines().find(|l| l.starts_with("model name")).and_then(|l| l.split(':').nth(1)).map(|s| s.trim().to_string()))
            .unwrap_or_default();
    }
    crate::util::quiet_command("reg")
        .args(["query", r"HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0", "/v", "ProcessorNameString"])
        .output()
        .ok()
        .and_then(|o| {
            let t = String::from_utf8_lossy(&o.stdout).into_owned();
            t.find("REG_SZ").map(|at| t[at + 6..].split_whitespace().collect::<Vec<_>>().join(" "))
        })
        .unwrap_or_default()
}

/// The Vulkan loader is installed (Windows: System32\vulkan-1.dll).
pub fn vulkan_driver_present() -> bool {
    if crate::dev::simulate("novulkan") {
        return false;
    }
    if cfg!(windows) {
        return match std::env::var("SystemRoot") {
            Ok(w) => Path::new(&w).join("System32/vulkan-1.dll").is_file(),
            Err(_) => true,
        };
    }
    let folders = ["/usr/lib/x86_64-linux-gnu", "/usr/lib64", "/usr/lib", "/lib/x86_64-linux-gnu", "/lib64", "/run/opengl-driver/lib"];
    let mut any_folder = false;
    for f in folders {
        let d = Path::new(f);
        if d.is_dir() {
            any_folder = true;
            if d.join("libvulkan.so.1").exists() {
                return true;
            }
        }
    }
    !any_folder
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chip_without_a_complete_driver_is_sent_to_normal() {
        let p = matches(
            "java.lang.RuntimeException: No Vulkan device can present to the window (Intel(R) HD Graphics 4400 (HSW GT2) \
             has no complete Vulkan driver)",
        )
        .expect("known");
        assert!(p.vulkan && p.title.contains("does not support Vulkan"));
    }

    #[test]
    fn only_the_renderers_own_crash_switches_to_normal() {
        let report = |error: &str, at: &str| {
            format!("---- Minecraft Crash Report ----\nDescription: Initializing game\n\n{error}\n\tat {at}\n\nA detailed walkthrough of the error\n\tLWJGL: 3.4.1\n")
        };
        assert!(not_the_renderer(&report("org.quiltmc.parsers.json.MalformedSyntaxException: $", "knot//net.ornithemc.osl.core.api.json.JsonFile.close(JsonFile.java:72)")));
        assert!(!not_the_renderer(&report("java.lang.IllegalStateException: no surface", "knot//net.vulkanmod.vulkan.Vulkan.init(Vulkan.java:1)")));
        assert!(!not_the_renderer(&report("java.lang.RuntimeException: Mixin transformation failed", "org.spongepowered.asm.mixin.transformer.MixinProcessor.x(X.java:1)")));
        assert!(!not_the_renderer(&report("java.lang.IllegalStateException", "org.lwjgl.system.Checks.check(Checks.java:1)")));
        assert!(!not_the_renderer("Description: cut off"));
    }

    #[test]
    fn known_texts() {
        assert!(matches("Error: Could not reserve enough space for 4194304KB object heap").is_some());
        assert!(matches("vkCreateDevice failed with VkResult -7").unwrap().vulkan);
        assert!(matches("Exception in thread main java.lang.OutOfMemoryError: Java heap space").is_some());
        let host = matches("Render thread failed: vkCreateImage failed with VkResult -1").unwrap();
        assert_eq!(host.title, "This PC ran out of memory");
        let commands = matches("Render thread failed: vkEndCommandBuffer failed with VkResult -1").unwrap();
        assert!(commands.vulkan && commands.title != host.title);
        assert!(matches("vkCreateImage failed with VkResult -11").map_or(true, |p| p.title != host.title));
        assert!(matches("all fine").is_none());
        assert!(matches("java.util.zip.ZipException in FastPacks").is_none());
    }
}
