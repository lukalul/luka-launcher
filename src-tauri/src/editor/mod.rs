//! luka's video editor: its own window (`luka --editor`, opened from the launcher), so it stays open whatever the
//! launcher does. The page in `src/editor` shows the timeline and draws the preview; this side reads files, encodes
//! recordings in the background (`queue.rs`), and makes the finished video (`render.rs`).
//!
//! The page calls one command, `editor_call(name, args)`; events go back through `emit`.

mod boxes;
pub mod media;
pub mod people;
pub mod queue;
pub mod render;
pub mod server;
pub mod sfr;

use crate::util::{self, Res};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// The editor's folder in luka's: projects, finished previews, the hidden game's job folders.
pub fn dir() -> PathBuf {
    util::root().join("editor")
}

fn cache() -> PathBuf {
    let set = config().get("cacheDir").and_then(|v| v.as_str()).unwrap_or("").to_string();
    if set.is_empty() { dir().join("cache") } else { PathBuf::from(set) }
}

fn config() -> Value {
    std::fs::read(dir().join("settings.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_else(|| json!({}))
}

// ---------------------------------------------------------------- events

type Sink = Box<dyn Fn(&str, Value) + Send + Sync>;
static SINK: OnceLock<Sink> = OnceLock::new();
#[cfg(debug_assertions)]
static LOG: Mutex<Vec<(String, Value)>> = Mutex::new(Vec::new());

pub fn start(sink: Sink) -> Res<()> {
    let _ = SINK.set(sink);
    std::fs::create_dir_all(cache()).map_err(|e| e.to_string())?;
    server::start()
}

pub fn emit(name: &str, v: Value) {
    #[cfg(debug_assertions)]
    LOG.lock().unwrap().push((name.into(), v.clone()));
    if let Some(s) = SINK.get() {
        s(name, v);
    }
}

#[cfg(debug_assertions)]
pub fn events_since(n: usize) -> Value {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        let log = LOG.lock().unwrap();
        if log.len() > n || std::time::Instant::now() > until {
            let list: Vec<Value> = log[n.min(log.len())..].iter().map(|(k, v)| json!([k, v])).collect();
            return json!({ "next": log.len(), "events": list });
        }
        drop(log);
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
}

// ---------------------------------------------------------------- commands

fn get<T: for<'a> Deserialize<'a>>(args: &Value, key: &str) -> Res<T> {
    serde_json::from_value(args.get(key).cloned().unwrap_or(Value::Null)).map_err(|e| format!("{key}: {e}"))
}

pub fn call(name: &str, args: Value) -> Res<Value> {
    match name {
        "hello" => Ok(hello()),
        "recordings" => Ok(recordings()),
        "open" => open(&PathBuf::from(get::<String>(&args, "path")?)),
        "prepare" => prepare(&args),
        "extras" => extras(&args),
        "pieces" => pieces(&args),
        "own_fps" => own_fps(&PathBuf::from(get::<String>(&args, "path")?)),
        "jobs" => Ok(json!({ "jobs": queue::list(), "paused": queue::paused() })),
        "job_stop" => { queue::stop(get(&args, "id")?); Ok(Value::Null) }
        "jobs_pause" => { queue::pause(get(&args, "on")?); Ok(Value::Null) }
        "warm" => {
            warm(&get::<String>(&args, "mc")?);
            Ok(Value::Null)
        }
        "jobs_clear" => { queue::clear_finished(); Ok(Value::Null) }
        "projects" => Ok(projects()),
        "project_load" => project_load(&get::<String>(&args, "file")?),
        "project_save" => project_save(&args),
        "project_delete" => project_delete(&get::<String>(&args, "file")?),
        "settings_set" => {
            let mut c = config();
            c[get::<String>(&args, "key")?] = args.get("value").cloned().unwrap_or(Value::Null);
            util::write_atomic(&dir().join("settings.json"), serde_json::to_string_pretty(&c).unwrap().as_bytes())?;
            Ok(c)
        }
        "ffmpeg_install" => {
            let mut last = 0.0;
            media::download_ffmpeg(&mut |p| if p - last > 0.005 { last = p; emit("ffmpeg", json!(p)) })?;
            Ok(hello())
        }
        "cache_size" => Ok(json!({ "bytes": folder_size(&cache()), "folder": cache().display().to_string() })),
        "cache_clear" => cache_clear(),
        "picture" => save_picture(&args),
        "export" => render::start(args),
        "export_stop" => { render::stop(); Ok(Value::Null) }
        "frame" => render::frame(args),
        "players" => Ok(json!(players_of(&PathBuf::from(get::<String>(&args, "path")?))?)),
        "skin_file" => people::from_file(&PathBuf::from(get::<String>(&args, "path")?)),
        "skin_player" => people::from_player(&get::<String>(&args, "name")?),
        "skin_picture" => Ok(people::picture(&get::<String>(&args, "skin")?)),
        "beats" => beats(&args),
        "hits" => hits(&args),
        "free_name" => Ok(json!(free_name(&get::<String>(&args, "folder")?, &get::<String>(&args, "name")?, &get::<String>(&args, "ext")?))),
        _ => Err(format!("Unknown command {name}")),
    }
}

fn videos_dir() -> PathBuf {
    // the player's own Videos folder, else the replay folder of the game
    let home = std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_default();
    let v = Path::new(&home).join("Videos");
    #[cfg(target_os = "linux")]
    let v = crate::linux::videos().filter(|d| d.is_dir()).unwrap_or(v);
    if v.is_dir() { v.join("luka") } else { dir().join("exports") }
}

/// Starts the hidden game ahead of its first job, only where the memory for it is there.
fn warm(mc: &str) {
    if util::total_memory_mb() >= 12_000 {
        queue::warm(mc.into());
    }
}

/// Answers at once with what is known from the last time. What has to be tested (the first start, a new ffmpeg or
/// graphics card) follows as a `hello` event.
fn hello() -> Value {
    static ONCE: std::sync::Once = std::sync::Once::new();
    let sure = media::all_known();
    let there = media::ffmpeg_file().is_some();
    if sure {
        ONCE.call_once(|| {
            std::thread::spawn(|| {
                // not while the window opens and the hidden game starts
                std::thread::sleep(std::time::Duration::from_secs(45));
                if media::recheck() {
                    emit("hello", hello_with(media::ffmpeg().is_ok(), true));
                }
            });
        });
    } else if there {
        std::thread::spawn(|| emit("hello", hello_with(media::ffmpeg().is_ok(), true)));
    }
    if let Some(p) = start_with().map(PathBuf::from) {
        // the recording the window opens with has no preview copy yet: its game can start before the page asks
        let v = [crate::versions::V1_8_9, crate::versions::V1_7_10].into_iter().find(|v| p.starts_with(v.home(util::root())) && crate::install::is_installed(util::root(), v));
        if let (Some(v), Ok(key)) = (v, key_of(&p)) {
            if there && !cache().join(format!("{}.mp4", proxy_key(&key, &BTreeMap::new()))).is_file() {
                warm(v.id);
            }
        }
    }
    hello_with(there, sure)
}

fn hello_with(ready: bool, test: bool) -> Value {
    let versions: Vec<&str> = [crate::versions::V1_8_9, crate::versions::V1_7_10].iter().filter(|v| crate::install::is_installed(util::root(), v)).map(|v| v.id).collect();
    let ask = ready && test;
    let v = json!({
        "version": env!("CARGO_PKG_VERSION"),
        "ffmpeg": ready,
        "ffmpegWithoutH264": !ready && media::without_h264(),
        "gpu": if ask { media::gpu() } else { "" },
        "hevc": ask && media::has_codec("hevc"),
        "av1": ask && media::has_codec("av1"),
        "versions": versions,
        "exports": videos_dir().display().to_string(),
        "settings": config(),
        "windows": cfg!(windows),
        "linux": cfg!(target_os = "linux"),
        "open": start_with(),
    });
    if ask {
        media::writes_pieces();
    }
    v
}

/// A name for the cache that changes when the file does.
fn key_of(path: &Path) -> Res<String> {
    let m = std::fs::metadata(path).map_err(|_| format!("{} is not there any more", util::file_name(path)))?;
    Ok(short_hash(&format!("{}|{}|{}", path.display(), m.len(), util::modified_ms(path))))
}

fn short_hash(text: &str) -> String {
    use sha1::Digest;
    hex::encode(&sha1::Sha1::digest(text.as_bytes())[..10])
}

fn is_recording(path: &Path) -> bool {
    path.extension().map(|e| e.eq_ignore_ascii_case("sfr")).unwrap_or(false)
}

fn info_of(path: &Path) -> Res<(String, sfr::Info)> {
    let key = key_of(path)?;
    let file = cache().join(format!("{key}.info.json"));
    if let Some(i) = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()) {
        return Ok((key, i));
    }
    let i = sfr::read(path)?;
    let _ = std::fs::create_dir_all(cache());
    if let Some(half) = i.pictures.get(i.pictures.len() / 2) {
        let cover = cache().join(format!("{key}.cover.jpg"));
        if !cover.is_file() {
            let _ = util::write_atomic(&cover, &half.1);
        }
    }
    let _ = util::write_atomic(&file, &serde_json::to_vec(&i).unwrap());
    let _ = util::write_atomic(&cache().join(format!("{key}.players.json")), &serde_json::to_vec(&i.players).unwrap());
    Ok((key, i))
}

/// How many different pictures a second a recording has.
fn own_fps(path: &Path) -> Res<Value> {
    let (key, mut i) = info_of(path)?;
    if i.frames == 0 {
        i = sfr::read(path)?;
        let _ = util::write_atomic(&cache().join(format!("{key}.info.json")), &serde_json::to_vec(&i).unwrap());
    }
    Ok(json!(i.frames as f64 / i.duration.max(0.001)))
}

/// The strip of a recording from the pictures it carries, so nothing has to be played through to see them; false when it
/// carries none. The strip is marked `rough`: `extras` makes the fine one once there is a preview copy.
fn quick_strip(path: &Path) -> Res<bool> {
    let key = key_of(path)?;
    let id = proxy_key(&key, &BTreeMap::new());
    let one = lock_for(&format!("{id}.strip"));
    let _one = one.lock().unwrap();
    if !strip_of(&id).is_null() {
        return Ok(true);
    }
    let i = sfr::read(path)?;
    if i.pictures.is_empty() {
        return Ok(false);
    }
    let mut s = json!(media::strip_from(&i.pictures, i.duration, &cache().join(format!("{id}.strip.jpg")))?);
    s["rough"] = json!(true);
    util::write_atomic(&cache().join(format!("{id}.strip.json")), &serde_json::to_vec(&s).unwrap())?;
    Ok(true)
}

/// The same work for many files, a few at a time, in their order.
fn few_at_a_time(files: Vec<PathBuf>, work: impl Fn(PathBuf) + Send + Sync) {
    let files = Mutex::new(files.into_iter());
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| loop {
                let Some(p) = files.lock().unwrap().next() else { break };
                work(p);
            });
        }
    });
}

/// Who is in a recording. Read again when it was opened before this list existed.
fn players_of(path: &Path) -> Res<Vec<sfr::Player>> {
    let file = cache().join(format!("{}.players.json", key_of(path)?));
    if let Some(p) = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()) {
        return Ok(p);
    }
    let p = sfr::read(path)?.players;
    let _ = util::write_atomic(&file, &serde_json::to_vec(&p).unwrap());
    Ok(p)
}

/// Every recording of every installed version, newest first; lengths and kills of files seen for the first time come
/// later as `recording` events.
fn recordings() -> Value {
    let mut out = vec![];
    let mut unknown: Vec<(u128, PathBuf)> = vec![];
    let mut bare: Vec<(u128, PathBuf)> = vec![];
    for v in [crate::versions::V1_8_9, crate::versions::V1_7_10] {
        let folder = v.home(util::root()).join("game/subframe");
        for e in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = e.path();
            if !is_recording(&path) {
                continue;
            }
            let Ok(key) = key_of(&path) else { continue };
            let info: Option<sfr::Info> = std::fs::read(cache().join(format!("{key}.info.json"))).ok().and_then(|b| serde_json::from_slice(&b).ok());
            let strip = strip_of(&proxy_key(&key, &BTreeMap::new()));
            let cover = cache().join(format!("{key}.cover.jpg"));
            let at = util::modified_ms(&path);
            if info.is_none() {
                unknown.push((at, path.clone()));
            }
            // a cover without a strip: it carries pictures
            if strip.is_null() && (info.is_none() || cover.is_file()) {
                bare.push((at, path.clone()));
            }
            out.push(json!({
                "path": path.display().to_string(), "name": path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
                "key": key, "mc": v.id, "bytes": e.metadata().map(|m| m.len()).unwrap_or(0), "modified": util::modified_ms(&path) as u64, "info": info,
                "strip": strip,
                "film": cache().join(format!("{}.mp4", proxy_key(&key, &BTreeMap::new()))).is_file(),
            }));
        }
    }
    out.sort_by_key(|r| std::cmp::Reverse(r["modified"].as_u64().unwrap_or(0)));
    if !unknown.is_empty() || !bare.is_empty() {
        static BUSY: Mutex<()> = Mutex::new(());
        let newest = |mut l: Vec<(u128, PathBuf)>| -> Vec<PathBuf> { l.sort_by_key(|x| std::cmp::Reverse(x.0)); l.into_iter().map(|x| x.1).collect() };
        let (unknown, bare) = (newest(unknown), newest(bare));
        std::thread::spawn(move || {
            let _one = BUSY.lock().unwrap();
            let tell = |p: &Path, r: Res<(String, sfr::Info)>| emit("recording", json!({ "path": p.display().to_string(), "info": r.as_ref().ok().map(|(_, i)| i),
                "strip": r.as_ref().ok().map(|(k, _)| strip_of(&proxy_key(k, &BTreeMap::new()))), "error": r.as_ref().err() }));
            // lengths and kills of all first: that takes no other program
            few_at_a_time(unknown, |p| tell(&p, info_of(&p)));
            few_at_a_time(bare, |p| if quick_strip(&p).unwrap_or(false) { tell(&p, info_of(&p)) });
        });
    }
    json!(out)
}

/// `--open file.sfr`: the recording the launcher asked for.
fn start_with() -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    let path = args.get(args.iter().position(|a| a == "--open")? + 1)?;
    (is_recording(Path::new(path)) && Path::new(path).is_file()).then(|| path.clone())
}

/// A recording for the launcher's own page.
#[derive(serde::Serialize)]
pub struct Take {
    path: String,
    name: String,
    mc: &'static str,
    bytes: u64,
    modified: u64,
    duration: Option<f64>,
    kills: Option<usize>,
    picture: Option<String>,
}

pub fn takes(read: impl Fn() + Send + 'static) -> Vec<Take> {
    use base64::Engine;
    let mut out = vec![];
    let mut todo = vec![];
    for v in [crate::versions::V1_8_9, crate::versions::V1_7_10] {
        for e in std::fs::read_dir(v.home(util::root()).join("game/subframe")).into_iter().flatten().flatten() {
            let path = e.path();
            let Some(key) = is_recording(&path).then(|| key_of(&path).ok()).flatten() else { continue };
            let info: Option<sfr::Info> = std::fs::read(cache().join(format!("{key}.info.json"))).ok().and_then(|b| serde_json::from_slice(&b).ok());
            let cover = cache().join(format!("{key}.cover.jpg"));
            let film = cache().join(format!("{}.mp4", proxy_key(&key, &BTreeMap::new())));
            let missing = !cover.is_file() && film.is_file();
            if info.is_none() || missing {
                todo.push((path.clone(), missing.then_some((film, cover.clone()))));
            }
            out.push(Take {
                name: path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
                path: path.display().to_string(),
                mc: v.id,
                bytes: e.metadata().map(|m| m.len()).unwrap_or(0),
                modified: util::modified_ms(&path) as u64,
                duration: info.as_ref().map(|i| i.duration),
                kills: info.as_ref().map(|i| i.kills.len()),
                picture: std::fs::read(&cover).ok().map(|b| format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(b))),
            });
        }
    }
    out.sort_by_key(|t| std::cmp::Reverse(t.modified));
    if !todo.is_empty() {
        static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if !BUSY.swap(true, std::sync::atomic::Ordering::SeqCst) {
            std::thread::spawn(move || {
                let _ = std::fs::create_dir_all(cache());
                let mut new = false;
                for (path, cover) in todo {
                    new |= !cache().join(format!("{}.info.json", key_of(&path).unwrap_or_default())).is_file() && info_of(&path).is_ok();
                    new |= cover.is_some_and(|(film, out)| make_cover(&film, &out).is_ok());
                }
                BUSY.store(false, std::sync::atomic::Ordering::SeqCst);
                if new {
                    read();
                }
            });
        }
    }
    out
}

/// One picture from the middle of a recording's preview copy.
fn make_cover(film: &Path, out: &Path) -> Res<()> {
    let half = media::probe(film)?.duration / 2.0;
    let part = out.with_extension("part.jpg");
    media::run(&["-ss".into(), format!("{half:.2}"), "-i".into(), film.display().to_string(), "-vf".into(), "scale=560:-2:flags=lanczos".into(), "-frames:v".into(), "1".into(), "-q:v".into(), "3".into(), part.display().to_string()])?;
    std::fs::rename(&part, out).map_err(|e| e.to_string())
}

/// Opens any file for the library: what it is, how long, and how the window can show it.
fn open(path: &Path) -> Res<Value> {
    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    if is_recording(path) {
        let (key, i) = info_of(path)?;
        return Ok(json!({ "kind": "replay", "path": path.display().to_string(), "name": name, "key": key, "duration": i.duration, "width": 1920, "height": 1080, "fps": 60,
            "audio": true, "picture": true, "mc": i.mc, "player": i.player, "kills": i.kills }));
    }
    let key = key_of(path)?;
    let file = cache().join(format!("{key}.info.json"));
    let p: media::Probe = match std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()) {
        Some(p) => p,
        None => {
            let p = media::probe(path)?;
            let _ = util::write_atomic(&file, &serde_json::to_vec(&p).unwrap());
            p
        }
    };
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let still = matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp") || (p.picture && p.duration < 0.001);
    let kind = if still { "image" } else if p.picture { "video" } else { "audio" };
    Ok(json!({ "kind": kind, "path": path.display().to_string(), "name": name, "key": key, "duration": if still { 0.0 } else { p.duration },
        "width": p.width, "height": p.height, "fps": p.fps, "audio": p.audio && !still, "picture": p.picture, "kills": [] }))
}

/// Preview copies of recordings are the same for the same look and the same players; a change makes another one.
fn proxy_key(key: &str, look: &BTreeMap<String, String>) -> String {
    if look.is_empty() { format!("{key}-p2") } else { format!("{key}-p2-{}", &short_hash(&serde_json::to_string(look).unwrap())[..8]) }
}

fn strip_of(id: &str) -> Value {
    let (jpg, side) = (cache().join(format!("{id}.strip.jpg")), cache().join(format!("{id}.strip.json")));
    match std::fs::read(side).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) {
        Some(mut v) if jpg.is_file() => {
            // the fine strip replaces the rough one under the same name: another address, so no page keeps the old picture
            v["url"] = json!(format!("{}?v={}", server::url(&format!("{id}.strip"), &jpg), util::modified_ms(&jpg)));
            v
        }
        _ => Value::Null,
    }
}

/// Makes a file ready for the preview. Answers `{url}` when it is, else `{job, id}`: a `job-end` event with that id as
/// its key follows, then this is asked again.
fn prepare(args: &Value) -> Res<Value> {
    let path = PathBuf::from(get::<String>(args, "path")?);
    let priority = if get::<bool>(args, "used").unwrap_or(false) { queue::TIMELINE } else { queue::LIBRARY };
    let key = key_of(&path)?;
    if is_recording(&path) {
        let look: BTreeMap<String, String> = get(args, "look").unwrap_or_default();
        let id = proxy_key(&key, &look);
        let out = cache().join(format!("{id}.mp4"));
        if out.is_file() {
            return Ok(json!({ "id": id, "url": server::url(&id, &out) }));
        }
        let (_, i) = info_of(&path)?;
        let duration = i.duration;
        if strip_of(&proxy_key(&key, &BTreeMap::new())).is_null() {
            // its own small pictures, for the time until the preview copy is there
            let (p, i) = (path.clone(), i.clone());
            std::thread::spawn(move || if quick_strip(&p).unwrap_or(false) {
                emit("recording", json!({ "path": p.display().to_string(), "info": i, "strip": strip_of(&proxy_key(&key, &BTreeMap::new())) }));
            });
        }
        let mut all = game_look(&look);
        all.extend(people::job_keys(&look)?);
        all.entry("gui.height".into()).or_insert("1080".into());
        let job = queue::add("preview", &util::file_name(&path), &id, &out, priority, queue::Work::Game(queue::GameWork {
            recording: path, mc: i.mc, start: 0.0, end: i.duration, speed: 1.0, width: 1280, height: 720, fps: 60, subframes: 1, shutter: 1.0, scale: 1,
            encoder: preview_encoder(), look: all,
        }));
        return Ok(json!({ "id": id, "job": job, "grows": server::url(&format!("{id}.grows"), &queue::growing(&out)), "duration": duration }));
    }
    let info = open(&path)?;
    let p: media::Probe = serde_json::from_slice(&std::fs::read(cache().join(format!("{key}.info.json"))).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    if info["kind"] == "image" || media::plays_directly(&p, &path) {
        return Ok(json!({ "id": key, "url": server::url(&key, &path) }));
    }
    let id = format!("{key}-c1");
    let out = cache().join(format!("{id}.{}", if p.picture { "mp4" } else { "m4a" }));
    if out.is_file() {
        return Ok(json!({ "id": id, "url": server::url(&id, &out) }));
    }
    let encoder = if p.picture { media::encode_args("h264", 23, 12, true, None) } else { String::new() };
    let mut a: Vec<String> = media::before_input(&encoder);
    a.extend(["-i".into(), path.display().to_string()]);
    if p.picture {
        a.extend(["-map".into(), "0:v:0".into(), "-map".into(), "0:a:0?".into(), "-vf".into(),
            format!("scale='min(1280,iw)':-2:flags=bilinear,fps={},format=yuv420p{}", if p.fps > 60.5 || p.fps < 1.0 { 60.0 } else { p.fps }, media::last_filter(&encoder))]);
        a.extend(encoder.split_whitespace().map(String::from));
        a.extend(["-movflags".into(), "+faststart".into()]);
    } else {
        a.push("-vn".into());
    }
    a.extend(["-c:a".into(), "aac".into(), "-b:a".into(), "192k".into(), "-ar".into(), "48000".into(), "-ac".into(), "2".into()]);
    let job = queue::add("convert", &util::file_name(&path), &id, &out, priority, queue::Work::Convert { args: a, seconds: p.duration });
    Ok(json!({ "id": id, "job": job }))
}

/// Light, with a whole picture five times a second for quick jumps, and written so it can be played meanwhile.
fn preview_encoder() -> String {
    media::game_args("h264", 24, 12, true) + if media::writes_pieces() { media::PIECES } else { "" }
}

/// What a preview copy that is still being written has by now: `id` from `prepare`, `from` and `scale` from the last answer.
fn pieces(args: &Value) -> Res<Value> {
    let id: String = get(args, "id")?;
    if !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err("Not a preview copy".into());
    }
    let file = queue::growing(&cache().join(format!("{id}.mp4")));
    Ok(json!(boxes::pieces(&file, get(args, "from").unwrap_or(0), get(args, "scale").unwrap_or(0))?))
}

/// Look options of a clip in the words of SubFrame's render job, plus the HUD size of the player's own game.
pub fn game_look(look: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut all: BTreeMap<String, String> = look.iter().filter(|(k, _)| ["look.", "hide.", "hud.", "volume.", "gui."].iter().any(|p| k.starts_with(p))).map(|(k, v)| (k.clone(), v.clone())).collect();
    if !all.contains_key("gui.factor") {
        let options = std::fs::read_to_string(util::root().join("game/options.txt")).unwrap_or_default();
        let scale = options.lines().find_map(|l| l.strip_prefix("guiScale:")).and_then(|v| v.trim().parse::<u32>().ok()).unwrap_or(0);
        all.insert("gui.factor".into(), if (1..=4).contains(&scale) { scale } else { 3 }.to_string());
    }
    all.insert("gui.height".into(), "1080".into());
    all
}

/// The picture strip and the sound curve of a file that is ready (`id`, `file` from `prepare`), made once.
fn extras(args: &Value) -> Res<Value> {
    let path = PathBuf::from(get::<String>(args, "path")?);
    let id: String = get(args, "id")?;
    let ready = [cache().join(format!("{id}.mp4")), cache().join(format!("{id}.m4a"))].into_iter().find(|p| p.is_file());
    let copy = ready.is_some();
    let src = ready.unwrap_or_else(|| path.clone());
    let _one = lock_for(&id);
    let _one = _one.lock().unwrap();
    // the hidden game's copies all look the same: no need to ask ffmpeg about them
    let film = if copy && is_recording(&path) { boxes::film(&src).ok().filter(|f| f.duration > 0.0 && !f.pieces) } else { None };
    let p = match film {
        Some(f) => media::Probe { duration: f.duration, width: 1280, height: 720, fps: 60.0, codec: "h264".into(), pixels: "yuv420p".into(), audio: f.audio, picture: true },
        None => media::probe(&src)?,
    };
    let strip = strip_of(&id);
    let new_strip = p.picture && (strip.is_null() || strip["rough"] == true);
    let peaks = cache().join(format!("{id}.peaks"));
    let layout = || util::write_atomic(&cache().join(format!("{id}.strip.json")), &serde_json::to_vec(&media::strip_layout(&p)).unwrap());
    if new_strip && copy && p.audio && !peaks.is_file() && media::make_both(&src, &p, &cache().join(format!("{id}.strip.jpg")), &peaks).is_ok() {
        layout()?;
    } else if new_strip {
        let jpg = cache().join(format!("{id}.strip.jpg"));
        media::make_strip(&src, &p, copy, &jpg).or_else(|_| media::make_strip(&src, &p, false, &jpg))?;
        layout()?;
    }
    if p.audio && !peaks.is_file() {
        media::make_peaks(&src, &peaks)?;
    }
    Ok(json!({ "strip": strip_of(&id), "peaks": if peaks.is_file() { json!(server::url(&format!("{id}.peaks"), &peaks)) } else { Value::Null }, "duration": p.duration }))
}

fn lock_for(id: &str) -> std::sync::Arc<Mutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<String, std::sync::Arc<Mutex<()>>>>> = OnceLock::new();
    LOCKS.get_or_init(Default::default).lock().unwrap().entry(id.into()).or_default().clone()
}

/// A picture drawn by the page (text): kept in the cache under a name of its content.
fn save_picture(args: &Value) -> Res<Value> {
    use base64::Engine;
    let data: String = get(args, "png")?;
    let bytes = base64::engine::general_purpose::STANDARD.decode(data.rsplit(',').next().unwrap_or("")).map_err(|e| e.to_string())?;
    if !bytes.starts_with(b"\x89PNG") {
        return Err("Not a picture".into());
    }
    let file = cache().join(format!("text-{}.png", short_hash(&data)));
    if !file.is_file() {
        util::write_atomic(&file, &bytes)?;
    }
    Ok(json!(file.display().to_string()))
}

// ---------------------------------------------------------------- beats

/// Where the beats of a song are: jumps in low and overall loudness, then the steady tempo that fits them best.
fn beats(args: &Value) -> Res<Value> {
    let path = PathBuf::from(get::<String>(args, "path")?);
    let file = cache().join(format!("{}.beats3.json", key_of(&path)?));
    if let Some(v) = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()) {
        return Ok(v);
    }
    let v = find_beats(&media::decode_mono(&path, 11025)?, 11025.0);
    let _ = util::write_atomic(&file, v.to_string().as_bytes());
    Ok(v)
}

fn find_beats(pcm: &[i16], rate: f64) -> Value {
    const HOP: usize = 128;
    let step = HOP as f64 / rate;
    // loudness of the bass (one-pole low pass around 150 Hz) and of everything, per hop
    let a = 1.0 - (-2.0 * std::f64::consts::PI * 150.0 / rate).exp();
    let mut low = 0.0;
    let mut punch: Vec<f64> = Vec::with_capacity(pcm.len() / HOP + 1);
    let mut level: Vec<(f64, f64)> = Vec::with_capacity(pcm.len() / HOP + 1);
    for c in pcm.chunks(HOP) {
        let (mut b, mut e) = (0.0, 0.0);
        for s in c {
            let x = *s as f64 / 32768.0;
            low += a * (x - low);
            b += low * low;
            e += x * x;
        }
        punch.push((b / c.len() as f64).sqrt());
        level.push(((b / c.len() as f64 + 1e-7).ln(), (e / c.len() as f64 + 1e-7).ln()));
    }
    let mut rise: Vec<f64> = (0..level.len()).map(|i| if i < 2 { 0.0 } else { (level[i].0 - level[i - 2].0).max(0.0) + 0.5 * (level[i].1 - level[i - 2].1).max(0.0) }).collect();
    // against the local average, so quiet and loud parts count the same
    let half = (0.4 / step) as usize;
    let sums: Vec<f64> = std::iter::once(0.0).chain(rise.iter().scan(0.0, |s, v| { *s += v; Some(*s) })).collect();
    rise = (0..rise.len()).map(|i| { let (a, b) = (i.saturating_sub(half), (i + half).min(rise.len())); (rise[i] - (sums[b] - sums[a]) / (b - a) as f64).max(0.0) }).collect();
    let n = rise.len();
    if n < (4.0 / step) as usize {
        return json!({ "bpm": 0, "beats": [], "steady": false });
    }
    let near = |i: f64| -> f64 { let i = i.round() as usize; (i.saturating_sub(1)..=(i + 1).min(n - 1)).map(|k| rise[k]).fold(0.0, f64::max) };
    // tempo: the beat length whose grid catches the most rises, with a small preference for 90 to 180 a minute
    let mut best = (0.0, 0.0, 0.0);
    let mut bpm = 70.0;
    while bpm <= 200.0 {
        let gap = 60.0 / bpm / step;
        for phase in 0..24 {
            let mut at = gap * phase as f64 / 24.0;
            let (mut sum, mut count) = (0.0, 0.0);
            while at < n as f64 - 1.0 {
                sum += near(at);
                count += 1.0;
                at += gap;
            }
            let score = sum / count * (1.0 - 0.12 * ((bpm / 128.0f64).log2()).abs());
            if score > best.0 {
                best = (score, bpm, gap * phase as f64 / 24.0);
            }
        }
        bpm += 0.25;
    }
    if best.1 == 0.0 {
        return json!({ "bpm": 0, "beats": [], "steady": false }); // nothing rises anywhere: silence
    }
    // a bass note between the beats can rise as sharply as the drum: of the two halves, the beat is the one with more
    // bass behind it
    let weight = |phase: f64| -> f64 {
        let gap = 60.0 / best.1 / step;
        let (mut at, mut sum) = (phase, 0.0);
        while at < n as f64 - 4.0 {
            let i = at.round() as usize;
            sum += punch[i..i + 4].iter().cloned().fold(0.0, f64::max) - punch[i.saturating_sub(3)];
            at += gap;
        }
        sum
    };
    let half = 30.0 / best.1 / step;
    let other = if best.2 >= half { best.2 - half } else { best.2 + half };
    if weight(other) > weight(best.2) * 1.2 {
        best.2 = other;
    }
    // follow the grid but let every beat move to the rise next to it, so a tempo that drifts stays on the beat
    let gap = 60.0 / best.1 / step;
    let (mut at, mut out, mut beats_at) = (best.2, vec![], vec![]);
    while at < n as f64 - 1.0 {
        let reach = (gap * 0.12).max(1.0) as i64;
        let c = at.round() as i64;
        let k = (-reach..=reach).max_by(|a, b| {
            let v = |d: i64| rise.get((c + d).max(0) as usize).copied().unwrap_or(0.0) * (1.0 - 0.3 * (d as f64 / reach as f64).abs());
            v(*a).total_cmp(&v(*b))
        }).unwrap_or(0);
        let strong = rise.get((c + k).max(0) as usize).copied().unwrap_or(0.0);
        let hit = if strong > 0.4 { (c + k) as f64 } else { at };
        beats_at.push((hit, strong > 0.4));
        let t = hit * step;
        out.push(((if strong > 0.4 { attack(pcm, rate, t) } else { t }) * 10_000.0).round() / 10_000.0);
        at = at * 0.0 + (hit * 0.35 + at * 0.65) + gap;
    }
    // Every rise next to the grid was taken, so also noise gives beats; what tells a song apart is how even they are and
    // how much more happens on them than anywhere else. A beat with nothing next to it stays on the grid: it says nothing
    // about evenness, only that the grid is wrong when there are many.
    let usual = (0..n).map(|i| near(i as f64)).sum::<f64>() / n as f64;
    let clear = beats_at.iter().map(|i| near(i.0)).sum::<f64>() / beats_at.len().max(1) as f64 / usual.max(1e-6);
    let mut uneven: Vec<f64> = beats_at.windows(2).filter(|w| w[0].1 && w[1].1).map(|w| ((w[1].0 - w[0].0) / gap - 1.0).abs()).collect();
    uneven.sort_by(f64::total_cmp);
    let uneven = uneven.get(uneven.len() * 7 / 10).copied().unwrap_or(1.0);
    let heard = beats_at.iter().filter(|b| b.1).count() as f64 / beats_at.len().max(1) as f64;
    let round = |v: f64| (v * 1000.0).round() / 1000.0;
    json!({ "bpm": (best.1 * 10.0).round() / 10.0, "beats": out, "steady": clear > 1.6 && uneven < 0.06 && heard > 0.55, "clear": round(clear), "uneven": round(uneven), "heard": round(heard) })
}

/// The exact start of a sound found near `t` (seconds): where what follows is loudest against what came before.
fn attack(pcm: &[i16], rate: f64, t: f64) -> f64 {
    let len = (0.008 * rate) as i64;
    let mid = (t * rate) as i64;
    let (from, to) = ((mid - (0.028 * rate) as i64).max(0), (mid + (0.018 * rate) as i64).min(pcm.len() as i64));
    if to - from < 2 {
        return t;
    }
    let at = |i: i64| -> f64 { pcm.get(usize::try_from(i).unwrap_or(usize::MAX)).map_or(0.0, |s| (*s as f64 / 32768.0).powi(2)) };
    let low = from - len;
    let sums: Vec<f64> = std::iter::once(0.0).chain((low..to + len).scan(0.0, |s, i| { *s += at(i); Some(*s) })).collect();
    let sum = |a: i64, b: i64| sums[(b - low) as usize] - sums[(a - low) as usize];
    let loudest = (from..to).map(|i| sum(i, i + len)).fold(0.0, f64::max);
    let floor = loudest * 0.002 + 1e-9;
    let best = (from..to).max_by(|a, b| {
        let v = |i: i64| ((sum(i, i + len) + floor) / (sum(i - len, i) + floor)).ln();
        v(*a).total_cmp(&v(*b))
    });
    best.map_or(t, |i| i as f64 / rate)
}

/// The hits in a clip: what a recording says, else the sharp sounds of the file (for a recording: of its preview copy,
/// `id` from `prepare`). `s` is how much a hit counts.
fn hits(args: &Value) -> Res<Value> {
    let path = PathBuf::from(get::<String>(args, "path")?);
    let key = key_of(&path)?;
    if is_recording(&path) {
        let file = cache().join(format!("{key}.hits.json"));
        let marks: Vec<sfr::Hit> = match std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()) {
            Some(h) => h,
            None => {
                let h = sfr::read(&path)?.hits;
                let _ = util::write_atomic(&file, &serde_json::to_vec(&h).unwrap());
                h
            }
        };
        if !marks.is_empty() {
            return Ok(json!({ "from": "marks", "hits": marks }));
        }
    }
    let copy = get::<String>(args, "id").ok().filter(|id| id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .and_then(|id| [cache().join(format!("{id}.mp4")), cache().join(format!("{id}.m4a"))].into_iter().find(|p| p.is_file()));
    if copy.is_none() && is_recording(&path) {
        return Err("This recording is still being prepared. Try again when its preview is ready".into());
    }
    let file = cache().join(format!("{key}.sounds2.json"));
    if let Some(v) = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()) {
        return Ok(v);
    }
    let found: Vec<Value> = find_hits(&media::decode_mono(&copy.unwrap_or(path), 11025)?, 11025.0).into_iter().map(|(t, s)| json!({ "t": t, "s": s })).collect();
    let v = json!({ "from": "sound", "hits": found });
    let _ = util::write_atomic(&file, v.to_string().as_bytes());
    Ok(v)
}

/// Sharp sounds: jumps in the loudness above the bass, against what is usual around them; strength 0.2 to 1.
fn find_hits(pcm: &[i16], rate: f64) -> Vec<(f64, f64)> {
    const HOP: usize = 128;
    let step = HOP as f64 / rate;
    let a = 1.0 - (-2.0 * std::f64::consts::PI * 180.0 / rate).exp();
    let mut low = 0.0;
    let level: Vec<f64> = pcm.chunks(HOP).map(|c| {
        let e: f64 = c.iter().map(|s| {
            let x = *s as f64 / 32768.0;
            low += a * (x - low);
            (x - low) * (x - low)
        }).sum();
        (e / c.len() as f64 + 1e-6).ln()
    }).collect();
    let n = level.len();
    if n < 4 {
        return vec![];
    }
    let rise: Vec<f64> = (0..n).map(|i| if i < 2 { 0.0 } else { (level[i] - level[i - 2]).max(0.0) }).collect();
    let half = (0.4 / step) as usize;
    let sums: Vec<f64> = std::iter::once(0.0).chain(rise.iter().scan(0.0, |s, v| { *s += v; Some(*s) })).collect();
    let over: Vec<f64> = (0..n).map(|i| { let (a, b) = (i.saturating_sub(half), (i + half).min(n)); rise[i] - (sums[b] - sums[a]) / (b - a) as f64 }).collect();
    // seconds, strength, loudness right after it
    let mut out: Vec<(f64, f64, f64)> = vec![];
    let after = (0.04 / step) as usize;
    for i in 1..n - 1 {
        if over[i] < 1.2 || over[i] < over[i - 1] || over[i] <= over[i + 1] {
            continue;
        }
        let t = (attack(pcm, rate, i as f64 * step) * 10_000.0).round() / 10_000.0;
        let s = ((over[i] / 5.0).clamp(0.2, 1.0) * 100.0).round() / 100.0;
        let loud = level[i..(i + after).min(n)].iter().fold(f64::MIN, |a, b| a.max(*b));
        match out.last_mut() {
            Some(last) if t - last.0 < 0.12 => if s > last.1 { *last = (t, s, loud) },
            _ => out.push((t, s, loud)),
        }
    }
    // steps and blocks are much quieter than a hit: more than 12 dB under the third loudest is left out
    let mut order: Vec<f64> = out.iter().map(|h| h.2).collect();
    order.sort_by(|a, b| b.total_cmp(a));
    let floor = order.get(2).or(order.last()).map_or(0.0, |l| l - 2.76);
    out.into_iter().filter(|h| h.2 >= floor).map(|h| (h.0, h.1)).collect()
}

// ---------------------------------------------------------------- projects

fn project_dir() -> PathBuf {
    dir().join("projects")
}

/// How many clips a person sees: a picture and its own sound are one.
fn clips_of(events: &[Value]) -> usize {
    let linked: std::collections::HashSet<&str> = events.iter().filter_map(|e| e["link"].as_str()).collect();
    linked.len() + events.iter().filter(|e| !e["link"].is_string()).count()
}

/// Only plain names in the projects folder, whatever the page asks for.
fn project_file(name: &str) -> Res<PathBuf> {
    let clean: String = name.trim().trim_end_matches(".luka").chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c }).take(80).collect();
    let clean = clean.trim().trim_matches('.').to_string();
    if clean.is_empty() { Err("The project needs a name".into()) } else { Ok(project_dir().join(format!("{clean}.luka"))) }
}

fn projects() -> Value {
    let mut all: Vec<(u128, Value)> = std::fs::read_dir(project_dir()).into_iter().flatten().flatten().filter_map(|e| {
        let p = e.path();
        if p.extension()? != "luka" {
            return None;
        }
        let v: Value = serde_json::from_slice(&std::fs::read(&p).ok()?).ok()?;
        let length = v["events"].as_array()?.iter().map(|e| e["start"].as_f64().unwrap_or(0.0) + e["dur"].as_f64().unwrap_or(0.0)).fold(0.0, f64::max);
        let t = util::modified_ms(&p);
        Some((t, json!({ "file": p.file_stem()?.to_string_lossy(), "modified": t as u64, "seconds": length, "clips": clips_of(v["events"].as_array()?), "width": v["width"], "height": v["height"], "cover": v["cover"] })))
    }).collect();
    all.sort_by_key(|(t, _)| std::cmp::Reverse(*t));
    json!(all.into_iter().map(|(_, v)| v).collect::<Vec<_>>())
}

fn project_load(name: &str) -> Res<Value> {
    let f = project_file(name)?;
    let read = |p: &Path| std::fs::read(p).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    // the copy before the last save, when the last one was cut off
    read(&f).or_else(|| read(&f.with_extension("luka.bak"))).ok_or_else(|| "This project cannot be read".into())
}

fn project_save(args: &Value) -> Res<Value> {
    let name: String = get(args, "file")?;
    let mut f = project_file(&name)?;
    if get::<bool>(args, "new").unwrap_or(false) {
        // a new project never lands on an old one: the second of a day is "Video December 22 (2)"
        let base = f.file_stem().unwrap().to_string_lossy().into_owned();
        for n in 2.. {
            if !f.exists() {
                break;
            }
            f = project_dir().join(format!("{base} ({n}).luka"));
        }
    }
    let text = serde_json::to_vec(args.get("project").ok_or("No project")?).map_err(|e| e.to_string())?;
    if f.is_file() {
        let _ = std::fs::copy(&f, f.with_extension("luka.bak"));
    }
    util::write_atomic(&f, &text)?;
    Ok(json!(f.file_stem().unwrap().to_string_lossy()))
}

/// Moved to `projects/deleted` rather than erased.
fn project_delete(name: &str) -> Res<Value> {
    let f = project_file(name)?;
    let bin = project_dir().join("deleted");
    std::fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
    util::rename_retry(&f, &bin.join(format!("{}-{}", util::now_ms(), util::file_name(&f)))).map_err(|e| e.to_string())?;
    Ok(Value::Null)
}

fn free_name(folder: &str, name: &str, ext: &str) -> String {
    let folder = if folder.trim().is_empty() { videos_dir() } else { PathBuf::from(folder) };
    let clean: String = name.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c }).collect();
    (1..).map(|n| folder.join(if n == 1 { format!("{clean}.{ext}") } else { format!("{clean} {n}.{ext}") })).find(|p| !p.exists()).unwrap().display().to_string()
}

fn folder_size(p: &Path) -> u64 {
    std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.metadata().map(|m| if m.is_dir() { folder_size(&e.path()) } else { m.len() }).unwrap_or(0)).sum()
}

/// Deletes finished preview copies and renders (they are made again when needed); lengths and kills stay.
fn cache_clear() -> Res<Value> {
    if queue::list().iter().any(|j| j.state == "running") {
        return Err("Something is being encoded right now".into());
    }
    let mut freed = 0;
    for e in std::fs::read_dir(cache()).map_err(|e| e.to_string())?.flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if [".mp4", ".m4a", ".strip.jpg", ".strip.json", ".info.json", ".peaks", ".wav"].iter().any(|x| n.ends_with(x)) {
            let size = e.metadata().map(|m| m.len()).unwrap_or(0);
            if std::fs::remove_file(e.path()).is_ok() {
                freed += size;
            }
        }
    }
    Ok(json!(freed))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// LUKA_SFR=<recording with pictures> LUKA_OUT=<folder>: the strip and the cover without playing the recording.
    #[test]
    fn pictures_of_a_real_recording() {
        let (Ok(file), Ok(out)) = (std::env::var("LUKA_SFR"), std::env::var("LUKA_OUT")) else { return };
        let t = std::time::Instant::now();
        let i = sfr::read(Path::new(&file)).unwrap();
        let read = t.elapsed();
        assert!(!i.pictures.is_empty());
        let s = media::strip_from(&i.pictures, i.duration, &Path::new(&out).join("strip.jpg")).unwrap();
        println!("{} pictures, {:.1} s, {s:?}, read {read:?}, strip {:?}", i.pictures.len(), i.duration, t.elapsed() - read);
    }

    #[test]
    fn hears_a_steady_beat() {
        // clicks at 120 a minute, 20 seconds
        let rate = 11025.0;
        let pcm: Vec<i16> = (0..(20.0 * rate) as usize).map(|i| {
            let t = (i as f64 / rate) % 0.5;
            ((t * 80.0 * 2.0 * std::f64::consts::PI).sin() * (-t * 30.0).exp() * 20000.0) as i16
        }).collect();
        let v = find_beats(&pcm, rate);
        assert!((v["bpm"].as_f64().unwrap() - 120.0).abs() < 1.0, "{v}");
        let beats = v["beats"].as_array().unwrap();
        assert!(beats.iter().skip(1).all(|b| { let d = b.as_f64().unwrap() % 0.5; d < 0.04 || d > 0.46 }), "{v}");
    }

    const RATE: f64 = 11025.0;

    /// The same noise every time, -1 to 1.
    fn noise() -> impl FnMut() -> f64 {
        let mut x = 0x2545_f491_4f6c_dd1du64;
        move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 11) as f64 / (1u64 << 52) as f64 - 1.0
        }
    }

    /// A made-up song: a drum on every beat, a bass note between them, hats, chords and hiss. Gives its true beats.
    fn song(bpm: f64, first: f64, seconds: f64) -> (Vec<i16>, Vec<f64>) {
        use std::f64::consts::TAU;
        let (gap, mut hiss) = (60.0 / bpm, noise());
        let pcm = (0..(seconds * RATE) as usize).map(|i| {
            let t = i as f64 / RATE - first;
            let since = |every: f64, off: f64| if t < off { 9.0 } else { (t - off).rem_euclid(every) };
            let (drum, bass, hat) = (since(gap, 0.0), since(gap, gap / 2.0), since(gap / 2.0, 0.0));
            let v = 0.55 * (TAU * (55.0 * drum + 2.2 * (1.0 - (-drum * 30.0).exp()))).sin() * (-drum * 14.0).exp()
                + 0.16 * (TAU * 82.0 * bass).sin() * (-bass * 9.0).exp()
                + 0.10 * hiss() * (-hat * 60.0).exp()
                + 0.05 * ((TAU * 220.0 * t).sin() + (TAU * 277.2 * t).sin() + (TAU * 329.6 * t).sin())
                + 0.01 * hiss();
            (v * 26000.0) as i16
        }).collect();
        (pcm, (0..).map(|k| first + k as f64 * gap).take_while(|t| *t < seconds - 0.1).collect())
    }

    /// The largest and the middle distance (ms) of what was found from the nearest true moment.
    fn off(found: &[f64], truth: &[f64]) -> (f64, f64) {
        let mut d: Vec<f64> = found.iter().map(|f| truth.iter().map(|t| (t - f).abs()).fold(f64::MAX, f64::min) * 1000.0).collect();
        d.sort_by(f64::total_cmp);
        (*d.last().unwrap(), d[d.len() / 2])
    }

    #[test]
    fn beats_are_exact() {
        for (bpm, first) in [(84.0, 0.31), (100.0, 0.137), (128.0, 0.05), (140.0, 0.4), (174.0, 0.2)] {
            let (pcm, truth) = song(bpm, first, 30.0);
            let v = find_beats(&pcm, RATE);
            let found: Vec<f64> = v["beats"].as_array().unwrap().iter().map(|b| b.as_f64().unwrap()).filter(|b| *b > first - 0.02 && *b < 29.8).collect();
            let (worst, middle) = off(&found, &truth);
            println!("{bpm} a minute: found {}, {} of {} beats, off by {middle:.1} ms, at most {worst:.1} ms, clear {}, uneven {}, heard {}", v["bpm"], found.len(), truth.len(), v["clear"], v["uneven"], v["heard"]);
            assert_eq!(v["steady"], true, "{bpm}");
            assert!((v["bpm"].as_f64().unwrap() - bpm).abs() < 0.6, "{bpm}: {}", v["bpm"]);
            assert!(found.len() + 2 >= truth.len() && worst < 12.0 && middle < 4.0, "{bpm}: {worst} {middle}");
        }
    }

    #[test]
    fn no_beat_in_silence_and_noise() {
        assert_eq!(find_beats(&vec![0; 220_500], RATE)["steady"], false);
        let mut hiss = noise();
        let v = find_beats(&(0..330_750).map(|_| (hiss() * 9000.0) as i16).collect::<Vec<_>>(), RATE);
        println!("noise: clear {}, uneven {}, heard {}", v["clear"], v["uneven"], v["heard"]);
        assert_eq!(v["steady"], false, "{v}");
        // bursts at uneven times, as talking
        let (mut roll, mut pcm) = (noise(), vec![]);
        while pcm.len() < 330_750 {
            let (loud, quiet) = (((roll() + 1.3) * 1800.0) as usize, ((roll() + 1.2) * 2200.0) as usize);
            pcm.extend((0..loud).map(|i| ((i as f64 * 0.09).sin() * 7000.0 * (1.0 - i as f64 / loud as f64)) as i16));
            pcm.extend((0..quiet).map(|_| (hiss() * 60.0) as i16));
        }
        let v = find_beats(&pcm, RATE);
        println!("talking: clear {}, uneven {}, heard {}", v["clear"], v["uneven"], v["heard"]);
        assert_eq!(v["steady"], false, "clear {}", v["clear"]);
    }

    #[test]
    fn hits_are_heard_where_they_are() {
        let truth = [0.8, 1.35, 2.9, 3.41, 5.02, 6.6, 7.13, 9.0];
        let mut hiss = noise();
        let pcm: Vec<i16> = (0..(10.0 * RATE) as usize).map(|i| {
            let t = i as f64 / RATE;
            let hit: f64 = truth.iter().filter(|h| t >= **h).map(|h| { let d = t - h; (-d * 22.0).exp() * ((d * 5200.0).sin() * 0.3 + (d * 2300.0).sin() * 0.3) }).sum();
            // wind and steps behind it
            let steps = { let d = t % 0.33; (-d * 25.0).exp() * (d * 700.0).sin() * 0.03 };
            ((hit + steps + hiss() * 0.02) * 24000.0) as i16
        }).collect();
        let found = find_hits(&pcm, RATE);
        let times: Vec<f64> = found.iter().map(|h| h.0).collect();
        let (worst, middle) = off(&times, &truth);
        println!("{} hits of {}, off by {middle:.1} ms, at most {worst:.1} ms", times.len(), truth.len());
        assert_eq!(times.len(), truth.len(), "{found:?}");
        assert!(worst < 5.0, "{worst}");
        assert!(find_hits(&vec![0; 50_000], RATE).is_empty());
        assert!(find_hits(&(0..50_000).map(|_| (hiss() * 5000.0) as i16).collect::<Vec<_>>(), RATE).is_empty());
    }

    #[test]
    fn a_preview_copy_is_made_again_only_for_a_change() {
        let look = |list: &[(&str, &str)]| -> BTreeMap<String, String> { list.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect() };
        // the names of copies that are already there
        assert_eq!(proxy_key("k", &look(&[])), "k-p2");
        assert_eq!(proxy_key("k", &look(&[("look.fov", "90")])), format!("k-p2-{}", &short_hash(r#"{"look.fov":"90"}"#)[..8]));
        let all = [
            look(&[]),
            look(&[("cast.0.who", "Steve"), ("cast.0.name", "Sam")]),
            look(&[("cast.0.who", "Steve"), ("cast.0.name", "Tom")]),
            look(&[("cast.0.who", "Steve"), ("cast.0.hide", "true")]),
            look(&[("cast.hide", "mobs")]),
        ];
        let keys: std::collections::HashSet<String> = all.iter().map(|l| proxy_key("k", l)).collect();
        assert_eq!(keys.len(), all.len());
        // the look words of a job stay what they were
        assert_eq!(game_look(&all[1]), game_look(&all[0]));
    }

    #[test]
    fn project_names_stay_in_the_folder() {
        assert_eq!(project_file("../../x").unwrap().parent().unwrap(), project_dir());
        assert!(project_file("  ").is_err());
    }
}
