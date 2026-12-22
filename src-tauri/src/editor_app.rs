//! The editor as a program of its own (`luka --editor`), and the recording encoder on the command line
//! (`luka --encode in.sfr out.mp4`), which works like ffmpeg: it starts luka hidden, shows progress and exits.

use crate::editor::{self, media, queue};
use crate::util::{self, Res};
use crate::webview_guard;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use tauri::{Emitter, Manager};

fn has(flag: &str) -> bool {
    std::env::args().any(|a| a == flag)
}

pub fn wanted() -> bool {
    has("--editor") || has("--encode")
}

/// Opens the editor, with a new project from this recording when one is given.
pub fn open(recording: Option<&str>) -> Res<()> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut c = std::process::Command::new(exe);
    c.arg("--editor").arg("--home").arg(util::root());
    if let Some(r) = recording {
        c.arg("--open").arg(r);
    }
    c.spawn().map(|_| ()).map_err(|e| format!("The editor could not open: {e}"))
}

#[tauri::command]
async fn editor_call(name: String, args: Value) -> Res<Value> {
    tauri::async_runtime::spawn_blocking(move || editor::call(&name, args)).await.map_err(|e| e.to_string())?
}

/// The system's own open and save windows.
#[tauri::command]
async fn editor_pick(app: tauri::AppHandle, kind: String, name: Option<String>, folder: Option<String>) -> Res<Vec<String>> {
    use tauri_plugin_dialog::DialogExt;
    tauri::async_runtime::spawn_blocking(move || {
        let mut d = app.dialog().file();
        if let Some(f) = folder.filter(|f| !f.is_empty()) {
            let _ = std::fs::create_dir_all(&f);
            d = d.set_directory(f);
        }
        let text = |p: tauri_plugin_dialog::FilePath| p.into_path().map(|p| p.display().to_string()).ok();
        Ok(match kind.as_str() {
            "save" => d.set_file_name(name.unwrap_or_default()).add_filter("Video", &["mp4"]).blocking_save_file().and_then(text).into_iter().collect(),
            "skin" => d.add_filter("Minecraft skin", &["png"]).blocking_pick_file().and_then(text).into_iter().collect(),
            "folder" => d.blocking_pick_folder().and_then(text).into_iter().collect(),
            _ => d
                .add_filter("Videos, sound, pictures and recordings", &["sfr", "mp4", "mov", "mkv", "webm", "avi", "m4v", "mp3", "wav", "ogg", "flac", "m4a", "aac", "opus", "png", "jpg", "jpeg", "webp", "bmp"])
                .add_filter("All files", &["*"])
                .blocking_pick_files()
                .unwrap_or_default()
                .into_iter()
                .filter_map(text)
                .collect(),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Shows a finished video in its folder, or plays it.
#[tauri::command]
fn editor_reveal(path: String, play: bool) -> Res<()> {
    let p = PathBuf::from(&path);
    let video = p.extension().map(|e| e.eq_ignore_ascii_case("mp4") || e.eq_ignore_ascii_case("png")).unwrap_or(false);
    if !p.is_file() || !video {
        return Err("That file is not there any more".into());
    }
    if play { tauri_plugin_opener::open_path(p, None::<&str>).map_err(|e| e.to_string()) } else { tauri_plugin_opener::reveal_item_in_dir(p).map_err(|e| e.to_string()) }
}

pub fn run() {
    if has("--encode") {
        std::process::exit(encode());
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![editor_call, editor_pick, editor_reveal])
        .setup(|app| {
            util::log(&format!("luka editor {} started, folder {}", env!("CARGO_PKG_VERSION"), util::root().display()));
            #[cfg(target_os = "linux")]
            crate::linux::menu_entry();
            let handle = app.handle().clone();
            editor::start(Box::new(move |name, v| {
                let _ = handle.emit(name, v);
            }))?;
            if has("--headless") {
                return Ok(()); // developer builds: the page runs in an ordinary browser
            }
            let mut b = tauri::WebviewWindowBuilder::new(app, "editor", tauri::WebviewUrl::App("editor.html".into()))
                .title("luka editor")
                .inner_size(1440.0, 860.0)
                .min_inner_size(1060.0, 640.0)
                .center()
                .decorations(false)
                .shadow(true)
                .visible(false)
                .background_color(tauri::window::Color(12, 9, 16, 255))
                // its own profile: a second program cannot share one that runs with other switches
                .data_directory(util::root().join("webview-editor"));
            let mut switches = format!("{} --autoplay-policy=no-user-gesture-required", webview_guard::DEFAULT_ARGS);
            if webview_guard::software() {
                switches += " --disable-gpu";
            }
            b = b.additional_browser_args(&switches);
            let w = b.build()?;
            #[cfg(target_os = "linux")]
            let _ = w.show();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(4));
                if !w.is_visible().unwrap_or(true) {
                    let _ = w.show();
                }
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while running the luka editor")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                let _ = app.webview_windows();
                queue::shutdown();
            }
        });
}

/// `--encode in.sfr out.mp4 [--from s] [--to s] [--size 1920x1080] [--fps 60] [--blur 1] [--scale 1] [--speed 1] [--quality 18]
/// [--codec h264|hevc|av1] [--hide hud,hand,chat,...]`
fn encode() -> i32 {
    let args: Vec<String> = std::env::args().collect();
    let at = args.iter().position(|a| a == "--encode").unwrap();
    let opt = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let num = |name: &str, or: f64| opt(name).and_then(|v| v.parse::<f64>().ok()).unwrap_or(or);
    let (Some(input), Some(out)) = (args.get(at + 1), args.get(at + 2)) else {
        eprintln!("luka --encode recording.sfr video.mp4 [--from s] [--to s] [--size 1920x1080] [--fps 60] [--blur 1] [--scale 1] [--speed 1] [--quality 18] [--codec h264|hevc|av1] [--hide hud,hand,chat]");
        return 2;
    };
    let run = || -> Res<()> {
        editor::start(Box::new(|_, _| {}))?;
        let path = std::path::absolute(input).map_err(|e| e.to_string())?;
        let info = editor::sfr::read(&path)?;
        let size = opt("--size").unwrap_or("1920x1080".into());
        let (w, h) = size.split_once('x').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))).ok_or("--size looks like 1920x1080")?;
        let mut look = std::collections::BTreeMap::new();
        for x in opt("--hide").unwrap_or_default().split(',').filter(|x| !x.is_empty()) {
            look.insert(format!("hide.{x}"), "true".to_string());
        }
        let fps = num("--fps", 60.0) as u32;
        let work = queue::GameWork {
            recording: path, mc: info.mc, start: num("--from", 0.0), end: num("--to", info.duration).min(info.duration), speed: num("--speed", 1.0), width: w, height: h, fps,
            subframes: num("--blur", 1.0) as u32, shutter: num("--shutter", 1.0), scale: num("--scale", 1.0) as u32, encoder: media::game_args(&opt("--codec").unwrap_or("h264".into()), num("--quality", 18.0) as u32, fps * 2, has("--fast")),
            look: editor::game_look(&look),
        };
        let seconds = (work.end - work.start) / work.speed;
        println!("{input}: Minecraft {}, {:.1} s -> {out} ({w}x{h}, {fps} fps)", work.mc, info.duration);
        let began = std::time::Instant::now();
        let id = queue::add("render", input, "", &std::path::absolute(out).map_err(|e| e.to_string())?, queue::EXPORT, queue::Work::Game(work));
        let mut said = String::new();
        queue::wait(id, &AtomicBool::new(false), &mut |v| {
            let line = if v.message.is_empty() { format!("{:3.0} %  {}", v.progress * 100.0, v.seconds_left.map(|s| format!("{s:.0} s left")).unwrap_or_default()) } else { v.message.clone() };
            if line != said {
                println!("[{:6.1}] {line}", began.elapsed().as_secs_f64());
                said = line;
            }
        })?;
        println!("done: {seconds:.1} s of video in {:.1} s", began.elapsed().as_secs_f64());
        Ok(())
    };
    let r = run();
    queue::shutdown();
    match r {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}
