//! ffmpeg for the editor: finding (or downloading) it, looking into files, picture strips, sound curves, and which
//! encoder this PC has.

use crate::util::{self, Res};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

struct Package {
    url: &'static str,
    sha256: &'static str,
    bytes: u64,
}

const PACKAGE: Package = if cfg!(windows) {
    // The same build and checksum SubFrame downloads (FfmpegInstaller.java).
    Package {
        url: "https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.zip",
        sha256: "b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd",
        bytes: 119_467_219,
    }
} else {
    // Jellyfin's build for any x86-64 Linux with glibc 2.28 or newer (`ffmpeg` and `ffprobe`, no folder), with x264,
    // x265, SVT-AV1, Opus, NVENC and VAAPI. Its releases stay; the checksum is the one GitHub publishes for the file.
    Package {
        url: "https://github.com/jellyfin/jellyfin-ffmpeg/releases/download/v8.1.3-2/jellyfin-ffmpeg_8.1.3-2_portable_linux64-gpl.tar.xz",
        sha256: "1df84d04c4322902dba81c290508cdf3d89524d210b9fe03154bea6c4e3bfbb6",
        bytes: 60_657_368,
    }
};

static FFMPEG: Mutex<Option<PathBuf>> = Mutex::new(None);
/// The last search only found an ffmpeg without x264.
static WITHOUT_H264: AtomicBool = AtomicBool::new(false);

/// What was found out about an ffmpeg, kept in `encoders.json`: every question is a program start, which can take a
/// second, and the answers only change with the file or the graphics card (`recheck`).
#[derive(Serialize, Deserialize, Clone, PartialEq, Default, Debug)]
#[serde(default)]
struct Known {
    exe: PathBuf,
    bytes: u64,
    modified: u64,
    gpu: Option<String>,
    codecs: BTreeMap<String, bool>,
    /// it can write a film that plays while it is written
    pieces: Option<bool>,
}

impl Known {
    fn of(exe: &Path) -> Known {
        let bytes = std::fs::metadata(exe).map(|m| m.len()).unwrap_or(0);
        Known { exe: exe.into(), bytes, modified: util::modified_ms(exe) as u64, ..Default::default() }
    }

    fn still(&self, exe: &Path) -> bool {
        let now = Known::of(exe);
        now.bytes > 0 && (&self.exe, self.bytes, self.modified) == (&now.exe, now.bytes, now.modified)
    }
}

static KNOWN: Mutex<Option<Known>> = Mutex::new(None);

fn known_file() -> PathBuf {
    super::dir().join("encoders.json")
}

fn known() -> Known {
    KNOWN.lock().unwrap().get_or_insert_with(|| std::fs::read(known_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()).clone()
}

fn remember(change: impl FnOnce(&mut Known)) {
    let mut k = known();
    change(&mut k);
    let _ = util::write_atomic(&known_file(), &serde_json::to_vec(&k).unwrap());
    *KNOWN.lock().unwrap() = Some(k);
}

/// Whether everything about the encoders is known without starting anything.
pub fn all_known() -> bool {
    let k = known();
    ffmpeg_file().is_some_and(|f| k.still(&f)) && k.gpu.is_some() && k.pieces.is_some() && ["hevc", "av1"].iter().all(|c| k.codecs.contains_key(*c))
}

/// Tests again what an earlier start found out (another graphics card, another driver); true when something changed.
pub fn recheck() -> bool {
    let before = known();
    if ffmpeg().map(|exe| !runs(&exe)).unwrap_or(true) {
        *FFMPEG.lock().unwrap() = None;
        remember(|k| *k = Known::default());
        return true;
    }
    let gpu = find_gpu();
    if Some(gpu) != before.gpu.as_deref() {
        remember(|k| (k.gpu, k.codecs, k.pieces) = (Some(gpu.into()), BTreeMap::new(), None));
    } else {
        for codec in ["hevc", "av1"] {
            let ok = test_codec(codec, gpu);
            remember(|k| { k.codecs.insert(codec.into(), ok); });
        }
    }
    known() != before
}

pub fn command(exe: &Path) -> Command {
    let mut c = util::quiet_command(&exe.display().to_string());
    c.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000 | 0x0000_4000); // no console window, below normal priority
    }
    #[cfg(target_os = "linux")]
    crate::linux::in_background(&mut c);
    c
}

fn runs(exe: &Path) -> bool {
    command(exe).args(["-hide_banner", "-version"]).stdout(Stdio::null()).stderr(Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
}

/// Linux: some systems' own ffmpeg (Fedora's ffmpeg-free) leaves out x264, which every video needs where the graphics
/// card has no encoder. Windows builds always have it.
fn writes_h264(exe: &Path) -> bool {
    !cfg!(target_os = "linux")
        || command(exe).args(["-hide_banner", "-encoders"]).stderr(Stdio::null()).output().map(|o| lists_x264(&String::from_utf8_lossy(&o.stdout))).unwrap_or(false)
}

/// Lines such as ` V....D libx264              libx264 H.264 / AVC ... (codec h264)`.
fn lists_x264(encoders: &str) -> bool {
    encoders.lines().any(|l| l.split_whitespace().nth(1) == Some("libx264"))
}

pub fn without_h264() -> bool {
    WITHOUT_H264.load(Ordering::SeqCst)
}

fn own_copy() -> PathBuf {
    super::dir().join("bin").join(if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" })
}

/// Where an ffmpeg can be, best first: the editor's download, the one set in the game, the game's own copy, one on PATH.
fn places() -> Vec<PathBuf> {
    let name = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    let mut tries = vec![own_copy()];
    for v in crate::versions::ALL {
        let game = v.home(util::root()).join("game");
        let set = crate::props::Props::load(&game.join("config/subframe.properties")).get_or("ffmpegPath", "").trim().to_string();
        if !set.is_empty() && set != "ffmpeg" {
            tries.push(PathBuf::from(set));
        }
        tries.push(game.join("subframe/ffmpeg").join(name));
    }
    tries.extend(std::env::var_os("PATH").iter().flat_map(std::env::split_paths).map(|d| d.join(name)));
    tries.retain(|t| t.is_file());
    tries
}

/// The file `ffmpeg` will most likely use, without starting it.
pub fn ffmpeg_file() -> Option<PathBuf> {
    FFMPEG.lock().unwrap().clone().or_else(|| places().into_iter().next())
}

/// The ffmpeg to use.
pub fn ffmpeg() -> Res<PathBuf> {
    let mut known_path = FFMPEG.lock().unwrap();
    if let Some(p) = known_path.as_ref() {
        return Ok(p.clone());
    }
    let mut poor = false;
    for t in places() {
        let tried = known().still(&t);
        if tried || runs(&t) {
            if !tried && !writes_h264(&t) {
                poor = true;
                continue;
            }
            if !tried {
                remember(|k| *k = Known::of(&t));
            }
            WITHOUT_H264.store(false, Ordering::SeqCst);
            *known_path = Some(t.clone());
            return Ok(t);
        }
    }
    WITHOUT_H264.store(poor, Ordering::SeqCst);
    Err(if poor { "The ffmpeg on this system cannot write H.264 video" } else { "ffmpeg is missing" }.into())
}

/// The search path with the editor's own ffmpeg first, when there is one.
#[cfg(target_os = "linux")]
pub fn path_with_own_copy() -> Option<std::ffi::OsString> {
    let own = own_copy();
    if !own.is_file() {
        return None;
    }
    let old = std::env::var_os("PATH").unwrap_or_default();
    std::env::join_paths(std::iter::once(own.parent()?.to_path_buf()).chain(std::env::split_paths(&old))).ok()
}

pub fn download_ffmpeg(progress: &mut dyn FnMut(f64)) -> Res<()> {
    if !cfg!(windows) && !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        return Err("Install ffmpeg with your package manager (for example: sudo apt install ffmpeg)".into());
    }
    let exe = own_copy();
    let folder = exe.parent().unwrap().to_path_buf();
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let zip = folder.join(if cfg!(windows) { "ffmpeg.zip" } else { "ffmpeg.tar.xz" });
    util::download(PACKAGE.url, &zip, PACKAGE.sha256, util::Algo::Sha256, false, &mut |done, total| progress(done as f64 / total.max(PACKAGE.bytes) as f64))?;
    let found = take_out(&zip, &folder, &exe)?;
    let _ = std::fs::remove_file(&zip);
    if found && runs(&exe) && writes_h264(&exe) {
        remember(|k| *k = Known::of(&exe));
        *FFMPEG.lock().unwrap() = Some(exe);
        WITHOUT_H264.store(false, Ordering::SeqCst);
        Ok(())
    } else {
        Err("The ffmpeg download did not contain a working ffmpeg".into())
    }
}

/// Takes ffmpeg out of the downloaded archive; false when it is not in there.
#[cfg(not(target_os = "linux"))]
fn take_out(zip: &Path, folder: &Path, exe: &Path) -> Res<bool> {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(zip).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        if entry.name().ends_with("/bin/ffmpeg.exe") {
            let part = folder.join("ffmpeg.part");
            let mut out = std::fs::File::create(&part).map_err(|e| e.to_string())?;
            std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
            drop(out);
            util::rename_retry(&part, exe).map_err(|e| e.to_string())?;
            return Ok(true);
        }
    }
    Ok(false)
}

/// Takes ffmpeg out of the downloaded .tar.xz with the system's `tar`, wherever in it it lies; false when it is not there.
#[cfg(target_os = "linux")]
fn take_out(archive: &Path, folder: &Path, exe: &Path) -> Res<bool> {
    use std::os::unix::fs::PermissionsExt;
    let all = folder.join("unpacked");
    util::delete_tree(&all);
    std::fs::create_dir_all(&all).map_err(|e| e.to_string())?;
    let r = (|| {
        let out = util::quiet_command("tar").env("LC_ALL", "C").arg("-xJf").arg(archive).arg("-C").arg(&all).stdin(Stdio::null()).output().map_err(|e| format!("The program tar is needed to unpack ffmpeg: {e}"))?;
        if !out.status.success() {
            let text = String::from_utf8_lossy(&out.stderr);
            if text.contains("xz: Cannot exec") {
                return Err("The program xz is needed to unpack ffmpeg. Install it (package xz-utils on Debian, Ubuntu and Mint, xz elsewhere) and press Get FFmpeg again.".to_string());
            }
            return Err(format!("Could not unpack ffmpeg: {}", text.lines().next().unwrap_or("tar stopped")));
        }
        let Some(found) = find_file(&all, "ffmpeg", 3) else { return Ok(false) };
        std::fs::set_permissions(&found, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
        util::rename_retry(&found, exe).map_err(|e| e.to_string())?;
        Ok(true)
    })();
    util::delete_tree(&all);
    let _ = std::fs::remove_file(archive);
    r
}

#[cfg(target_os = "linux")]
fn find_file(dir: &Path, name: &str, deep: u32) -> Option<PathBuf> {
    let inside: Vec<PathBuf> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).collect();
    let real = |p: &&PathBuf| !p.is_symlink();
    inside.iter().filter(real).find(|p| p.is_file() && util::file_name(p) == name).cloned()
        .or_else(|| if deep == 0 { None } else { inside.iter().filter(real).filter(|p| p.is_dir()).find_map(|p| find_file(p, name, deep - 1)) })
}

/// Runs ffmpeg to the end; its own words when it fails.
pub fn run(args: &[String]) -> Res<()> {
    let out = command(&ffmpeg()?).args(["-hide_banner", "-loglevel", "error", "-y"]).args(args).stdout(Stdio::null()).stderr(Stdio::piped()).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&out.stderr);
    Err(text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("ffmpeg stopped").trim().to_string())
}

// ---------------------------------------------------------------- what is in a file

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Probe {
    pub duration: f64,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub codec: String,
    pub pixels: String,
    pub audio: bool,
    pub picture: bool,
}

pub fn probe(path: &Path) -> Res<Probe> {
    let out = command(&ffmpeg()?).arg("-hide_banner").arg("-i").arg(path).stdout(Stdio::null()).stderr(Stdio::piped()).output().map_err(|e| e.to_string())?;
    parse_probe(&String::from_utf8_lossy(&out.stderr)).ok_or_else(|| "This file has no picture or sound luka can read".into())
}

fn parse_probe(text: &str) -> Option<Probe> {
    let mut p = Probe::default();
    let mut turned = false;
    for line in text.lines() {
        let l = line.trim();
        if let Some(d) = l.strip_prefix("Duration: ") {
            let parts: Vec<f64> = d.split(',').next()?.split(':').filter_map(|x| x.trim().parse().ok()).collect();
            if let [h, m, s] = parts[..] {
                p.duration = h * 3600.0 + m * 60.0 + s;
            }
        } else if l.starts_with("Stream #") && l.contains(" Audio: ") {
            p.audio = true;
        } else if l.starts_with("Stream #") && l.contains(" Video: ") && !p.picture && !l.contains("(attached pic)") {
            let rest = l.split(" Video: ").nth(1)?;
            p.codec = rest.split([' ', ',']).next()?.to_string();
            // commas inside brackets do not separate: "yuv420p(tv, bt709, progressive)"
            let (mut depth, mut parts, mut now) = (0, vec![], String::new());
            for c in rest.chars() {
                match c {
                    '(' | '[' => depth += 1,
                    ')' | ']' => depth -= 1,
                    ',' if depth == 0 => {
                        parts.push(std::mem::take(&mut now));
                        continue;
                    }
                    _ => {}
                }
                now.push(c);
            }
            parts.push(now);
            p.pixels = parts.get(1).map(|s| s.trim().split('(').next().unwrap_or("").to_string()).unwrap_or_default();
            for part in &parts {
                let word = part.trim().split(' ').next().unwrap_or("");
                if let Some((w, h)) = word.split_once('x') {
                    if let (Ok(w), Ok(h)) = (w.parse(), h.parse()) {
                        (p.width, p.height) = (w, h);
                    }
                }
                if part.trim().ends_with(" fps") {
                    let n = part.trim().trim_end_matches(" fps");
                    p.fps = n.trim_end_matches('k').parse().unwrap_or(0.0) * if n.ends_with('k') { 1000.0 } else { 1.0 };
                }
            }
            p.picture = p.width > 0;
        } else if l.starts_with("displaymatrix: rotation of") {
            let deg: f64 = l.split_whitespace().nth(3).and_then(|x| x.parse().ok()).unwrap_or(0.0);
            turned = (deg.abs() - 90.0).abs() < 1.0;
        }
    }
    if turned {
        std::mem::swap(&mut p.width, &mut p.height);
    }
    (p.picture || p.audio).then_some(p)
}

// ---------------------------------------------------------------- picture strips and sound curves

pub const STRIP_W: u32 = 160;
pub const STRIP_COLS: u32 = 20;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Strip {
    pub count: u32,
    pub cols: u32,
    pub w: u32,
    pub h: u32,
    pub step: f64,
}

pub fn strip_layout(p: &Probe) -> Strip {
    let step = (p.duration / 240.0).max(0.25);
    let count = ((p.duration / step).ceil() as u32).clamp(1, 240);
    let h = ((STRIP_W as f64 * p.height.max(1) as f64 / p.width.max(1) as f64 / 2.0).round() as u32 * 2).clamp(16, 284);
    Strip { count, cols: STRIP_COLS, w: STRIP_W, h, step }
}

fn strip_filter(s: &Strip) -> String {
    format!("fps={}:start_time=0:round=down,tpad=stop_mode=clone:stop=8,scale={}:{},tile={}x{}", 1.0 / s.step, s.w, s.h, s.cols, s.count.div_ceil(s.cols))
}

/// The strip and the sound curve of a preview copy in one go: one program start instead of two.
pub fn make_both(src: &Path, p: &Probe, strip: &Path, peaks: &Path) -> Res<()> {
    let s = strip_layout(p);
    let part = strip.with_extension("part.jpg");
    let mut child = command(&ffmpeg()?)
        .args(["-hide_banner", "-loglevel", "error", "-y", "-skip_frame", "nokey", "-i"]).arg(src)
        .args(["-map", "0:v:0", "-vf", &strip_filter(&s), "-frames:v", "1", "-q:v", "5"]).arg(&part)
        .args(["-map", "0:a:0", "-ac", "1", "-ar", "8000", "-f", "s16le", "-"])
        .stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    child.stdout.take().unwrap().read_to_end(&mut raw).map_err(|e| e.to_string())?;
    if !child.wait().map_err(|e| e.to_string())?.success() {
        return Err("The preview copy cannot be read".into());
    }
    util::write_atomic(peaks, &peaks_of(&samples(&raw)))?;
    util::rename_retry(&part, strip).map_err(|e| e.to_string())
}

pub fn make_strip(src: &Path, p: &Probe, many_keyframes: bool, out: &Path) -> Res<()> {
    let s = strip_layout(p);
    let part = out.with_extension("part.jpg");
    let mut a: Vec<String> = vec![];
    if many_keyframes {
        a.extend(["-skip_frame".into(), "nokey".into()]);
    }
    a.extend([
        "-i".into(), src.display().to_string(), "-an".into(),
        "-vf".into(), strip_filter(&s),
        "-frames:v".into(), "1".into(), "-q:v".into(), "5".into(), part.display().to_string(),
    ]);
    run(&a)?;
    util::rename_retry(&part, out).map_err(|e| e.to_string())
}

/// The strip of a recording out of the small pictures it carries (seconds, JPEG), for the time before there is a film of it.
pub fn strip_from(pictures: &[(f64, Vec<u8>)], duration: f64, out: &Path) -> Res<Strip> {
    use std::io::Write;
    let mut s = strip_layout(&Probe { duration, width: 16, height: 9, ..Default::default() });
    s.step = s.step.max(1.0);
    s.count = ((duration / s.step).ceil() as u32).clamp(1, 240);
    let part = out.with_extension("part.jpg");
    let mut child = command(&ffmpeg()?)
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "image2pipe", "-c:v", "mjpeg", "-i", "-", "-vf"])
        .arg(format!("scale={}:{},tile={}x{}", s.w, s.h, s.cols, s.count.div_ceil(s.cols)))
        .args(["-frames:v", "1", "-q:v", "5"]).arg(&part)
        .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    let mut to = child.stdin.take().unwrap();
    for n in 0..s.count {
        let at = n as f64 * s.step;
        let i = pictures.partition_point(|p| p.0 < at + s.step / 2.0).saturating_sub(1);
        if to.write_all(&pictures[i].1).is_err() {
            break;
        }
    }
    drop(to);
    if !child.wait().map_err(|e| e.to_string())?.success() {
        return Err("The pictures of this recording cannot be read".into());
    }
    util::rename_retry(&part, out).map_err(|e| e.to_string())?;
    Ok(s)
}

pub const PEAKS_PER_SECOND: usize = 100;

/// The loudest sample of every 10 ms, one byte each.
pub fn make_peaks(src: &Path, out: &Path) -> Res<()> {
    util::write_atomic(out, &peaks_of(&decode_mono(src, 8000)?))
}

fn peaks_of(pcm: &[i16]) -> Vec<u8> {
    pcm.chunks(8000 / PEAKS_PER_SECOND).map(|c| (c.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0) >> 7).min(255) as u8).collect()
}

fn samples(raw: &[u8]) -> Vec<i16> {
    raw.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect()
}

pub fn decode_mono(src: &Path, rate: u32) -> Res<Vec<i16>> {
    let mut child = command(&ffmpeg()?)
        .args(["-hide_banner", "-loglevel", "error", "-i"]).arg(src)
        .args(["-vn", "-ac", "1", "-ar", &rate.to_string(), "-f", "s16le", "-"])
        .stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    child.stdout.take().unwrap().read_to_end(&mut raw).map_err(|e| e.to_string())?;
    let _ = child.wait();
    Ok(samples(&raw))
}

// ---------------------------------------------------------------- encoders

/// Encodes a few black frames. `device` is the graphics card's file for VAAPI, "" for everything else.
fn works(args: &str, size: &str, device: &str) -> bool {
    let Ok(exe) = ffmpeg() else { return false };
    command(&exe).args(test_args(args, size, device)).stdout(Stdio::null()).stderr(Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
}

fn test_args(args: &str, size: &str, device: &str) -> Vec<String> {
    let mut a: Vec<String> = ["-hide_banner", "-loglevel", "error"].map(String::from).into();
    if !device.is_empty() {
        a.extend(["-vaapi_device".into(), device.into()]);
    }
    a.extend(["-f", "lavfi", "-i", &format!("color=c=black:s={size}:r=60"), "-frames:v", "6"].map(String::from));
    if !device.is_empty() {
        a.extend(["-vf".into(), UPLOAD.trim_start_matches(',').into()]);
    }
    a.extend(args.split_whitespace().map(String::from));
    a.extend(["-f", "null", "-"].map(String::from));
    a
}

/// VAAPI (AMD and Intel cards on Linux) encodes pictures that lie in the card's memory: the last filter puts them there.
const UPLOAD: &str = ",format=nv12,hwupload";

/// The graphics cards VAAPI can use, `/dev/dri/renderD128` and up.
fn render_nodes() -> Vec<String> {
    let mut all: Vec<String> = std::fs::read_dir("/dev/dri").into_iter().flatten().flatten().map(|e| e.path().display().to_string()).filter(|p| p.starts_with("/dev/dri/renderD")).collect();
    all.sort_by_key(|p| (p.len(), p.clone()));
    all
}

/// The first card that really encodes with VAAPI, "" for none.
fn vaapi_device() -> &'static str {
    static DEVICE: OnceLock<String> = OnceLock::new();
    DEVICE.get_or_init(|| render_nodes().into_iter().find(|d| works("-c:v h264_vaapi -rc_mode CQP -qp 20", "640x360", d)).unwrap_or_default())
}

/// What ffmpeg needs before its input for these output arguments.
pub fn before_input(args: &str) -> Vec<String> {
    if args.contains("_vaapi") { vec!["-vaapi_device".into(), vaapi_device().into()] } else { vec![] }
}

/// What the picture filters end with for these output arguments.
pub fn last_filter(args: &str) -> &'static str {
    if args.contains("_vaapi") { UPLOAD } else { "" }
}

fn find_gpu() -> &'static str {
    kinds().iter().find(|k| if **k == "vaapi" { !vaapi_device().is_empty() } else { works(&format!("-c:v h264_{k} -pix_fmt yuv420p"), "640x360", "") }).copied().unwrap_or("")
}

fn kinds() -> &'static [&'static str] {
    if cfg!(windows) { &["nvenc", "amf", "qsv"] } else { &["nvenc", "vaapi", "qsv"] }
}

/// One test at a time: who asks for the same thing meanwhile gets the first one's answer.
static TESTING: Mutex<()> = Mutex::new(());

/// The graphics card's encoder family that works here: nvenc, amf, vaapi, qsv, or "" for the processor.
pub fn gpu() -> &'static str {
    let _ = ffmpeg(); // what is known belongs to this one
    let read = || known().gpu.map(|g| kinds().iter().find(|k| **k == g).copied().unwrap_or(""));
    read().unwrap_or_else(|| {
        let _one = TESTING.lock().unwrap();
        read().unwrap_or_else(|| {
            let kind = find_gpu();
            remember(|k| k.gpu = Some(kind.into()));
            kind
        })
    })
}

fn test_codec(codec: &str, kind: &str) -> bool {
    match kind {
        "" => false,
        "vaapi" => works(&format!("-c:v {codec}_vaapi -rc_mode CQP -qp 20"), "640x360", vaapi_device()),
        kind => works(&format!("-c:v {codec}_{kind} -pix_fmt yuv420p"), "640x360", ""),
    }
}

pub fn has_codec(codec: &str) -> bool {
    if codec == "h264" {
        return true;
    }
    let kind = gpu();
    let read = || known().codecs.get(codec).copied();
    read().unwrap_or_else(|| {
        let _one = TESTING.lock().unwrap();
        read().unwrap_or_else(|| {
            let ok = test_codec(codec, kind);
            remember(|k| { k.codecs.insert(codec.into(), ok); });
            ok
        })
    })
}

/// Added to a recording's preview, so it can be played while it is written.
pub const PIECES: &str = " -movflags +frag_keyframe+empty_moov+default_base_moof";

/// Whether the hidden game's test of its encoder arguments (into nothing) accepts `PIECES` with this ffmpeg.
pub fn writes_pieces() -> bool {
    gpu();
    let read = || known().pieces;
    read().unwrap_or_else(|| {
        let _one = TESTING.lock().unwrap();
        read().unwrap_or_else(|| {
            let ok = works(&format!("-c:v libx264 -pix_fmt yuv420p{PIECES}"), "256x256", "");
            remember(|k| k.pieces = Some(ok));
            ok
        })
    })
}

/// Output arguments at a constant quality (lower = better, about 12 to 30), with a keyframe every `gop` frames.
/// `max_kbps` caps the rate for exports with a size limit.
pub fn encode_args(codec: &str, quality: u32, gop: u32, fast: bool, max_kbps: Option<u32>) -> String {
    args_for(if codec == "h264" || has_codec(codec) { gpu() } else { "" }, codec, quality, gop, fast, max_kbps)
}

/// The same for a recording the hidden game encodes. The game takes the first graphics card for VAAPI and its own
/// settings when that one refuses, which a preview cannot play: with another card the processor encodes.
pub fn game_args(codec: &str, quality: u32, gop: u32, fast: bool) -> String {
    let args = encode_args(codec, quality, gop, fast, None);
    if args.contains("_vaapi") && render_nodes().first().map(String::as_str) != Some(vaapi_device()) { args_for("", codec, quality, gop, fast, None) } else { args }
}

fn args_for(kind: &str, codec: &str, quality: u32, gop: u32, fast: bool, max_kbps: Option<u32>) -> String {
    let q = quality.clamp(1, 40);
    let cap = max_kbps.map(|k| format!(" -maxrate {k}k -bufsize {}k", k * 2)).unwrap_or_default();
    let tag = if codec == "hevc" { " -tag:v hvc1" } else { "" };
    let core = match kind {
        "nvenc" => format!("-c:v {codec}_nvenc -preset {} -tune hq -rc vbr -cq {q} -b:v 0{}", if fast { "p3" } else { "p5" }, if fast { " -bf 0" } else { "" }),
        "amf" => format!("-c:v {codec}_amf -usage transcoding -quality {} -rc cqp -qp_i {q} -qp_p {q}", if fast { "speed" } else { "quality" }),
        // AV1 counts to 255 where the others count to 51
        "vaapi" => format!("-c:v {codec}_vaapi -rc_mode CQP -qp {}{}", if codec == "av1" { (q + 8) * 4 } else { q }, if fast { " -bf 0" } else { "" }),
        "qsv" => format!("-c:v {codec}_qsv -preset {} -global_quality {q}", if fast { "veryfast" } else { "slow" }),
        _ if codec == "hevc" => format!("-c:v libx265 -preset {} -crf {q} -x265-params log-level=error", if fast { "ultrafast" } else { "medium" }),
        _ if codec == "av1" => format!("-c:v libsvtav1 -preset {} -crf {}", if fast { 10 } else { 7 }, q + 8),
        _ => format!("-c:v libx264 -preset {} -crf {q}{}", if fast { "veryfast" } else { "medium" }, if fast { " -bf 0" } else { "" }),
    };
    // constant-QP modes cannot be capped: with a size limit those cards use a bitrate target instead
    let core = match (kind, max_kbps) {
        ("amf", Some(k)) => format!("-c:v {codec}_amf -usage transcoding -quality quality -rc vbr_peak -b:v {}k", k * 9 / 10),
        ("vaapi", Some(k)) => format!("-c:v {codec}_vaapi -b:v {}k", k * 9 / 10),
        ("qsv", Some(k)) => format!("-c:v {codec}_qsv -preset slow -b:v {}k", k * 9 / 10),
        _ => core,
    };
    // VAAPI's pictures are in the card already, in its own format
    let pixels = if kind == "vaapi" { "" } else { " -pix_fmt yuv420p" };
    format!("{core}{cap} -g {gop}{pixels}{tag}")
}

/// A browser window plays this file as it is, smoothly enough to scrub; anything else gets a preview copy.
pub fn plays_directly(p: &Probe, path: &Path) -> bool {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if !p.picture {
        return matches!(ext.as_str(), "mp3" | "wav" | "m4a" | "ogg" | "flac" | "aac" | "opus");
    }
    p.codec == "h264" && p.pixels.starts_with("yuv") && p.pixels.contains("420p") && p.width <= 1920 && p.height <= 1200 && p.fps <= 61.0 && matches!(ext.as_str(), "mp4" | "mov" | "m4v")
}

/// Runs ffmpeg with progress (0..1 of `seconds`); `stop` ends it.
pub fn run_progress(args: &[String], seconds: f64, stop: &AtomicBool, progress: &mut dyn FnMut(f64)) -> Res<()> {
    let mut child = command(&ffmpeg()?)
        .args(["-hide_banner", "-loglevel", "error", "-nostats", "-progress", "pipe:1", "-y"]).args(args)
        .stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    let mut err = child.stderr.take().unwrap();
    let words = std::thread::spawn(move || { let mut s = String::new(); let _ = err.read_to_string(&mut s); s });
    let out = std::io::BufReader::new(child.stdout.take().unwrap());
    for line in std::io::BufRead::lines(out).map_while(Result::ok) {
        if stop.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Stopped".into());
        }
        if let Some(us) = line.strip_prefix("out_time_us=").and_then(|v| v.parse::<f64>().ok()) {
            progress((us / 1e6 / seconds.max(0.01)).clamp(0.0, 1.0));
        }
    }
    let ok = child.wait().map(|s| s.success()).unwrap_or(false);
    let text = words.join().unwrap_or_default();
    if ok { Ok(()) } else { Err(text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("ffmpeg stopped").trim().into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vaapi_arguments() {
        assert_eq!(args_for("vaapi", "h264", 24, 12, true, None), "-c:v h264_vaapi -rc_mode CQP -qp 24 -bf 0 -g 12");
        assert_eq!(args_for("vaapi", "hevc", 18, 120, false, None), "-c:v hevc_vaapi -rc_mode CQP -qp 18 -g 120 -tag:v hvc1");
        assert_eq!(args_for("vaapi", "av1", 18, 120, false, None), "-c:v av1_vaapi -rc_mode CQP -qp 104 -g 120");
        assert_eq!(args_for("vaapi", "h264", 18, 120, false, Some(1000)), "-c:v h264_vaapi -b:v 900k -maxrate 1000k -bufsize 2000k -g 120");
        let test = test_args("-c:v h264_vaapi", "640x360", "/dev/dri/renderD129").join(" ");
        assert_eq!(test, "-hide_banner -loglevel error -vaapi_device /dev/dri/renderD129 -f lavfi -i color=c=black:s=640x360:r=60 -frames:v 6 -vf format=nv12,hwupload -c:v h264_vaapi -f null -");
        assert_eq!(last_filter("-c:v h264_vaapi -g 12"), ",format=nv12,hwupload");
    }

    #[test]
    fn other_encoders_keep_their_arguments() {
        assert_eq!(args_for("nvenc", "h264", 24, 12, true, None), "-c:v h264_nvenc -preset p3 -tune hq -rc vbr -cq 24 -b:v 0 -bf 0 -g 12 -pix_fmt yuv420p");
        assert_eq!(args_for("amf", "hevc", 18, 120, false, None), "-c:v hevc_amf -usage transcoding -quality quality -rc cqp -qp_i 18 -qp_p 18 -g 120 -pix_fmt yuv420p -tag:v hvc1");
        assert_eq!(args_for("qsv", "h264", 18, 120, false, Some(1000)), "-c:v h264_qsv -preset slow -b:v 900k -maxrate 1000k -bufsize 2000k -g 120 -pix_fmt yuv420p");
        assert_eq!(args_for("", "h264", 18, 120, false, None), "-c:v libx264 -preset medium -crf 18 -g 120 -pix_fmt yuv420p");
        assert_eq!(test_args("-c:v h264_nvenc -pix_fmt yuv420p", "640x360", "").join(" "), "-hide_banner -loglevel error -f lavfi -i color=c=black:s=640x360:r=60 -frames:v 6 -c:v h264_nvenc -pix_fmt yuv420p -f null -");
        assert_eq!((before_input("-c:v libx264"), last_filter("-c:v h264_nvenc")), (vec![], ""));
    }

    #[test]
    fn finds_x264_in_the_list() {
        assert!(lists_x264(" V..... = Video\n ------\n V....D libx264              libx264 H.264 / AVC (codec h264)\n"));
        assert!(!lists_x264(" V....D libx264rgb           libx264 H.264 RGB (codec h264)\n V....D h264_vaapi           H.264/AVC (VAAPI) (codec h264)\n"));
        assert!(!lists_x264(""));
    }

    /// An archive as the download's (programs, no folder), made with the system's tar.
    #[cfg(target_os = "linux")]
    #[test]
    fn takes_the_program_out_of_a_tar_xz() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("luka-unpack-{}", std::process::id()));
        util::delete_tree(&dir);
        let (made, bin) = (dir.join("made"), dir.join("bin"));
        std::fs::create_dir_all(&made).unwrap();
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(made.join("ffmpeg"), "program").unwrap();
        std::fs::write(made.join("ffprobe"), "other").unwrap();
        let archive = bin.join("ffmpeg.tar.xz");
        let done = Command::new("tar").arg("-cJf").arg(&archive).arg("-C").arg(&made).args(["ffmpeg", "ffprobe"]).status().unwrap();
        assert!(done.success(), "tar and xz are needed for this test");
        let exe = bin.join("ffmpeg");
        assert_eq!(take_out(&archive, &bin, &exe), Ok(true));
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "program");
        assert_eq!(std::fs::metadata(&exe).unwrap().permissions().mode() & 0o777, 0o755);
        assert_eq!(std::fs::read_dir(&bin).unwrap().count(), 1, "only the program stays");
        // a later version may put it into folders
        std::fs::create_dir_all(made.join("ffmpeg-x/bin")).unwrap();
        std::fs::rename(made.join("ffmpeg"), made.join("ffmpeg-x/bin/ffmpeg")).unwrap();
        assert_eq!(find_file(&made, "ffmpeg", 3), Some(made.join("ffmpeg-x/bin/ffmpeg")));
        assert_eq!(find_file(&made, "ffplay", 3), None);
        util::delete_tree(&dir);
    }

    #[test]
    fn reads_probe_text() {
        let p = parse_probe("  Duration: 00:01:02.50, start: 0.0, bitrate: 1 kb/s\n  Stream #0:0[0x1](und): Video: h264 (High) (avc1 / 0x31637661), yuv420p(tv, bt709, progressive), 1920x1080 [SAR 1:1 DAR 16:9], 26 kb/s, 60 fps, 60 tbr, 15360 tbn (default)\n  Stream #0:1[0x2](und): Audio: aac (LC), 48000 Hz, stereo").unwrap();
        assert_eq!((p.width, p.height, p.fps, p.duration, p.audio), (1920, 1080, 60.0, 62.5, true));
        assert_eq!((p.codec.as_str(), p.pixels.as_str()), ("h264", "yuv420p"));
        assert!(plays_directly(&p, Path::new("a.mp4")));
        assert!(parse_probe("Invalid data found").is_none());
    }
}
