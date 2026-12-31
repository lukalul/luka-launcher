//! Makes the finished video. The page works out what every frame looks like (the same numbers its preview draws with)
//! and sends that as a plan; this side has the recordings encoded at full quality, mixes the sound, puts the pictures
//! together row by row on all processor threads, and hands them to the encoder. ffmpeg only decodes and encodes, so the
//! result does not depend on its filters and matches the preview.

use super::{media, queue};
use crate::util::{self, Res};
use base64::Engine;
use pictures::{compose, Picture, ROW};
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

const T: usize = 0; // source time in seconds, the first number of a row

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
    /// frames from one row to the next (more than one at very high frame rates), the last row is the last frame's
    #[serde(default)]
    every: usize,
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
                let _ = std::fs::remove_file(slow_file(&part));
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

fn slow_file(part: &Path) -> PathBuf {
    part.with_extension("slow.mp4")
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
    /// the picture's size when it is known to have the video's own colours (BT.709, one colour value for four pixels)
    own: Option<(u32, u32)>,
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
        let (file, start, speed, fps, own) = if plan.draft {
            (super::cache().join(format!("{}.mp4", super::proxy_key(&key, &p.look))), 0.0, 1.0, 60.0, None)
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
                    encoder: media::game_args("h264", 14, gop(plan.fps), false), look,
                }));
                jobs.push((id, (end - start) / p.speed));
            }
            (file, start, p.speed, plan.fps as f64, Some((w, h)))
        };
        for i in p.of {
            out[i] = Some(Ready { file: file.clone(), start, speed, audio: true, fps, tall: true, own });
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
                out[i] = Some(Ready { file: s.path.clone().into(), start: 0.0, speed: 1.0, audio: p.audio, fps: if p.fps > 0.5 { p.fps } else { 30.0 }, tall: p.height >= 720, own: None });
            }
            "image" => out[i] = Some(Ready { file: s.path.clone().into(), start: 0.0, speed: 1.0, audio: false, fps: 0.0, tall: false, own: None }),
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
    let sound = !plan.sounds.is_empty();
    // the first pictures are decoded while the sound is mixed
    let r = std::thread::scope(|s| {
        let mixed = s.spawn(|| if sound { mix(plan, &ready, seconds, &wav) } else { Ok(()) });
        let reel = Reel::new(plan, &ready).and_then(|mut r| { r.open(0)?; Ok(r) });
        mixed.join().unwrap_or_else(|_| Err("The sound could not be mixed".into()))?;
        pictures(plan, reel?, seconds, sound.then_some(&wav), &part_file(&out))
    });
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
    /// frames from one row to the next; the last row is always the last frame's
    every: usize,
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
            let k = n / self.every;
            r.copy_from_slice(&self.rows[k * ROW..(k + 1) * ROW]);
            let mut t = r[T] as f64;
            if n > k * self.every {
                let next = ((k + 1) * self.every).min(self.count - 1);
                t += (self.rows[(k + 1) * ROW + T] as f64 - t) * (n - k * self.every) as f64 / (next - k * self.every) as f64;
            }
            (r, t)
        }
    }
}

fn tracks(plan: &Plan) -> Res<Vec<Track>> {
    plan.layers.iter().map(|l| {
        let raw = base64::engine::general_purpose::STANDARD.decode(&l.rows).map_err(|e| e.to_string())?;
        let rows: Vec<f32> = raw.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        let every = l.every.max(1);
        if l.source >= plan.sources.len() || l.count == 0 || (rows.len() != ROW && rows.len() != ROW * ((l.count - 1).div_ceil(every) + 1)) {
            return Err("The export plan has a damaged layer".into());
        }
        Ok(Track { first: l.first, count: l.count, rows, every, step: l.step, source: l.source })
    }).collect()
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
        return Ok(Feed::Still(Arc::new(Picture::new(1, 1, vec![s.color[0], s.color[1], s.color[2], 255]))));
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
    let same = r.own == Some((w as u32, h as u32));
    let scale = if same { String::new() } else { format!(",scale={w}:{h}:flags=bicubic{}:out_color_matrix=bt709:out_range=tv", if r.tall { ":in_color_matrix=bt709" } else { "" }) };
    if still {
        a.extend(["-i".into(), r.file.display().to_string(), "-frames:v".into(), "1".into(), "-vf".into(), format!("format=rgba,premultiply=inplace=1,scale={w}:{h}:flags=bicubic,format=rgba")]);
    } else {
        let len = ((to - from) / r.speed).max(0.0) + 1.0;
        if begin > 0.0 {
            // half a frame early: the wanted frame itself must not be the one the seek drops
            a.extend(["-ss".into(), format!("{:.6}", (begin - 0.25 / fps).max(0.0))]);
        }
        a.extend(["-t".into(), format!("{len:.4}"), "-i".into(), r.file.display().to_string(), "-an".into(), "-vf".into(), format!("fps={fps}:start_time=0{scale},format=yuv420p")]);
    }
    a.extend(["-f".into(), "rawvideo".into(), "-".into()]);
    let mut child = media::command(&media::ffmpeg()?).args(&a).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    let mut pipe = child.stdout.take().unwrap();
    if still {
        let mut px = vec![0u8; w * h * 4];
        let ok = pipe.read_exact(&mut px).is_ok();
        let _ = child.wait();
        return if ok { Ok(Feed::Still(Arc::new(Picture::new(w, h, px)))) } else { Err(format!("{} cannot be read", util::file_name(&r.file))) };
    }
    let (send, frames) = sync_channel(4);
    std::thread::spawn(move || loop {
        let mut px = vec![0u8; pictures::size(w, h)];
        if pipe.read_exact(&mut px).is_err() || send.send(Arc::new(Picture::of_video(w, h, px))).is_err() {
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
    let ends = [t.row(0).1, t.row(t.count - 1).1];
    let between = t.rows.chunks_exact(ROW).filter(|_| t.rows.len() > ROW).map(|r| r[T] as f64);
    ends.into_iter().chain(between).fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)))
}

/// How far ahead clips are opened, in seconds of video, and how many at once: a decoder takes up to a second to start,
/// and the pictures before it are done sooner than that.
const AHEAD: usize = 6;
const OPEN: usize = 8;

/// Every layer with its decoder while it is needed.
struct Reel<'a> {
    plan: &'a Plan,
    ready: &'a [Option<Ready>],
    tracks: Vec<Track>,
    feeds: Vec<Option<Feed>>,
}

impl<'a> Reel<'a> {
    fn new(plan: &'a Plan, ready: &'a [Option<Ready>]) -> Res<Reel<'a>> {
        let tracks = tracks(plan)?;
        let feeds = tracks.iter().map(|_| None).collect();
        Ok(Reel { plan, ready, tracks, feeds })
    }

    /// Opens what frame n needs and what comes next, and closes what is over.
    fn open(&mut self, n: usize) -> Res<()> {
        for (t, f) in self.tracks.iter().zip(&mut self.feeds) {
            if f.is_some() && n >= t.first + t.count {
                *f = None;
            }
        }
        let mut open = self.feeds.iter().flatten().count();
        let mut wanted: Vec<usize> = (0..self.tracks.len()).filter(|&i| {
            let t = &self.tracks[i];
            self.feeds[i].is_none() && t.count > 0 && n < t.first + t.count && n + self.plan.fps as usize * AHEAD >= t.first
        }).collect();
        wanted.sort_by_key(|&i| self.tracks[i].first);
        for i in wanted {
            let t = &self.tracks[i];
            if t.first > n && open >= OPEN {
                break;
            }
            let (from, to) = span(t);
            self.feeds[i] = Some(open_feed(self.plan, &self.plan.sources[t.source], &self.ready[t.source], from, to)?);
            open += 1;
        }
        Ok(())
    }

    /// The layers of frame n, bottom first.
    fn layers(&mut self, n: usize) -> Vec<(Arc<Picture>, [f32; ROW])> {
        self.tracks.iter().zip(&mut self.feeds).filter(|(t, _)| n >= t.first && n < t.first + t.count).filter_map(|(t, f)| {
            let (row, at) = t.row(n - t.first);
            f.as_mut()?.at(at).map(|p| (p, row))
        }).collect()
    }
}

/// Two seconds from one whole picture to the next, less at high frame rates: a jump into the file decodes all between.
fn gop(fps: u32) -> u32 {
    fps.saturating_mul(2).min(600)
}

/// The frame rate the encoder is told. A format's levels end at so many pixels a second (H.264 at 5.2, about 250 frames
/// a second in 1080p; HEVC and AV1 about 500) and graphics cards refuse more. Above it the same frames are encoded as a
/// slower video, and its times are set right afterwards.
fn encoder_rate(codec: &str, w: usize, h: usize, fps: u32) -> u32 {
    let most = if codec == "h264" { 2.0e6 / (w.div_ceil(16) * h.div_ceil(16)) as f64 } else { 1.0e9 / (w * h) as f64 };
    if fps <= 120 { fps } else { fps.min((most as u32).max(60)) }
}

fn pictures(plan: &Plan, mut reel: Reel, seconds: f64, wav: Option<&PathBuf>, out: &Path) -> Res<()> {
    let (w, h) = (plan.width, plan.height);

    let codec = if plan.codec.is_empty() { "h264" } else { &plan.codec };
    let kbps = (plan.max_mb > 0.0).then(|| ((plan.max_mb * 8000.0 * 0.92 / seconds.max(0.5)) - if wav.is_some() { 192.0 } else { 0.0 }).max(150.0) as u32);
    let rate = encoder_rate(codec, w, h, plan.fps);
    let slow = (rate < plan.fps).then(|| slow_file(out));
    let encoder = media::encode_args(codec, plan.quality, gop(plan.fps), false, kbps.map(|k| (k as f64 * rate as f64 / plan.fps as f64).ceil() as u32));
    let mut a: Vec<String> = media::before_input(&encoder);
    a.extend(["-hide_banner", "-loglevel", "error", "-y", "-f", "rawvideo", "-pix_fmt", "yuv420p", "-color_range", "tv", "-colorspace", "bt709", "-s", &format!("{w}x{h}"), "-framerate", &rate.to_string(), "-i", "-"].map(String::from));
    // the sound is as long as the pictures; cutting to the shorter one would drop pictures at the end
    let sound = |a: &mut Vec<String>| if wav.is_some() {
        a.extend(["-c:a", "aac", "-b:a", if kbps.is_some() { "160k" } else { "320k" }].map(String::from));
    };
    if let (Some(wav), None) = (wav, &slow) {
        a.extend(["-i".into(), wav.display().to_string()]);
    }
    a.extend(["-vf".into(), format!("setparams=range=tv:color_primaries=bt709:color_trc=bt709:colorspace=bt709{}", media::last_filter(&encoder))]);
    a.extend(encoder.split_whitespace().map(String::from));
    a.extend("-colorspace bt709 -color_primaries bt709 -color_trc bt709 -color_range tv".split(' ').map(String::from));
    match &slow {
        // times fine enough that every picture still has its own after they are brought closer together
        Some(f) => a.extend(["-video_track_timescale".into(), plan.fps.to_string(), f.display().to_string()]),
        None => {
            sound(&mut a);
            a.extend(["-movflags".into(), "+faststart".into(), out.display().to_string()]);
        }
    }
    let mut child = media::command(&media::ffmpeg()?).args(&a).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    let mut pipe = child.stdin.take().unwrap();
    let mut err = child.stderr.take().unwrap();
    let words = std::thread::spawn(move || { let mut s = String::new(); let _ = err.read_to_string(&mut s); s });
    let (send, recv) = sync_channel::<Arc<Picture>>(4);
    let writer = std::thread::spawn(move || {
        for p in recv {
            if pipe.write_all(&p.encoder()).is_err() {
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
        if let Err(e) = reel.open(n) {
            problem = Some(e);
            break;
        }
        let layers = reel.layers(n);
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
    drop(reel);
    let wrote = writer.join().unwrap_or(false);
    if matches!(&problem, Some(p) if !p.is_empty()) {
        let _ = child.kill();
    }
    let ok = child.wait().map(|s| s.success()).unwrap_or(false);
    let said = words.join().unwrap_or_default();
    match problem {
        Some(p) if !p.is_empty() => Err(p),
        _ if ok && wrote => {
            let Some(f) = slow else { return Ok(()) };
            // the same encoded pictures with their real times, and the sound
            let mut a: Vec<String> = ["-hide_banner", "-loglevel", "error", "-y", "-i", &f.display().to_string()].map(String::from).into();
            if let Some(wav) = wav {
                a.extend(["-i".into(), wav.display().to_string()]);
            }
            // every time is a whole number of pictures again: 0, 1, 2, …
            let times = format!("setts=pts=round(PTS*{rate}/{0}):dts=round(DTS*{rate}/{0}):duration=1", plan.fps);
            a.extend(["-c:v", "copy", "-bsf:v", &times, "-video_track_timescale", &plan.fps.to_string()].map(String::from));
            if codec == "hevc" {
                a.extend(["-tag:v".into(), "hvc1".into()]);
            }
            sound(&mut a);
            a.extend(["-movflags".into(), "+faststart".into(), out.display().to_string()]);
            let done = media::command(&media::ffmpeg()?).args(&a).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).output().map_err(|e| e.to_string())?;
            let _ = std::fs::remove_file(&f);
            if done.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&done.stderr).lines().last().unwrap_or("The frame rate could not be set").into()) }
        }
        _ => Err(said.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("The encoder stopped").trim().into()),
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
    let (w, h) = (p.w, p.h);
    let mut child = media::command(&media::ffmpeg()?)
        .args(["-hide_banner", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{w}x{h}"), "-i", "-", "-frames:v", "1", "-pix_fmt", "rgb24", "-c:v", "png", "-f", "image2pipe", "-"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    let mut pipe = child.stdin.take().unwrap();
    let writer = std::thread::spawn(move || { let _ = pipe.write_all(p.rgba()); });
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

    #[test]
    fn follows_a_ramp() {
        let w = [[0.0, 10.0], [1.0, 12.0], [2.0, 12.5]];
        assert!((along(&w, 0.5) - 11.0).abs() < 1e-9 && (along(&w, 1.5) - 12.25).abs() < 1e-9 && (along(&w, 9.0) - 12.5).abs() < 1e-9);
    }

    #[test]
    fn high_rates_are_encoded_slower() {
        assert_eq!(encoder_rate("h264", 1920, 1080, 60), 60);
        assert_eq!(encoder_rate("h264", 1920, 1080, 240), 240);
        assert_eq!(encoder_rate("h264", 3840, 2160, 120), 120);
        assert!(encoder_rate("h264", 1920, 1080, 1000) < 260 && encoder_rate("hevc", 1920, 1080, 1000) < 500);
        assert_eq!(gop(1_000_000), 600);
    }

    #[test]
    fn time_between_rows_is_filled_in() {
        // rows for frames 0, 4, 8 and the last one, 9
        let mut rows = vec![0.0; ROW * 4];
        for (k, t) in [1.0, 2.0, 4.0, 5.0].into_iter().enumerate() {
            rows[k * ROW + T] = t;
        }
        let t = Track { first: 0, count: 10, rows, every: 4, step: 0.0, source: 0 };
        let at = |n: usize| t.row(n).1;
        assert_eq!((at(0), at(2), at(4), at(6), at(8), at(9)), (1.0, 1.5, 2.0, 3.0, 4.0, 5.0));
        assert_eq!(span(&t), (1.0, 5.0));
    }
}
