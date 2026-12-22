//! Makes the finished video. The page works out what every frame looks like (the same numbers its preview draws with)
//! and sends that as a plan; this side has the recordings encoded at full quality, mixes the sound, puts the pictures
//! together row by row on all processor threads, and hands them to the encoder. ffmpeg only decodes and encodes, so the
//! result does not depend on its filters and matches the preview.

use super::{media, queue};
use crate::util::{self, Res};
use base64::Engine;
use rayon::prelude::*;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver};
use std::sync::Arc;
use std::time::Instant;

/// Numbers per layer and frame; `src/editor/lib/frame.ts` writes them in this order.
pub const ROW: usize = 28;
const T: usize = 0; // source time in seconds
const UV: usize = 1; // six numbers: output position (0..1) to source position (0..1)
const OPACITY: usize = 7;
const COLOR: usize = 8; // twelve numbers: three rows of a 3x4 matrix
const SPLIT: usize = 20;
const BLUR: usize = 21;
const PIXELATE: usize = 22;
const VIGNETTE: usize = 23;
const MASK: usize = 24;
const MASK_AT: usize = 25;
const BLEND: usize = 26;

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
struct Source {
    /// replay, video, image or solid
    kind: String,
    #[serde(default)]
    path: String,
    #[serde(default)]
    start: f64,
    #[serde(default)]
    end: f64,
    /// how densely frames are needed: 0.5 when the slowest part plays at half speed
    #[serde(default = "one")]
    speed: f64,
    #[serde(default)]
    width: u32,
    #[serde(default)]
    height: u32,
    #[serde(default)]
    look: BTreeMap<String, String>,
    #[serde(default)]
    color: [u8; 3],
}

fn one() -> f64 {
    1.0
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
struct Layer {
    source: usize,
    first: usize,
    count: usize,
    /// base64 of little-endian f32 rows; a single row stands for every frame
    rows: String,
    /// source time per frame when only one row is given
    #[serde(default)]
    step: f64,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
struct Sound {
    source: usize,
    /// seconds on the timeline
    at: f64,
    dur: f64,
    /// source seconds at `at`, and how fast it plays
    from: f64,
    #[serde(default = "one")]
    speed: f64,
    /// [seconds from `at`, source seconds] for speed ramps
    #[serde(default)]
    warp: Vec<[f64; 2]>,
    /// [seconds from `at`, loudness]
    gain: Vec<[f32; 2]>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
struct Plan {
    #[serde(default)]
    out: String,
    width: usize,
    height: usize,
    fps: u32,
    frames: usize,
    #[serde(default = "quality")]
    quality: u32,
    #[serde(default)]
    codec: String,
    #[serde(default)]
    max_mb: f64,
    #[serde(default = "blend")]
    subframes: u32,
    #[serde(default = "one")]
    shutter: f64,
    #[serde(default = "blend")]
    scale: u32,
    #[serde(default)]
    draft: bool,
    sources: Vec<Source>,
    layers: Vec<Layer>,
    #[serde(default)]
    sounds: Vec<Sound>,
}

fn quality() -> u32 {
    18
}
fn blend() -> u32 {
    1
}

static BUSY: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);

pub fn stop() {
    STOP.store(true, Ordering::SeqCst);
}

pub fn busy() -> bool {
    BUSY.load(Ordering::SeqCst)
}

fn tell(state: &str, stage: &str, p: f64, extra: Value) {
    let mut v = json!({ "state": state, "stage": stage, "progress": p });
    for (k, x) in extra.as_object().into_iter().flatten() {
        v[k] = x.clone();
    }
    super::emit("export", v);
}

/// Starts an export; `export` events tell how it goes.
pub fn start(args: Value) -> Res<Value> {
    let plan: Plan = serde_json::from_value(args).map_err(|e| format!("The export plan is not readable: {e}"))?;
    if BUSY.swap(true, Ordering::SeqCst) {
        return Err("An export is running already".into());
    }
    STOP.store(false, Ordering::SeqCst);
    std::thread::spawn(move || {
        let began = Instant::now();
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| export(&plan))).unwrap_or_else(|_| Err("The export stopped because of an error in the editor".into()));
        let part = part_file(Path::new(&plan.out));
        BUSY.store(false, Ordering::SeqCst);
        match r {
            Ok(()) => {
                util::log(&format!("editor: exported {} frames in {:.1} s", plan.frames, began.elapsed().as_secs_f64()));
                tell("done", "", 1.0, json!({ "out": plan.out, "seconds": began.elapsed().as_secs_f64(), "bytes": std::fs::metadata(&plan.out).map(|m| m.len()).unwrap_or(0) }));
            }
            Err(e) => {
                let _ = std::fs::remove_file(part);
                let stopped = STOP.load(Ordering::SeqCst);
                util::log(&format!("editor: export {}: {e}", if stopped { "stopped" } else { "failed" }));
                tell(if stopped { "stopped" } else { "error" }, "", 0.0, json!({ "message": e }));
            }
        }
    });
    Ok(Value::Null)
}

fn part_file(out: &Path) -> PathBuf {
    out.with_file_name(format!(".{}.part.mp4", out.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()))
}

/// A source once it is an ordinary file: seconds into the file = (source seconds - start) / speed.
#[derive(Clone)]
struct Ready {
    file: PathBuf,
    start: f64,
    speed: f64,
    audio: bool,
    fps: f64,
    tall: bool,
}

/// Every stretch of a recording the edit uses, encoded once: stretches of the same recording that touch are one job.
fn recordings(plan: &Plan) -> Res<Vec<Option<Ready>>> {
    struct Stretch {
        path: String,
        look: BTreeMap<String, String>,
        speed: f64,
        start: f64,
        end: f64,
        w: u32,
        h: u32,
        of: Vec<usize>,
    }
    let mut parts: Vec<Stretch> = vec![];
    let mut order: Vec<usize> = (0..plan.sources.len()).filter(|&i| plan.sources[i].kind == "replay").collect();
    order.sort_by(|&a, &b| plan.sources[a].start.total_cmp(&plan.sources[b].start));
    for i in order {
        let s = &plan.sources[i];
        match parts.iter_mut().find(|p| p.path == s.path && p.look == s.look && (p.speed - s.speed).abs() < 1e-6 && s.start < p.end + 1.0) {
            Some(p) => {
                p.end = p.end.max(s.end);
                (p.w, p.h) = (p.w.max(s.width), p.h.max(s.height));
                p.of.push(i);
            }
            None => parts.push(Stretch { path: s.path.clone(), look: s.look.clone(), speed: s.speed, start: s.start, end: s.end, w: s.width, h: s.height, of: vec![i] }),
        }
    }
    let mut out: Vec<Option<Ready>> = vec![None; plan.sources.len()];
    let mut jobs = vec![];
    for p in parts {
        let path = PathBuf::from(&p.path);
        let (key, info) = super::info_of(&path)?;
        let end = p.end.min(info.duration);
        let start = p.start.min(end - 0.05).max(0.0);
        // only its sound is used: the picture can be small
        let (w, h, scale) = if p.w < 16 { (640, 360, 1) } else { (p.w, p.h, plan.scale) };
        let (file, start, speed, fps) = if plan.draft {
            (super::cache().join(format!("{}.mp4", super::proxy_key(&key, &p.look))), 0.0, 1.0, 60.0)
        } else {
            let mut look = super::game_look(&p.look);
            let people = super::people::part(&p.look);
            let mut what = format!("{start:.4}|{end:.4}|{:.5}|{}x{}|{}|{}|{}|{look:?}|q14{}", p.speed, w, h, plan.fps, plan.subframes, plan.shutter, if scale > 1 { format!("|x{scale}") } else { String::new() });
            if !people.is_empty() {
                what += &format!("|{people:?}");
            }
            let file = super::cache().join(format!("{key}-r-{}.mp4", super::short_hash(&what)));
            if !file.is_file() {
                look.extend(super::people::job_keys(&p.look)?);
                let id = queue::add("render", &util::file_name(&path), &key, &file, queue::EXPORT, queue::Work::Game(queue::GameWork {
                    recording: path, mc: info.mc, start, end, speed: p.speed, width: w, height: h, fps: plan.fps, subframes: plan.subframes, shutter: plan.shutter, scale,
                    encoder: media::game_args("h264", 14, plan.fps * 2, false), look,
                }));
                jobs.push((id, (end - start) / p.speed));
            }
            (file, start, p.speed, plan.fps as f64)
        };
        for i in p.of {
            out[i] = Some(Ready { file: file.clone(), start, speed, audio: true, fps, tall: true });
        }
    }
    let all: f64 = jobs.iter().map(|j| j.1).sum();
    let mut before = 0.0;
    let count = jobs.len();
    for (n, (id, len)) in jobs.iter().enumerate() {
        queue::wait(*id, &STOP, &mut |v| tell("running", "recordings", (before + v.progress * len) / all, json!({ "clip": n + 1, "clips": count, "message": v.message })))
            .map_err(|e| { for (id, _) in &jobs { queue::stop(*id); } e })?;
        before += len;
    }
    Ok(out)
}

fn ready_sources(plan: &Plan) -> Res<Vec<Option<Ready>>> {
    let mut out = recordings(plan)?;
    for (i, s) in plan.sources.iter().enumerate() {
        match s.kind.as_str() {
            "video" | "audio" => {
                let p = media::probe(Path::new(&s.path)).map_err(|e| format!("{}: {e}", util::file_name(Path::new(&s.path))))?;
                out[i] = Some(Ready { file: s.path.clone().into(), start: 0.0, speed: 1.0, audio: p.audio, fps: if p.fps > 0.5 { p.fps } else { 30.0 }, tall: p.height >= 720 });
            }
            "image" => out[i] = Some(Ready { file: s.path.clone().into(), start: 0.0, speed: 1.0, audio: false, fps: 0.0, tall: false }),
            _ => {}
        }
    }
    Ok(out)
}

fn export(plan: &Plan) -> Res<()> {
    if plan.frames == 0 {
        return Err("The timeline is empty".into());
    }
    let out = PathBuf::from(&plan.out);
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("Cannot write to {}: {e}", parent.display()))?;
    }
    tell("running", "recordings", 0.0, json!({}));
    let ready = ready_sources(plan)?;
    let seconds = plan.frames as f64 / plan.fps as f64;
    tell("running", "sound", 0.0, json!({}));
    let wav = out.with_file_name(format!(".{}.part.wav", out.file_stem().unwrap_or_default().to_string_lossy()));
    let sound = if plan.sounds.is_empty() { false } else { mix(plan, &ready, seconds, &wav)?; true };
    let r = pictures(plan, &ready, seconds, sound.then_some(&wav), &part_file(&out));
    let _ = std::fs::remove_file(&wav);
    r?;
    let _ = std::fs::remove_file(&out);
    util::rename_retry(&part_file(&out), &out).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------- pictures

struct Track {
    first: usize,
    count: usize,
    rows: Vec<f32>,
    step: f64,
    source: usize,
}

impl Track {
    /// The numbers of one frame, with the source time filled in.
    fn row(&self, n: usize) -> ([f32; ROW], f64) {
        let mut r = [0.0; ROW];
        if self.rows.len() == ROW {
            r.copy_from_slice(&self.rows);
            let t = self.rows[T] as f64 + self.step * n as f64;
            (r, t)
        } else {
            r.copy_from_slice(&self.rows[n * ROW..(n + 1) * ROW]);
            (r, r[T] as f64)
        }
    }
}

fn tracks(plan: &Plan) -> Res<Vec<Track>> {
    plan.layers.iter().map(|l| {
        let raw = base64::engine::general_purpose::STANDARD.decode(&l.rows).map_err(|e| e.to_string())?;
        let rows: Vec<f32> = raw.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        if l.source >= plan.sources.len() || (rows.len() != ROW && rows.len() != ROW * l.count) {
            return Err("The export plan has a damaged layer".into());
        }
        Ok(Track { first: l.first, count: l.count, rows, step: l.step, source: l.source })
    }).collect()
}

pub struct Picture {
    pub w: usize,
    pub h: usize,
    /// premultiplied RGBA
    pub px: Vec<u8>,
}

/// Frames of one layer, decoded ahead by ffmpeg.
enum Feed {
    Video { child: Child, frames: Receiver<Arc<Picture>>, start: f64, speed: f64, fps: f64, at: i64, now: Option<Arc<Picture>> },
    Still(Arc<Picture>),
}

impl Drop for Feed {
    fn drop(&mut self) {
        if let Feed::Video { child, .. } = self {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn open_feed(plan: &Plan, s: &Source, r: &Option<Ready>, from: f64, to: f64) -> Res<Feed> {
    if s.kind == "solid" {
        return Ok(Feed::Still(Arc::new(Picture { w: 1, h: 1, px: vec![s.color[0], s.color[1], s.color[2], 255] })));
    }
    let r = r.as_ref().ok_or("A clip has no file")?;
    let (w, h) = (s.width.max(2) as usize, s.height.max(2) as usize);
    let mut a: Vec<String> = vec!["-hide_banner".into(), "-loglevel".into(), "error".into()];
    let still = s.kind == "image";
    // as many frames as the slowest part needs, never more than the file has
    let fps = if s.kind == "replay" { r.fps } else { r.fps.min(plan.fps as f64 / s.speed.clamp(0.02, 1.0)) };
    let begin = ((from - r.start) / r.speed).max(0.0);
    // start on a frame of the grid, so frame numbers can be counted
    let begin = (begin * fps + 0.001).floor() / fps.max(0.001);
    let scale = format!("scale={w}:{h}:flags=bicubic{}", if r.tall { ":in_color_matrix=bt709" } else { "" });
    if still {
        a.extend(["-i".into(), r.file.display().to_string(), "-frames:v".into(), "1".into(), "-vf".into(), format!("format=rgba,premultiply=inplace=1,scale={w}:{h}:flags=bicubic,format=rgba")]);
    } else {
        let len = ((to - from) / r.speed).max(0.0) + 1.0;
        if begin > 0.0 {
            // half a frame early: the wanted frame itself must not be the one the seek drops
            a.extend(["-ss".into(), format!("{:.6}", (begin - 0.25 / fps).max(0.0))]);
        }
        a.extend(["-t".into(), format!("{len:.4}"), "-i".into(), r.file.display().to_string(), "-an".into(), "-vf".into(), format!("fps={fps}:start_time=0,{scale},format=rgba")]);
    }
    a.extend(["-f".into(), "rawvideo".into(), "-".into()]);
    let mut child = media::command(&media::ffmpeg()?).args(&a).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    let mut pipe = child.stdout.take().unwrap();
    let size = w * h * 4;
    if still {
        let mut px = vec![0u8; size];
        let ok = pipe.read_exact(&mut px).is_ok();
        let _ = child.wait();
        return if ok { Ok(Feed::Still(Arc::new(Picture { w, h, px }))) } else { Err(format!("{} cannot be read", util::file_name(&r.file))) };
    }
    let (send, frames) = sync_channel(4);
    std::thread::spawn(move || loop {
        let mut px = vec![0u8; size];
        if pipe.read_exact(&mut px).is_err() || send.send(Arc::new(Picture { w, h, px })).is_err() {
            break;
        }
    });
    Ok(Feed::Video { child, frames, start: r.start + begin * r.speed, speed: r.speed, fps, at: -1, now: None })
}

impl Feed {
    /// The picture at this source time; after the last frame, the last frame.
    fn at(&mut self, t: f64) -> Option<Arc<Picture>> {
        match self {
            Feed::Still(p) => Some(p.clone()),
            Feed::Video { frames, start, speed, fps, at, now, .. } => {
                let want = (((t - *start) / *speed * *fps) + 0.01).floor().max(0.0) as i64;
                while *at < want {
                    match frames.recv() {
                        Ok(p) => {
                            *now = Some(p);
                            *at += 1;
                        }
                        Err(_) => break,
                    }
                }
                now.clone()
            }
        }
    }
}

fn span(t: &Track) -> (f64, f64) {
    let (mut a, mut b) = (f64::MAX, f64::MIN);
    for n in [0, t.count - 1].into_iter().chain(if t.rows.len() > ROW { 0..t.count } else { 0..0 }) {
        let x = t.row(n).1;
        (a, b) = (a.min(x), b.max(x));
    }
    (a, b)
}

fn pictures(plan: &Plan, ready: &[Option<Ready>], seconds: f64, wav: Option<&PathBuf>, out: &Path) -> Res<()> {
    let (w, h) = (plan.width, plan.height);
    let tracks = tracks(plan)?;
    let mut feeds: Vec<Option<Feed>> = tracks.iter().map(|_| None).collect();

    let codec = if plan.codec.is_empty() { "h264" } else { &plan.codec };
    let kbps = (plan.max_mb > 0.0).then(|| ((plan.max_mb * 8000.0 * 0.92 / seconds.max(0.5)) - if wav.is_some() { 192.0 } else { 0.0 }).max(150.0) as u32);
    let encoder = media::encode_args(codec, plan.quality, plan.fps * 2, false, kbps);
    let mut a: Vec<String> = media::before_input(&encoder);
    a.extend(["-hide_banner", "-loglevel", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{w}x{h}"), "-framerate", &plan.fps.to_string(), "-i", "-"].map(String::from));
    if let Some(wav) = wav {
        a.extend(["-i".into(), wav.display().to_string()]);
    }
    a.extend(["-vf".into(), format!("scale=out_color_matrix=bt709:out_range=tv,setparams=range=tv:color_primaries=bt709:color_trc=bt709:colorspace=bt709{}", media::last_filter(&encoder))]);
    a.extend(encoder.split_whitespace().map(String::from));
    a.extend("-colorspace bt709 -color_primaries bt709 -color_trc bt709 -color_range tv".split(' ').map(String::from));
    if wav.is_some() {
        a.extend(["-c:a".into(), "aac".into(), "-b:a".into(), if kbps.is_some() { "160k" } else { "320k" }.into(), "-shortest".into()]);
    }
    a.extend(["-movflags".into(), "+faststart".into(), out.display().to_string()]);
    let mut child = media::command(&media::ffmpeg()?).args(&a).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    let mut pipe = child.stdin.take().unwrap();
    let mut err = child.stderr.take().unwrap();
    let words = std::thread::spawn(move || { let mut s = String::new(); let _ = err.read_to_string(&mut s); s });
    let (send, recv) = sync_channel::<Arc<Picture>>(4);
    let writer = std::thread::spawn(move || {
        for p in recv {
            if pipe.write_all(&p.px).is_err() {
                return false;
            }
        }
        true
    });

    let began = Instant::now();
    let mut told = Instant::now();
    let mut problem = None;
    for n in 0..plan.frames {
        if STOP.load(Ordering::SeqCst) {
            problem = Some("Stopped".to_string());
            break;
        }
        // open what comes up in the next half second, close what is over
        for (i, t) in tracks.iter().enumerate() {
            if feeds[i].is_none() && n + (plan.fps as usize / 2) >= t.first && n < t.first + t.count {
                let (from, to) = span(t);
                match open_feed(plan, &plan.sources[t.source], &ready[t.source], from, to) {
                    Ok(f) => feeds[i] = Some(f),
                    Err(e) => problem = Some(e),
                }
            } else if n >= t.first + t.count && feeds[i].is_some() {
                feeds[i] = None;
            }
        }
        if problem.is_some() {
            break;
        }
        let mut layers: Vec<(Arc<Picture>, [f32; ROW])> = vec![];
        for (i, t) in tracks.iter().enumerate() {
            if n < t.first || n >= t.first + t.count {
                continue;
            }
            let (row, at) = t.row(n - t.first);
            if let Some(p) = feeds[i].as_mut().and_then(|f| f.at(at)) {
                layers.push((p, row));
            }
        }
        let frame = compose(w, h, &layers);
        if send.send(frame).is_err() {
            problem = Some(String::new());
            break;
        }
        if told.elapsed().as_millis() > 250 {
            told = Instant::now();
            let speed = (n + 1) as f64 / began.elapsed().as_secs_f64();
            tell("running", "picture", (n + 1) as f64 / plan.frames as f64, json!({ "frame": n + 1, "frames": plan.frames, "fps": speed, "secondsLeft": (plan.frames - n) as f64 / speed }));
        }
    }
    drop(send);
    drop(feeds);
    let wrote = writer.join().unwrap_or(false);
    if matches!(&problem, Some(p) if !p.is_empty()) {
        let _ = child.kill();
    }
    let ok = child.wait().map(|s| s.success()).unwrap_or(false);
    let said = words.join().unwrap_or_default();
    match problem {
        Some(p) if !p.is_empty() => Err(p),
        _ if ok && wrote => Ok(()),
        _ => Err(said.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("The encoder stopped").trim().into()),
    }
}

fn plain_color(r: &[f32; ROW]) -> bool {
    const SAME: [f32; 12] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
    r[COLOR..COLOR + 12].iter().zip(SAME).all(|(a, b)| (a - b).abs() < 1e-4)
}

/// Puts the layers of one frame on top of each other on black.
pub fn compose(w: usize, h: usize, layers: &[(Arc<Picture>, [f32; ROW])]) -> Arc<Picture> {
    // only one picture that already is the frame: nothing to compute
    if let [(p, r)] = layers {
        let straight = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0].iter().zip(&r[UV..UV + 6]).all(|(a, b)| (a - b).abs() < 1e-5);
        if p.w == w && p.h == h && straight && r[OPACITY] > 0.9995 && plain_color(r) && r[SPLIT..].iter().all(|v| v.abs() < 1e-5) && p.px[3] == 255 {
            return p.clone();
        }
    }
    let mut px = vec![0u8; w * h * 4];
    px.par_chunks_mut(w * 4).enumerate().for_each(|(y, out)| {
        let mut line = vec![0f32; w * 3];
        for (p, r) in layers {
            draw_row(&mut line, w, h, y, p, r);
        }
        for (o, c) in out.chunks_exact_mut(4).zip(line.chunks_exact(3)) {
            o[0] = (c[0] * 255.0 + 0.5) as u8;
            o[1] = (c[1] * 255.0 + 0.5) as u8;
            o[2] = (c[2] * 255.0 + 0.5) as u8;
            o[3] = 255;
        }
    });
    Arc::new(Picture { w, h, px })
}

const TAPS: usize = 24;

#[inline(always)]
fn sample(p: &Picture, u: f32, v: f32) -> [f32; 4] {
    let x = (u * p.w as f32 - 0.5).clamp(0.0, p.w as f32 - 1.0);
    let y = (v * p.h as f32 - 0.5).clamp(0.0, p.h as f32 - 1.0);
    let (x0, y0) = (x as usize, y as usize);
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let (x1, y1) = ((x0 + 1).min(p.w - 1), (y0 + 1).min(p.h - 1));
    let at = |x: usize, y: usize| -> &[u8] { let i = (y * p.w + x) * 4; &p.px[i..i + 4] };
    let (a, b, c, d) = (at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1));
    let (wa, wb, wc, wd) = ((1.0 - fx) * (1.0 - fy), fx * (1.0 - fy), (1.0 - fx) * fy, fx * fy);
    let mut o = [0.0; 4];
    for k in 0..4 {
        o[k] = (a[k] as f32 * wa + b[k] as f32 * wb + c[k] as f32 * wc + d[k] as f32 * wd) * (1.0 / 255.0);
    }
    o
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How much of a layer the transition shows at this place of the frame (same formulas as the page's shader).
fn mask(kind: i32, p: f32, x: f32, y: f32, aspect: f32) -> f32 {
    const SOFT: f32 = 0.02;
    let edge = |d: f32| smooth(-SOFT, SOFT, d);
    let q = p * (1.0 + 2.0 * SOFT) - SOFT;
    match kind {
        1 => edge(q - x),
        2 => edge(q - (1.0 - x)),
        3 => edge(q - y),
        4 => edge(q - (1.0 - y)),
        5 => {
            let (dx, dy) = ((x - 0.5) * aspect, y - 0.5);
            let far = (aspect * aspect * 0.25 + 0.25f32).sqrt();
            edge(q - (dx * dx + dy * dy).sqrt() / far)
        }
        6 => edge(q - (x + y) * 0.5),
        7 => {
            let s = (x * 12.0).fract();
            edge(q - s)
        }
        _ => 1.0,
    }
}

fn draw_row(line: &mut [f32], w: usize, h: usize, y: usize, p: &Picture, r: &[f32; ROW]) {
    let opacity = r[OPACITY];
    if opacity <= 0.0005 {
        return;
    }
    let (wf, hf) = (w as f32, h as f32);
    let py = (y as f32 + 0.5) / hf;
    let [a, b, c, d, e, f] = [r[UV], r[UV + 1], r[UV + 2], r[UV + 3], r[UV + 4], r[UV + 5]];
    // how far one output pixel reaches in the source, for smooth edges
    let du = (a.abs() / wf + b.abs() / hf).max(1e-6);
    let dv = (d.abs() / wf + e.abs() / hf).max(1e-6);
    let m: &[f32] = &r[COLOR..COLOR + 12];
    let plain = plain_color(r);
    let (split, blur, cells, vignette, kind, at, blend) = (r[SPLIT], r[BLUR], r[PIXELATE], r[VIGNETTE], r[MASK] as i32, r[MASK_AT], r[BLEND] as i32);
    let aspect = p.w as f32 / p.h as f32;
    for x in 0..w {
        let px = (x as f32 + 0.5) / wf;
        let (mut u, mut v) = (a * px + b * py + c, d * px + e * py + f);
        let cover = ((u.min(1.0 - u) / du + 0.5).clamp(0.0, 1.0)) * ((v.min(1.0 - v) / dv + 0.5).clamp(0.0, 1.0));
        if cover <= 0.0 {
            continue;
        }
        let mut alpha = opacity * cover;
        if kind != 0 {
            alpha *= mask(kind, at, px, py, wf / hf);
            if alpha <= 0.0 {
                continue;
            }
        }
        let (u0, v0) = (u, v);
        if cells > 0.5 {
            let rows = cells / aspect;
            u = ((u * cells).floor() + 0.5) / cells;
            v = ((v * rows).floor() + 0.5) / rows;
        }
        let mut s = if blur > 0.0005 {
            let mut sum = [0.0f32; 4];
            for i in 0..TAPS {
                let rad = blur * ((i as f32 + 0.5) / TAPS as f32).sqrt();
                let (sin, cos) = (i as f32 * 2.399_963).sin_cos();
                let q = sample(p, u + rad * cos / aspect, v + rad * sin);
                for k in 0..4 {
                    sum[k] += q[k];
                }
            }
            sum.map(|x| x / TAPS as f32)
        } else {
            sample(p, u, v)
        };
        if split.abs() > 0.00005 {
            s[0] = sample(p, u + split, v)[0];
            s[2] = sample(p, u - split, v)[2];
        }
        let mut col = if plain { [s[0], s[1], s[2]] } else {
            let q = |o: usize| (m[o] * s[0] + m[o + 1] * s[1] + m[o + 2] * s[2] + m[o + 3] * s[3]).clamp(0.0, s[3]);
            [q(0), q(4), q(8)]
        };
        if vignette > 0.0005 {
            let (dx, dy) = (u0 - 0.5, v0 - 0.5);
            let k = 1.0 - vignette * smooth(0.35, 1.0, (dx * dx + dy * dy).sqrt() / 0.707_106_8);
            col = col.map(|x| x * k);
        }
        let sa = s[3] * alpha;
        let o = &mut line[x * 3..x * 3 + 3];
        for k in 0..3 {
            let c = col[k] * alpha;
            o[k] = match blend {
                1 => (o[k] + c).min(1.0),
                2 => 1.0 - (1.0 - o[k]) * (1.0 - c),
                3 => o[k] * (c + 1.0 - sa),
                _ => c + o[k] * (1.0 - sa),
            };
        }
    }
}

// ---------------------------------------------------------------- one frame as a picture

/// Frame `at` of a plan as a PNG (a data address): the page's snapshot button and the comparison test.
pub fn frame(args: Value) -> Res<Value> {
    let at = args.get("at").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let plan: Plan = serde_json::from_value(args).map_err(|e| e.to_string())?;
    let ready = ready_sources(&plan)?;
    let mut layers = vec![];
    for t in tracks(&plan)?.iter().filter(|t| at >= t.first && at < t.first + t.count) {
        let (row, time) = t.row(at - t.first);
        let mut feed = open_feed(&plan, &plan.sources[t.source], &ready[t.source], time, time)?;
        if let Some(p) = feed.at(time) {
            layers.push((p, row));
        }
    }
    let p = compose(plan.width, plan.height, &layers);
    let mut child = media::command(&media::ffmpeg()?)
        .args(["-hide_banner", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{}x{}", p.w, p.h), "-i", "-", "-frames:v", "1", "-pix_fmt", "rgb24", "-c:v", "png", "-f", "image2pipe", "-"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    let mut pipe = child.stdin.take().unwrap();
    let writer = std::thread::spawn(move || { let _ = pipe.write_all(&p.px); });
    let mut png = vec![];
    child.stdout.take().unwrap().read_to_end(&mut png).map_err(|e| e.to_string())?;
    let _ = writer.join();
    let _ = child.wait();
    if let (Some(out), false) = (Some(&plan.out), plan.out.is_empty()) {
        util::write_atomic(Path::new(out), &png)?;
        return Ok(json!(out));
    }
    Ok(json!(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png))))
}

// ---------------------------------------------------------------- sound

const RATE: usize = 48_000;

fn decode_sound(file: &Path, from: f64, len: f64, tempo: f64) -> Res<Vec<f32>> {
    let mut a: Vec<String> = ["-hide_banner", "-loglevel", "error", "-ss", &format!("{from:.6}"), "-t", &format!("{len:.6}"), "-i"].map(String::from).into();
    a.extend([file.display().to_string(), "-vn".into()]);
    if (tempo - 1.0).abs() > 1e-4 {
        // atempo takes 0.5 to 100 at a time
        let (mut t, mut chain) = (tempo, vec![]);
        while t < 0.5 {
            chain.push("atempo=0.5".to_string());
            t /= 0.5;
        }
        chain.push(format!("atempo={t:.6}"));
        a.extend(["-af".into(), chain.join(",")]);
    }
    a.extend(["-ac", "2", "-ar", "48000", "-f", "f32le", "-"].map(String::from));
    let mut child = media::command(&media::ffmpeg()?).args(&a).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    let mut raw = vec![];
    child.stdout.take().unwrap().read_to_end(&mut raw).map_err(|e| e.to_string())?;
    let _ = child.wait();
    Ok(raw.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect())
}

fn along(points: &[[f64; 2]], t: f64) -> f64 {
    match points.iter().position(|p| p[0] >= t) {
        None => points.last().map(|p| p[1]).unwrap_or(0.0),
        Some(0) => points[0][1],
        Some(i) => {
            let (a, b) = (points[i - 1], points[i]);
            a[1] + (b[1] - a[1]) * ((t - a[0]) / (b[0] - a[0]).max(1e-9))
        }
    }
}

fn mix(plan: &Plan, ready: &[Option<Ready>], seconds: f64, out: &Path) -> Res<()> {
    let total = (seconds * RATE as f64).round() as usize;
    let mut bus = vec![0f32; total * 2];
    for (n, s) in plan.sounds.iter().enumerate() {
        if STOP.load(Ordering::SeqCst) {
            return Err("Stopped".into());
        }
        tell("running", "sound", n as f64 / plan.sounds.len() as f64, json!({}));
        let Some(r) = ready.get(s.source).and_then(|r| r.as_ref()) else { continue };
        if !r.audio || s.gain.iter().all(|g| g[1] <= 0.0) {
            continue;
        }
        let count = (s.dur * RATE as f64).round() as usize;
        let pcm = if s.warp.is_empty() {
            decode_sound(&r.file, ((s.from - r.start) / r.speed).max(0.0), s.dur * s.speed / r.speed + 0.05, s.speed / r.speed)?
        } else {
            // a speed ramp: the sound follows it, higher when faster, like a tape
            let (lo, hi) = s.warp.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[1]), b.max(p[1])));
            let src = decode_sound(&r.file, ((lo - r.start) / r.speed).max(0.0), (hi - lo) / r.speed + 0.1, 1.0)?;
            let have = src.len() / 2;
            let mut o = Vec::with_capacity(count * 2);
            let mut seg = 0;
            for i in 0..count {
                let t = i as f64 / RATE as f64;
                while seg + 2 < s.warp.len() && s.warp[seg + 1][0] <= t {
                    seg += 1;
                }
                let x = (along(&s.warp[seg..(seg + 2).min(s.warp.len())], t) - lo) / r.speed * RATE as f64;
                let (k, f) = (x.max(0.0) as usize, x.max(0.0).fract() as f32);
                for ch in 0..2 {
                    let g = |k: usize| if k < have { src[k * 2 + ch] } else { 0.0 };
                    o.push(g(k) * (1.0 - f) + g(k + 1) * f);
                }
            }
            o
        };
        let first = (s.at * RATE as f64).round() as usize;
        let mut seg = 0;
        for i in 0..count.min(pcm.len() / 2) {
            let at = first + i;
            if at >= total {
                break;
            }
            let t = i as f32 / RATE as f32;
            while seg + 1 < s.gain.len() && s.gain[seg + 1][0] <= t {
                seg += 1;
            }
            let g = match (s.gain.get(seg), s.gain.get(seg + 1)) {
                (Some(a), Some(b)) if t >= a[0] => a[1] + (b[1] - a[1]) * ((t - a[0]) / (b[0] - a[0]).max(1e-6)),
                (Some(a), _) => a[1],
                _ => 1.0,
            };
            bus[at * 2] += pcm[i * 2] * g;
            bus[at * 2 + 1] += pcm[i * 2 + 1] * g;
        }
    }
    // loud moments are bent instead of cut off
    let mut wav: Vec<u8> = Vec::with_capacity(44 + bus.len() * 2);
    let bytes = (bus.len() * 2) as u32;
    wav.extend(b"RIFF");
    wav.extend((36 + bytes).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    wav.extend((RATE as u32).to_le_bytes());
    wav.extend((RATE as u32 * 4).to_le_bytes());
    wav.extend(b"\x04\0\x10\0data");
    wav.extend(bytes.to_le_bytes());
    for x in bus {
        let y = x.abs();
        let soft = if y <= 0.85 { y } else { 0.85 + 0.15 * ((y - 0.85) / 0.15).tanh() };
        wav.extend(((soft * x.signum() * 32767.0) as i16).to_le_bytes());
    }
    std::fs::write(out, wav).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row() -> [f32; ROW] {
        let mut r = [0.0; ROW];
        (r[1], r[5], r[OPACITY], r[8], r[13], r[18]) = (1.0, 1.0, 1.0, 1.0, 1.0, 1.0);
        r
    }

    fn flat(w: usize, h: usize, c: [u8; 4]) -> Arc<Picture> {
        Arc::new(Picture { w, h, px: c.repeat(w * h) })
    }

    #[test]
    fn a_plain_layer_is_the_frame_itself() {
        let p = flat(8, 4, [10, 20, 30, 255]);
        assert!(Arc::ptr_eq(&compose(8, 4, &[(p.clone(), row())]), &p));
        // the long way gives the same picture
        let mut r = row();
        r[OPACITY] = 0.999;
        let q = compose(8, 4, &[(p.clone(), r)]);
        assert!(q.px.iter().zip(&p.px).all(|(a, b)| a.abs_diff(*b) <= 1));
    }

    #[test]
    fn a_crossfade_is_half_of_both() {
        let mut r = row();
        r[OPACITY] = 0.5;
        let q = compose(4, 4, &[(flat(4, 4, [200, 0, 0, 255]), row()), (flat(4, 4, [0, 100, 0, 255]), r)]);
        assert_eq!(&q.px[..3], &[100, 50, 0]);
    }

    #[test]
    fn a_wipe_covers_from_the_left() {
        let mut r = row();
        (r[MASK], r[MASK_AT]) = (1.0, 0.5);
        let q = compose(100, 2, &[(flat(4, 4, [255, 255, 255, 255]), r)]);
        assert_eq!((q.px[10 * 4], q.px[90 * 4]), (255, 0));
    }

    #[test]
    fn follows_a_ramp() {
        let w = [[0.0, 10.0], [1.0, 12.0], [2.0, 12.5]];
        assert!((along(&w, 0.5) - 11.0).abs() < 1e-9 && (along(&w, 1.5) - 12.25).abs() < 1e-9 && (along(&w, 9.0) - 12.5).abs() < 1e-9);
    }
}
