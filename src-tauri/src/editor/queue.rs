//! The background encoder. Everything that takes time goes through here: recordings become videos in a hidden copy of
//! the game (SubFrame's render server), other files get a light preview copy from ffmpeg. The window keeps working.
//!
//! One hidden game runs at a time and stays for the next job, so only the first one waits for the game to start; it
//! closes after a minute and a half without work. Finished files are kept, so nothing is ever encoded twice.

use super::{boxes, media};
use crate::props::Props;
use crate::util::{self, Res};
use crate::versions::GameVersion;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct JobView {
    pub id: u64,
    /// preview, render or convert
    pub kind: &'static str,
    pub title: String,
    /// what the job makes, so the window knows which clip is ready
    pub key: String,
    /// waiting, running, done, error, stopped
    pub state: &'static str,
    pub progress: f64,
    pub message: String,
    pub seconds_left: Option<f64>,
}

/// One stretch of a recording, drawn by the hidden game.
#[derive(Clone, Debug)]
pub struct GameWork {
    pub recording: PathBuf,
    pub mc: String,
    pub start: f64,
    pub end: f64,
    pub speed: f64,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// pictures blended into one (1 = no motion blur)
    pub subframes: u32,
    /// how much of the time between two pictures the blur covers
    pub shutter: f64,
    /// each picture is drawn this many times bigger and shrunk, for smooth edges (1 to 4)
    pub scale: u32,
    pub encoder: String,
    pub look: BTreeMap<String, String>,
}

#[derive(Clone, Debug)]
pub enum Work {
    Game(GameWork),
    Convert { args: Vec<String>, seconds: f64 },
}

struct Job {
    view: JobView,
    work: Work,
    out: PathBuf,
    priority: i32,
    stop: Arc<AtomicBool>,
    started: Option<Instant>,
    /// stopped only to let an export through: it starts over afterwards
    again: bool,
}

#[derive(Default)]
struct Queue {
    jobs: Mutex<Vec<Job>>,
    wake: Condvar,
    next: AtomicU64,
    paused: AtomicBool,
}

fn q() -> &'static Queue {
    static Q: OnceLock<Queue> = OnceLock::new();
    static STARTED: std::sync::Once = std::sync::Once::new();
    let queue = Q.get_or_init(Queue::default);
    STARTED.call_once(|| {
        std::thread::spawn(game_lane);
        std::thread::spawn(convert_lane);
        std::thread::spawn(|| {
            // progress goes to the window four times a second at most, and only when something moved
            let mut last = String::new();
            loop {
                std::thread::sleep(Duration::from_millis(250));
                let now = serde_json::to_string(&list()).unwrap_or_default();
                if now != last {
                    super::emit("jobs", serde_json::json!({ "jobs": list(), "paused": q().paused.load(Ordering::SeqCst) }));
                    last = now;
                }
            }
        });
    });
    queue
}

pub fn list() -> Vec<JobView> {
    q().jobs.lock().unwrap().iter().map(|j| j.view.clone()).collect()
}

pub fn paused() -> bool {
    q().paused.load(Ordering::SeqCst)
}

pub fn pause(on: bool) {
    q().paused.store(on, Ordering::SeqCst);
    q().wake.notify_all();
    super::emit("jobs", serde_json::json!({ "jobs": list(), "paused": on }));
}

/// Adds a job that makes `out`. The same output asked for again is the same job (moved forward when more urgent).
pub fn add(kind: &'static str, title: &str, key: &str, out: &Path, priority: i32, work: Work) -> u64 {
    let queue = q();
    let mut jobs = queue.jobs.lock().unwrap();
    if let Some(j) = jobs.iter_mut().find(|j| j.out == out && matches!(j.view.state, "waiting" | "running")) {
        j.priority = j.priority.max(priority);
        return j.view.id;
    }
    let game = matches!(work, Work::Game(_));
    if priority >= EXPORT && game {
        // a long preview copy in the works would keep the export waiting: it makes way unless it is nearly done
        if let Some(j) = jobs.iter_mut().find(|j| j.view.state == "running" && j.priority < EXPORT && matches!(j.work, Work::Game(_)) && j.view.seconds_left.is_none_or(|s| s > 8.0) && j.view.progress > 0.0) {
            j.again = true;
            j.stop.store(true, Ordering::SeqCst);
        }
    }
    let id = queue.next.fetch_add(1, Ordering::SeqCst) + 1;
    // finished jobs stay visible for a while, not forever
    while jobs.iter().filter(|j| !matches!(j.view.state, "waiting" | "running")).count() > 30 {
        let at = jobs.iter().position(|j| !matches!(j.view.state, "waiting" | "running")).unwrap();
        jobs.remove(at);
    }
    jobs.push(Job {
        view: JobView { id, kind, title: title.into(), key: key.into(), state: "waiting", progress: 0.0, message: String::new(), seconds_left: None },
        work,
        out: out.into(),
        priority,
        stop: Arc::new(AtomicBool::new(false)),
        started: None,
        again: false,
    });
    queue.wake.notify_all();
    id
}

pub fn stop(id: u64) {
    let mut jobs = q().jobs.lock().unwrap();
    if let Some(j) = jobs.iter_mut().find(|j| j.view.id == id) {
        j.stop.store(true, Ordering::SeqCst);
        j.again = false;
        if j.view.state == "waiting" {
            j.view.state = "stopped";
        }
    }
    q().wake.notify_all();
}

pub fn clear_finished() {
    q().jobs.lock().unwrap().retain(|j| matches!(j.view.state, "waiting" | "running"));
}

pub fn get(id: u64) -> Option<JobView> {
    q().jobs.lock().unwrap().iter().find(|j| j.view.id == id).map(|j| j.view.clone())
}

/// Waits for a job; `stop` gives up (and stops the job), `tick` sees its progress.
pub fn wait(id: u64, stop_all: &AtomicBool, tick: &mut dyn FnMut(&JobView)) -> Res<()> {
    loop {
        let v = get(id).ok_or("The job is gone")?;
        match v.state {
            "done" => return Ok(()),
            "error" => return Err(v.message),
            "stopped" => return Err("Stopped".into()),
            _ => tick(&v),
        }
        if stop_all.load(Ordering::SeqCst) {
            stop(id);
            return Err("Stopped".into());
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}

type Taken = (u64, Work, PathBuf, Arc<AtomicBool>);

/// The next job for a lane, or None after `idle` without one.
fn take(game: bool, idle: Duration) -> Option<Taken> {
    let queue = q();
    let until = Instant::now() + idle;
    let mut jobs = queue.jobs.lock().unwrap();
    loop {
        let paused = queue.paused.load(Ordering::SeqCst);
        // the most urgent first, then the oldest
        let pick = jobs.iter().enumerate()
            .filter(|(_, j)| j.view.state == "waiting" && matches!(j.work, Work::Game(_)) == game && (!paused || j.priority >= EXPORT))
            .max_by_key(|(i, j)| (j.priority, std::cmp::Reverse(*i))).map(|(i, _)| i);
        if let Some(i) = pick {
            let j = &mut jobs[i];
            j.view.state = "running";
            j.started = Some(Instant::now());
            return Some((j.view.id, j.work.clone(), j.out.clone(), j.stop.clone()));
        }
        let left = until.checked_duration_since(Instant::now())?;
        jobs = queue.wake.wait_timeout(jobs, left).unwrap().0;
    }
}

/// Priorities: files on the timeline before files that are only in the library; an export before everything.
pub const LIBRARY: i32 = 0;
pub const TIMELINE: i32 = 10;
pub const EXPORT: i32 = 20;

fn update(id: u64, f: impl FnOnce(&mut JobView, Option<Instant>)) {
    if let Some(j) = q().jobs.lock().unwrap().iter_mut().find(|j| j.view.id == id) {
        f(&mut j.view, j.started);
    }
}

fn progress(id: u64, p: f64, message: &str) {
    update(id, |v, _| {
        v.progress = p;
        v.message = message.into();
    });
}

fn finish(id: u64, r: Res<()>, stopped: bool) {
    if let Err(e) = &r {
        util::log(&format!("editor: job {id} {}: {e}", if stopped { "stopped" } else { "failed" }));
    }
    update(id, |v, _| {
        v.seconds_left = None;
        (v.state, v.message) = match r {
            Ok(()) => ("done", String::new()),
            Err(_) if stopped => ("stopped", String::new()),
            Err(e) => ("error", e),
        };
        if v.state == "done" {
            v.progress = 1.0;
        }
    });
    if let Some(v) = get(id) {
        super::emit("job-end", serde_json::to_value(&v).unwrap_or_default());
    }
}

/// Puts a job that made way for an export back in line; false when it was really stopped.
fn wait_again(id: u64) -> bool {
    let mut jobs = q().jobs.lock().unwrap();
    let Some(j) = jobs.iter_mut().find(|j| j.view.id == id && j.again) else { return false };
    j.again = false;
    j.stop = Arc::new(AtomicBool::new(false));
    j.started = None;
    (j.view.state, j.view.progress, j.view.seconds_left) = ("waiting", 0.0, None);
    j.view.message.clear();
    true
}

fn convert_lane() {
    loop {
        let Some((id, Work::Convert { args, seconds }, out, stop)) = take(false, Duration::from_secs(3600)) else { continue };
        let part = part_of(&out);
        let mut all = args;
        all.push(part.display().to_string());
        let began = Instant::now();
        let r = media::run_progress(&all, seconds, &stop, &mut |p| {
            progress(id, p, "");
            left(id, began, 0.0, p);
        }).and_then(|()| util::rename_retry(&part, &out).map_err(|e| e.to_string()));
        if r.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        finish(id, r, stop.load(Ordering::SeqCst));
    }
}

fn left(id: u64, since: Instant, from: f64, p: f64) {
    let spent = since.elapsed().as_secs_f64();
    if p - from > 0.02 && spent > 1.5 {
        update(id, |v, _| v.seconds_left = Some(spent / (p - from) * (1.0 - p)));
    }
}

fn part_of(out: &Path) -> PathBuf {
    let ext = out.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_else(|| "mp4".into());
    out.with_extension(format!("part.{ext}"))
}

/// Where the hidden game writes the picture of a job's first (and only) clip until it is finished (SubFrame's RenderJob).
pub fn growing(out: &Path) -> PathBuf {
    let part = part_of(out);
    part.with_file_name(format!(".{}.parts", util::file_name(&part))).join("clip-000.mp4")
}

// ---------------------------------------------------------------- the hidden game

struct Game {
    mc: String,
    dir: PathBuf,
    child: Child,
    alive: Arc<AtomicBool>,
}

impl Game {
    fn running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// Asks the game to close and gives it a few seconds; then ends it.
    fn close(mut self) {
        let _ = std::fs::write(self.dir.join("quit"), "");
        let until = Instant::now() + Duration::from_secs(8);
        while self.running() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(200));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.alive.store(false, Ordering::SeqCst);
        *CHILD.lock().unwrap() = None;
    }
}

/// The hidden game's process id, so closing the editor does not leave it running.
static CHILD: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Called when the editor closes: the hidden game stops by itself (it also does when the heartbeat stops).
pub fn shutdown() {
    if let Some(dir) = CHILD.lock().unwrap().as_ref() {
        let _ = std::fs::write(dir.join("quit"), "");
    }
}

/// The version the first recording will need: its game starts while the user still looks around.
static WARM: Mutex<Option<String>> = Mutex::new(None);

pub fn warm(mc: String) {
    *WARM.lock().unwrap() = Some(mc);
    q(); // the lanes run from here on
}

/// How long the hidden game waits for more work before it closes.
const REST: Duration = Duration::from_secs(150);

fn game_lane() {
    let mut game: Option<Game> = None;
    let mut used = Instant::now();
    loop {
        let warm = WARM.lock().unwrap().take();
        if warm.is_some() {
            used = Instant::now();
        }
        if let (None, Some(mc)) = (&game, warm) {
            match start_game(&mc) {
                Ok(g) => game = Some(g),
                Err(e) => util::log(&format!("editor: the hidden game was not started early: {e}")),
            }
            used = Instant::now();
        }
        let Some((id, Work::Game(work), out, stop)) = take(true, Duration::from_millis(500)) else {
            if used.elapsed() > REST {
                if let Some(g) = game.take() {
                    util::log("editor: hidden game closed, nothing left to encode");
                    g.close();
                }
            }
            continue;
        };
        let r = run_game_job(&mut game, id, &work, &out, &stop);
        let stopped = stop.load(Ordering::SeqCst);
        if r.is_err() && !stopped {
            // a fresh game for the next job: this one may be the reason
            if let Some(g) = game.take() {
                g.close();
            }
        }
        used = Instant::now();
        if r.is_err() && stopped && wait_again(id) {
            continue;
        }
        finish(id, r, stopped);
    }
}

fn run_game_job(game: &mut Option<Game>, id: u64, w: &GameWork, out: &Path, stop: &AtomicBool) -> Res<()> {
    if game.as_mut().map(|g| g.mc != w.mc || !g.running()).unwrap_or(false) {
        game.take().unwrap().close();
    }
    if game.is_none() {
        progress(id, 0.0, "Starting luka in the background");
        *game = Some(start_game(&w.mc)?);
    }
    let g = game.as_mut().unwrap();
    let state = g.dir.join("server.properties");
    let began = Instant::now();
    while !matches!(Props::load(&state).get_or("state", ""), "idle" | "busy") {
        if stop.load(Ordering::SeqCst) {
            return Err("Stopped".into());
        }
        if !g.running() {
            return Err(format!("luka could not start in the background. {}", last_words(&g.dir)));
        }
        if began.elapsed() > Duration::from_secs(240) {
            return Err(format!("luka took too long to start in the background. {}", last_words(&g.dir)));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let name = format!("{id:06}");
    let part = part_of(out);
    let _ = std::fs::remove_file(&part);
    let status = g.dir.join(format!("{name}.status"));
    let _ = std::fs::remove_file(&status);
    let mut p = Props::default();
    let mut set = |k: &str, v: String| p.set(k, &v);
    set("output", part.display().to_string());
    set("status", status.display().to_string());
    set("fps", w.fps.to_string());
    set("blend", (w.subframes > 1).to_string());
    set("subframes", w.subframes.max(1).to_string());
    set("intensity", format!("{:.3}", w.shutter));
    set("width", w.width.to_string());
    set("height", w.height.to_string());
    set("scale", w.scale.clamp(1, 4).to_string());
    set("encoder.args", w.encoder.clone());
    set("showContainers", "true".into());
    set("clips", "1".into());
    set("clip.0.file", w.recording.display().to_string());
    set("clip.0.start", format!("{:.6}", w.start));
    set("clip.0.end", format!("{:.6}", w.end));
    set("clip.0.speed", format!("{:.6}", w.speed));
    for (k, v) in &w.look {
        set(k, v.clone());
    }
    util::write_atomic(&g.dir.join(format!("{name}.job")), p.to_text("luka editor").as_bytes())?;
    let mut asked = false;
    let mut moved = Instant::now();
    let mut seen = -1.0;
    let mut began = None::<Instant>;
    let result = loop {
        std::thread::sleep(Duration::from_millis(60));
        let s = Props::load(&status);
        let p: f64 = s.get_or("progress", "0").parse().unwrap_or(0.0);
        if p != seen {
            (seen, moved) = (p, Instant::now());
        }
        match s.get_or("state", "") {
            "done" => break Ok(()),
            "error" => break Err(s.get_or("message", "The recording could not be encoded").to_string()),
            "rendering" => {
                if p > 0.0 {
                    let since = *began.get_or_insert_with(Instant::now);
                    left(id, since, 0.0, p);
                }
                progress(id, p, if p > 0.0 { "" } else { "Loading the recording" });
            }
            "joining" => progress(id, 1.0, "Finishing"),
            _ => {}
        }
        if stop.load(Ordering::SeqCst) && !asked {
            asked = true;
            moved = Instant::now();
            let _ = std::fs::write(g.dir.join(format!("{name}.cancel")), "");
            let _ = std::fs::remove_file(g.dir.join(format!("{name}.job")));
        }
        if !g.running() {
            break Err(format!("luka closed while encoding. {}", last_words(&g.dir)));
        }
        if asked && moved.elapsed() > Duration::from_secs(5) {
            // an older luka does not know how to stop one job
            game.take().unwrap().close();
            let _ = std::fs::remove_file(&part);
            return Err("Stopped".into());
        }
        if moved.elapsed() > Duration::from_secs(300) {
            break Err("The recording stopped moving while it was encoded".into());
        }
    };
    let done = g.dir.join(format!("{name}.done"));
    // the game is ready for the next job once it has put this one away
    let until = Instant::now() + Duration::from_secs(10);
    while !done.is_file() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    for f in [done, status] {
        let _ = std::fs::remove_file(f);
    }
    let result = result.and_then(|()| {
        // a render that ended early is not a finished one
        let mut made = boxes::film(&part).ok().filter(|f| f.duration > 0.0 && !f.pieces);
        if made.is_none() {
            // written in pieces and never joined with a sound: a table at the front makes it an ordinary film
            let whole = part.with_extension("whole.mp4");
            media::run(&["-i".into(), part.display().to_string(), "-c".into(), "copy".into(), "-movflags".into(), "+faststart".into(), whole.display().to_string()])?;
            util::rename_retry(&whole, &part).map_err(|e| e.to_string())?;
            made = boxes::film(&part).ok();
        }
        let made = made.ok_or("The finished film cannot be read")?;
        let want = (w.end - w.start) / w.speed;
        if made.duration + 0.5 < want * 0.97 {
            return Err(format!("Only {:.1} of {want:.1} seconds were encoded", made.duration));
        }
        util::rename_retry(&part, out).map_err(|e| e.to_string())
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

/// The last error line of the hidden game, for the message.
fn last_words(dir: &Path) -> String {
    let read = |n: &str| std::fs::read(dir.join(n)).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let text = read("render-game.log") + &read("game-output.txt");
    let line = text.lines().rev().find(|l| l.contains("ERROR") || l.contains("Exception") || l.contains("Error:")).unwrap_or("");
    crate::scrub::clean(&line.chars().take(200).collect::<String>())
}

/// Starts luka hidden, waiting for jobs in the editor's folder: the launcher's own start command plus the switches
/// SubFrame's BackgroundRender uses.
fn start_game(mc: &str) -> Res<Game> {
    let root = util::root();
    let v = GameVersion::known(mc).ok_or_else(|| format!("This recording needs luka for Minecraft {mc}"))?;
    if !crate::install::is_installed(root, &v) {
        return Err(format!("Start luka for Minecraft {mc} once first: it is not installed yet"));
    }
    let settings = crate::settings::Settings::load();
    let java = crate::install::find_usable_runtime(root).ok_or("Java is missing. Press Play in the launcher once.")?;
    let name = crate::accounts::selected().ok().flatten().map(|a| a.name).unwrap_or_else(|| settings.username());
    let id = crate::game::Identity { uuid: crate::accounts::offline_uuid(&name), name, access_token: "0".into(), user_type: "legacy".into() };
    let prepared = crate::game::prepare(root, &v, &settings, &id, &java, &|_, _| {}, &|_| {})?;
    // a folder of its own for every game: one left over from an editor that crashed must not hear this one's heartbeat,
    // so it closes by itself after 30 s
    let all = super::dir().join(format!("encoder-{mc}"));
    for f in std::fs::read_dir(&all).into_iter().flatten().flatten() {
        let quiet = util::now_ms().saturating_sub(util::modified_ms(&f.path().join("alive")));
        if quiet > 60_000 {
            let _ = if f.path().is_dir() { std::fs::remove_dir_all(f.path()) } else { std::fs::remove_file(f.path()) };
        }
    }
    let dir = all.join(format!("{}-{}", util::now_ms(), std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("alive"), "").map_err(|e| e.to_string())?;
    // what the first jobs will most likely ask for: the game tries these encoders while it starts
    let _ = std::fs::write(dir.join("encoders.txt"), format!("1280 720 60 {}\n1920 1080 60 {}\n", super::preview_encoder(), media::game_args("h264", 14, 120, false)));

    let mut cmd = prepared.command;
    let cp = cmd.iter().position(|a| a == "-cp").ok_or("The start command has no class path")?;
    let extra = vec![
        format!("-Dsubframe.renderserver={}", dir.display()),
        "-Dsubframe.renderGame=true".into(),
        "-Dluka.discordAppId=".into(),
        "-Dluka.noDiscord=true".into(),
        "-Dluka.api=http://127.0.0.1:1".into(), // no online session, friends status or crash reports from the encoder
        format!("-Dlog4j.configurationFile={}", log_config(&dir)?),
    ];
    cmd.splice(cp..cp, extra);
    if cfg!(windows) {
        cmd.insert(0, hidden_helper(&prepared.game_dir, &dir)?.display().to_string());
    } else {
        let cp = cmd.iter().position(|a| a == "-cp").unwrap();
        cmd.insert(cp, if settings.renderer() == "vulkan" { "-Dluka.headless=true".into() } else { "-Dsubframe.hideWindow=true".into() });
    }
    let log = std::fs::File::create(dir.join("game-output.txt")).map_err(|e| e.to_string())?;
    let mut c = util::quiet_command(&cmd[0]);
    #[cfg(target_os = "linux")]
    {
        crate::linux::in_background(&mut c);
        // the game looks for ffmpeg by name: it has to find the copy the editor downloaded
        if let Some(path) = media::path_with_own_copy() {
            c.env("PATH", path);
        }
    }
    c.args(&cmd[1..]).current_dir(&prepared.game_dir).stdin(Stdio::null()).stderr(log.try_clone().map_err(|e| e.to_string())?).stdout(log);
    let child = c.spawn().map_err(|e| format!("Could not start luka in the background: {e}"))?;
    util::log(&format!("editor: hidden game started for {mc} ({})", settings.renderer()));
    *CHILD.lock().unwrap() = Some(dir.clone());
    let alive = Arc::new(AtomicBool::new(true));
    let (beat, file) = (alive.clone(), dir.join("alive"));
    std::thread::spawn(move || {
        while beat.load(Ordering::SeqCst) {
            let _ = std::fs::write(&file, util::now_ms().to_string());
            std::thread::sleep(Duration::from_secs(2));
        }
    });
    Ok(Game { mc: mc.into(), dir, child, alive })
}

/// `luka-hidden.exe` runs a program on its own invisible desktop; SubFrame's jar carries it.
fn hidden_helper(game_dir: &Path, dir: &Path) -> Res<PathBuf> {
    let jar = std::fs::read_dir(game_dir.join("mods")).map_err(|e| e.to_string())?.flatten().map(|e| e.path())
        .find(|p| { let n = util::file_name(p).to_lowercase(); n.starts_with("subframe") && n.ends_with(".jar") })
        .ok_or_else(|| if crate::settings::Settings::load().mods_off().contains(&"subframe-") { "The replay mod is switched off. Turn on Replays in the launcher's settings and press Play once." } else { "luka's replay mod is missing. Use Repair in the launcher." })?;
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&jar).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let mut entry = zip.by_name("subframe/luka-hidden.exe").map_err(|_| "This luka is too old for the editor. Press Play once to update it.")?;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut entry, &mut bytes).map_err(|e| e.to_string())?;
    let target = dir.join("luka-hidden.exe");
    if std::fs::read(&target).map(|b| b != bytes).unwrap_or(true) {
        util::write_atomic(&target, &bytes)?;
    }
    Ok(target)
}

fn log_config(dir: &Path) -> Res<String> {
    let xml = dir.join("log4j2.xml");
    let log = dir.join("render-game.log").display().to_string().replace('&', "&amp;").replace('"', "&quot;");
    let text = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Configuration status=\"WARN\">\n  <Appenders>\n    <File name=\"F\" fileName=\"{log}\" append=\"false\">\n      <PatternLayout pattern=\"[%d{{HH:mm:ss}}] [%t/%level]: %msg%n\"/>\n    </File>\n  </Appenders>\n  <Loggers>\n    <Root level=\"info\"><AppenderRef ref=\"F\"/></Root>\n  </Loggers>\n</Configuration>\n");
    std::fs::write(&xml, text).map_err(|e| e.to_string())?;
    let path = xml.display().to_string().replace('\\', "/").replace('%', "%25").replace(' ', "%20").replace('#', "%23");
    Ok(format!("file:///{}", path.trim_start_matches('/')))
}
