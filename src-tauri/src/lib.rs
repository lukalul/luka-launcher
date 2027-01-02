//! luka launcher (Tauri). The window is the web UI in `../src`; everything that touches files, the network or the game
//! runs here and talks to the UI through the commands below and a few events:
//!
//! - `progress` `{status, fraction, phase}`: install and start progress (`phase`: idle, preparing, running)
//! - `game-log` `[lines]`: launcher and game output in batches (secrets already taken out)
//! - `notice` `{problem, after}`: a plain-words message that does not stop anything
//! - `ms-code` `{code, url}`, `ms-status` text: Microsoft sign-in

mod accounts;
mod axolotl;
mod bans;
mod branches;
mod dev;
mod diagnosis;
pub mod editor;
mod editor_app;
mod game;
mod idek;
mod lukaapi;
mod install;
mod linux;
mod manifest;
mod msauth;
mod news;
mod otherclients;
mod props;
mod report;
mod scrub;
mod selfupdate;
mod servers;
mod settings;
mod settingsync;
mod skins;
mod util;
mod versions;
mod warm;
mod webview_guard;
mod webview_repair;

use serde::Serialize;
use serde_json::Value;
use settings::Settings;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use util::Res;
use versions::GameVersion;

#[derive(Default)]
struct AppState {
    busy: AtomicBool,
    ms_cancel: Arc<AtomicBool>,
    manifest: Mutex<Option<Value>>,
    log: Arc<Mutex<Vec<String>>>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ProgressEvent {
    status: String,
    fraction: f64,
    phase: &'static str,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Notice {
    problem: diagnosis::Problem,
    after: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PlayResult {
    status: String,
    problem: Option<diagnosis::Problem>,
    after: Option<String>,
    crash: Option<String>,
    offer_logs: bool,
    /// Vulkan could not start and Normal is saved now: the window starts the game once more.
    switched: bool,
}

fn emit_progress(app: &AppHandle, status: &str, fraction: f64, phase: &'static str) {
    let _ = app.emit("progress", ProgressEvent { status: status.into(), fraction, phase });
}

/// A line for the window's log box (batched by the flusher) and for launcher.log.
fn log_line(state: &AppState, line: &str, to_file: bool) {
    if to_file {
        util::log(line);
    }
    state.log.lock().unwrap().push(scrub::clean(line));
}

/// Sends buffered log lines to the window every 200 ms while `running` holds.
fn start_log_flusher(app: AppHandle, buffer: Arc<Mutex<Vec<String>>>, running: Arc<AtomicBool>) {
    std::thread::spawn(move || loop {
        let alive = running.load(Ordering::SeqCst);
        let batch: Vec<String> = std::mem::take(&mut *buffer.lock().unwrap());
        if !batch.is_empty() {
            let _ = app.emit("game-log", batch);
        }
        if !alive {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    });
}

// ---------------------------------------------------------------- info, settings, update list

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AppInfo {
    version: String,
    root: String,
    total_memory_mb: u64,
    vulkan_present: bool,
    gpu: String,
    seen_changelog: String,
    java_launcher_present: bool,
    /// 1.21.11 is offered (dev::offer_1211): the About page then credits its Vulkan renderer.
    offer_1211: bool,
    /// Started by the Java launcher right after it moved this player here (`--moved`): a one-time welcome.
    moved: bool,
}

/// The skin of a Microsoft account as a data: URL (None: offline account, no skin, or Mojang down with no copy).
#[tauri::command]
async fn account_skin(uuid: String) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || skins::skin(&uuid)).await.ok().flatten()
}

#[tauri::command]
async fn app_info() -> AppInfo {
    tauri::async_runtime::spawn_blocking(|| {
        let root = util::root();
        AppInfo {
            version: env!("CARGO_PKG_VERSION").into(),
            root: root.display().to_string(),
            total_memory_mb: util::total_memory_mb(),
            vulkan_present: diagnosis::vulkan_driver_present(),
            gpu: diagnosis::gpu_name(),
            seen_changelog: Settings::load().seen_changelog(),
            java_launcher_present: root.parent().map(|p| p.join("app/luka-launcher.jar").is_file()).unwrap_or(false),
            offer_1211: dev::offer_1211(),
            moved: std::env::args().any(|a| a == "--moved"),
        }
    })
    .await
    .unwrap()
}

#[tauri::command]
fn get_settings() -> settings::SettingsView {
    settings::view()
}

#[tauri::command]
fn set_setting(key: String, value: String) -> Res<settings::SettingsView> {
    settings::set_from_ui(&key, &value)?;
    Ok(settings::view())
}

#[tauri::command]
fn java_args_warning(text: String) -> String {
    settings::java_args_warning(&text)
}

/// Asks luka's API whether the selected account has idek early access (the version list then shows or hides "idek").
#[tauri::command]
async fn refresh_idek_access() -> Res<bool> {
    tauri::async_runtime::spawn_blocking(idek::refresh_access).await.map_err(|e| e.to_string())?
}

/// Asks luka's API which branches the selected account has (the settings then list them).
#[tauri::command]
async fn refresh_branches() -> Res<()> {
    tauri::async_runtime::spawn_blocking(branches::refresh).await.map_err(|e| e.to_string())?
}

/// The saved list at once (no network), so the window has versions and notes while the fresh one loads.
#[tauri::command]
fn cached_manifest() -> Option<manifest::ManifestView> {
    manifest::load_cached().map(|m| manifest::view(&m, true))
}

#[tauri::command]
async fn load_manifest(state: tauri::State<'_, AppState>) -> Res<manifest::ManifestView> {
    let loaded = tauri::async_runtime::spawn_blocking(manifest::load).await.map_err(|e| e.to_string())??;
    let view = manifest::view(&loaded.json, loaded.from_cache);
    *state.manifest.lock().unwrap() = Some(loaded.json);
    Ok(view)
}

/// The picture of one note on the News page, as a `data:` address.
#[tauri::command]
async fn news_picture(version: String, note: u64, state: tauri::State<'_, AppState>) -> Res<String> {
    let fresh = state.manifest.lock().unwrap().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let list = fresh.or_else(manifest::load_cached).ok_or("No update list yet")?;
        news::load(&list, &version, note)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Picks the version the next Play starts: offered by the list, or already installed earlier.
#[tauri::command]
fn choose_version(id: String, state: tauri::State<'_, AppState>) -> Res<settings::SettingsView> {
    if id == idek::ID {
        if !idek::offered() {
            return Err("idek is for testers only".into());
        }
        settings::set_from_ui("mcVersion", idek::ID)?;
        return Ok(settings::view());
    }
    let v = GameVersion::known(&id).ok_or("Unknown Minecraft version")?;
    let offered = v.primary()
        || state.manifest.lock().unwrap().as_ref().or(manifest::load_cached().as_ref()).map(|m| m["versions"][v.id].is_object()).unwrap_or(false)
        || v.home(util::root()).join("installed.json").is_file();
    if !offered {
        return Err(format!("luka for Minecraft {} is not out yet.", v.id));
    }
    settings::set_from_ui("mcVersion", v.id)?;
    Ok(settings::view())
}

/// Vulkan is refused (with the reason) on a PC without a Vulkan driver.
#[tauri::command]
fn choose_renderer(value: String) -> Result<settings::SettingsView, diagnosis::Problem> {
    if value == "vulkan" && !diagnosis::vulkan_driver_present() {
        let why = diagnosis::vulkan_unsupported();
        util::log(&format!("{}: {}", why.title, why.help));
        return Err(why);
    }
    settings::set_from_ui("renderer", &value).map_err(|e| diagnosis::Problem { title: e, help: String::new(), vulkan: false })?;
    Ok(settings::view())
}

/// Updates this launcher from the list's `nextLauncher` entry (see selfupdate.rs): download, hash check, then the
/// installer runs as a silent update and starts the new launcher; this one closes. Never while a game or install runs.
#[tauri::command]
async fn update_launcher(app: AppHandle, state: tauri::State<'_, AppState>) -> Res<String> {
    if state.busy.swap(true, Ordering::SeqCst) {
        return Err("luka is busy".into());
    }
    let manifest = state.manifest.lock().unwrap().clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let m = manifest.ok_or("The update list is not loaded yet")?;
        if selfupdate::available(&m).is_none() {
            return Err("This launcher is up to date".to_string());
        }
        selfupdate::start(&m)
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    state.busy.store(false, Ordering::SeqCst);
    match &result {
        Ok(version) => {
            util::log(&format!("launcher update to {version} started; closing"));
            let app2 = app.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(800));
                app2.exit(0);
            });
        }
        Err(e) => util::log(&format!("launcher update failed: {e}")),
    }
    result
}

// ---------------------------------------------------------------- accounts

#[tauri::command]
fn list_accounts() -> Res<Vec<accounts::AccountView>> {
    accounts::ensure_one(&Settings::load().username())?;
    accounts::list()
}

#[tauri::command]
fn select_account(kind: String, uuid: String) -> Res<Vec<accounts::AccountView>> {
    accounts::select(&kind, &uuid)?;
    accounts::list()
}

#[tauri::command]
fn remove_account(kind: String, uuid: String) -> Res<Vec<accounts::AccountView>> {
    accounts::remove(&kind, &uuid)?;
    accounts::list()
}

#[tauri::command]
fn undo_remove_account(kind: String, uuid: String) -> Res<Vec<accounts::AccountView>> {
    accounts::undo_remove(&kind, &uuid)?;
    accounts::list()
}

#[tauri::command]
fn add_offline_account(name: String) -> Res<Vec<accounts::AccountView>> {
    accounts::add_offline(&name)?;
    bans::note();
    accounts::list()
}

#[derive(Serialize, Clone)]
struct MsCode {
    code: String,
    url: String,
}

/// Microsoft sign-in: emits `ms-code` with the code to enter, waits, saves the account.
#[tauri::command]
async fn microsoft_sign_in(app: AppHandle, state: tauri::State<'_, AppState>) -> Res<Vec<accounts::AccountView>> {
    let cancel = state.ms_cancel.clone();
    cancel.store(false, Ordering::SeqCst);
    tauri::async_runtime::spawn_blocking(move || {
        let s = Settings::load();
        let live = s.ms_live_flow();
        let auth = msauth::Auth::new(s.ms_client_id(), live);
        if auth.has_window_flow() {
            match sign_in_window(&app, &auth, &cancel) {
                Ok(session) => {
                    accounts::add_microsoft(&session.name, &session.uuid, &session.refresh_token)?;
                    bans::note();
                    return accounts::list();
                }
                Err(WindowSignIn::Failed(e)) => return Err(e),
                Err(WindowSignIn::NoWindow(e)) => util::log(&format!("sign-in window could not open ({e}), using a code")),
            }
        }
        let app2 = app.clone();
        let session = auth.sign_in(
            |code, url| {
                let _ = app2.emit("ms-code", MsCode { code: code.into(), url: url.into() });
                // with the default app the page opens with the code filled in; other apps are refused that shortcut
                let page = if live { format!("{url}?otc={code}") } else { url.to_string() };
                let _ = tauri_plugin_opener::open_url(page, None::<&str>);
            },
            &|text| {
                let _ = app.emit("ms-status", text.to_string());
            },
            &cancel,
        )?;
        accounts::add_microsoft(&session.name, &session.uuid, &session.refresh_token)?;
        bans::note();
        accounts::list()
    })
    .await
    .map_err(|e| e.to_string())?
}

enum WindowSignIn {
    /// The window could not be made: sign in with a code instead.
    NoWindow(String),
    Failed(String),
}

/// Microsoft's sign-in page in a launcher window (see `msauth::Auth::authorize_url` for why not microsoft.com/link).
/// The window gets no launcher commands (capabilities only cover "main"); it is watched until Microsoft sends it to
/// `DESKTOP_REDIRECT`, which is never loaded.
fn sign_in_window(app: &AppHandle, auth: &msauth::Auth, cancel: &AtomicBool) -> Result<msauth::Session, WindowSignIn> {
    use std::sync::mpsc;
    const LABEL: &str = "microsoft";
    if let Some(old) = app.get_webview_window(LABEL) {
        let _ = old.destroy();
    }
    let url: tauri::Url = auth.authorize_url().parse().map_err(|e| WindowSignIn::NoWindow(format!("{e}")))?;
    let (tx, rx) = mpsc::channel::<Option<String>>();
    let (on_nav, on_load) = (tx.clone(), tx.clone());
    let done = |u: &str| u.starts_with(msauth::DESKTOP_REDIRECT);
    let window = tauri::WebviewWindowBuilder::new(app, LABEL, tauri::WebviewUrl::External(url))
        .title("Sign in with Microsoft")
        .inner_size(520.0, 680.0)
        .center()
        .incognito(true)
        .on_navigation(move |u| {
            if done(u.as_str()) {
                let _ = on_nav.send(Some(u.to_string()));
                return false;
            }
            true
        })
        .on_page_load(move |_, payload| {
            if done(payload.url().as_str()) {
                let _ = on_load.send(Some(payload.url().to_string()));
            }
        })
        .build()
        .map_err(|e| WindowSignIn::NoWindow(e.to_string()))?;
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::Destroyed = event {
            let _ = tx.send(None);
        }
    });
    util::log("sign-in: Microsoft window opened");
    let _ = app.emit("ms-status", "Sign in in the Microsoft window that opened".to_string());
    let redirect = loop {
        if cancel.load(Ordering::SeqCst) {
            let _ = window.destroy();
            return Err(WindowSignIn::Failed("Sign-in cancelled".into()));
        }
        match rx.recv_timeout(Duration::from_millis(150)) {
            Ok(Some(u)) => break u,
            Ok(None) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                util::log("sign-in window: closed by the player");
                return Err(WindowSignIn::Failed("You closed Microsoft's window before signing in. Press Try again.".into()));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    };
    let _ = window.destroy();
    let app2 = app.clone();
    auth.sign_in_redirect(&redirect, &move |text| {
        let _ = app2.emit("ms-status", text.to_string());
    })
    .map_err(WindowSignIn::Failed)
}

#[tauri::command]
fn cancel_microsoft_sign_in(state: tauri::State<'_, AppState>) {
    state.ms_cancel.store(true, Ordering::SeqCst);
}

// ---------------------------------------------------------------- play

/// Update check, install or mod sync, sign-in, then the game; waits for it to close and explains a failure.
#[tauri::command]
async fn play(app: AppHandle, state: tauri::State<'_, AppState>, server: Option<String>) -> Res<PlayResult> {
    if server.as_deref().is_some_and(|s| !servers::valid(s)) {
        return Err("That is not a server address".into());
    }
    if state.busy.swap(true, Ordering::SeqCst) {
        return Err("luka is already getting ready".into());
    }
    let log = state.log.clone();
    let running = Arc::new(AtomicBool::new(true));
    start_log_flusher(app.clone(), log.clone(), running.clone());
    let app2 = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let st = app2.state::<AppState>();
        let out = run_play(&app2, &st, server.as_deref());
        if let Err(e) = &out {
            log_line(&st, &format!("ERROR: {e}"), true);
        }
        out
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    running.store(false, Ordering::SeqCst);
    state.busy.store(false, Ordering::SeqCst);
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
    }
    emit_progress(&app, "", 0.0, "idle");
    result
}

/// The chosen branch's list on top of the public one, and the account that has the branch.
fn open_branch(app: &AppHandle, st: &AppState, branch: &branches::Branch, public: Value) -> Res<(Value, game::Identity)> {
    let id = identity(&Settings::load(), &|t| emit_progress(app, t, 0.01, "preparing"))?;
    // a public branch (overlay) also answers offline accounts: no sign-in, the API serves it to everyone
    let token = if id.user_type == "msa" || lukaapi::local() {
        emit_progress(app, "Signing in to luka", 0.02, "preparing");
        lukaapi::sign_in(&id)?
    } else {
        String::new()
    };
    let list = match branches::list(&branch.id, &token) {
        Err(e) if e == branches::NO_ACCESS => {
            branches::refused(&id.uuid, &branch.id);
            return Err(format!("This account no longer has {}. Press Play to start the normal version.", branch.name));
        }
        other => other.map_err(|e| format!("{e}. To play without {}, pick Normal under Branch.", branch.name))?,
    };
    log_line(st, &format!("Branch {} {}", branch.id, util::s(&list["version"])), true);
    Ok((branches::merged(public, &list), id))
}

/// The account comes along when a branch needed it signed in already.
fn prepare_files(app: &AppHandle, st: &AppState, repair: bool) -> Res<(GameVersion, Option<game::Identity>)> {
    let root = util::root();
    let progress = |status: &str, f: f64| emit_progress(app, status, f, "preparing");
    progress("Checking for updates", 0.005);
    let loaded = manifest::load()?;
    if loaded.from_cache {
        log_line(st, "Could not reach client.luka.wtf; using the update list saved in the last day", true);
    }
    *st.manifest.lock().unwrap() = Some(loaded.json.clone());
    let (manifest, id) = match branches::chosen() {
        Some(b) => open_branch(app, st, &b, loaded.json).map(|(list, id)| (list, Some(id)))?,
        None => (loaded.json, None),
    };
    let settings = Settings::load();
    let v = GameVersion::of(&settings.version_id());
    if !v.primary() && !manifest["versions"][v.id].is_object() && !v.home(root).join("installed.json").is_file() {
        return Err(format!("luka for Minecraft {} is not out yet. Pick 1.8.9 to play.", v.id));
    }
    let retired = install::retire_mods(root, &v);
    if retired > 0 {
        log_line(st, &format!("Removed {retired} retired mod(s)"), true);
    }
    if settings.renderer() == "vulkan" && !diagnosis::vulkan_driver_present() {
        settings::set_from_ui("renderer", "normal")?;
        let why = diagnosis::vulkan_unsupported();
        log_line(st, &format!("This PC has no Vulkan driver, using the Normal renderer. {}", why.help), true);
        let _ = app.emit("notice", Notice { problem: why, after: Some("luka started the game with the Normal renderer.".into()) });
    }
    let settings = Settings::load();
    let renderer = settings.renderer();
    if renderer == "vulkan" && !settings.renderer_saved() {
        // saved at the first Play, so a later change of the default moves nobody; who played on Normal until now is told
        let played_before = install::is_installed(root, &v);
        settings::set_from_ui("renderer", renderer)?;
        log_line(st, "No renderer was picked yet, using Vulkan", true);
        if played_before {
            let _ = app.emit("vulkan-default", ());
        }
    }
    let p: &(dyn Fn(&str, f64) + Sync) = &progress;
    if repair || !install::is_installed(root, &v) {
        install::install(root, &v, &manifest, renderer, repair, p)?;
    } else {
        install::sync_mods(root, &v, &manifest, renderer, false, p)?;
    }
    Ok((v, id))
}

fn run_play(app: &AppHandle, st: &AppState, server: Option<&str>) -> Res<PlayResult> {
    warm::stop();
    bans::check(util::root())?;
    if Settings::load().version_id() == idek::ID {
        return run_idek(app, st);
    }
    let root = util::root();
    // The sign-in takes one to three seconds of waiting for Microsoft: it runs while the files are checked. A branch signs
    // in by itself, and on a first install the download may take longer than the sign-in should be old.
    let early = (branches::chosen().is_none() && install::is_installed(root, &GameVersion::of(&Settings::load().version_id())))
        .then(|| std::thread::spawn(|| identity(&Settings::load(), &|_| {})));
    let (v, signed_in) = prepare_files(app, st, false)?;
    let settings = Settings::load();
    // Settings changed in the other games (luka 1.7.10 / 1.8.9, idek) come along.
    settingsync::before_play(&settings.version_id());
    let id = match (signed_in, early) {
        (Some(id), _) => id,
        (None, Some(early)) => {
            emit_progress(app, "Signing in", 0.97, "preparing");
            early.join().map_err(|_| "The sign-in stopped. Press Play again.".to_string())??
        }
        (None, None) => identity(&settings, &|t| emit_progress(app, t, 0.01, "preparing"))?,
    };
    let java = install::find_usable_runtime(root).ok_or("Java is missing. Press Play again to download it.")?;
    let progress = |status: &str, f: f64| emit_progress(app, status, f, "preparing");
    let logf = |line: &str| log_line(st, line, true);
    let mut prepared = game::prepare(root, &v, &settings, &id, &java, &progress, &logf)?;
    if let Some(s) = server {
        game::join(&mut prepared.command, &v, s);
    }
    let warm_home = v.home(root);
    let warm_clone = (!v.modern).then(|| prepared.command.clone());
    let mut cache_used = false;
    if !v.modern {
        warm::apply(&mut prepared.command, &warm_home);
        cache_used = prepared.command.iter().any(|a| a.starts_with("-XX:AOTCache="));
    }
    log_line(st, &format!("Command: {}", game::printable(&prepared.command, &id.access_token)), true);
    if std::env::var("LUKA_NEXT_AUTOTEST").as_deref() == Ok("dryrun") {
        return Ok(PlayResult { status: "Dry run: the command is in launcher.log".into(), problem: None, after: None, crash: None, offer_logs: false, switched: false });
    }
    let buffer = st.log.clone();
    let on_line: Arc<dyn Fn(String) + Send + Sync> = Arc::new(move |line| buffer.lock().unwrap().push(line));
    let started = util::now_ms();
    let running = game::start(&prepared, on_line, settings.on_launch() != "close")?;
    emit_progress(app, "Playing", 1.0, "running");
    match settings.on_launch().as_str() {
        "hide" => {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.hide();
            }
        }
        "close" => {
            // like the Java launcher: the launcher's work is done once the game runs
            util::log("Game started; closing the launcher (Settings: when the game starts, close)");
            std::thread::sleep(Duration::from_millis(500));
            app.exit(0);
        }
        _ => {}
    }
    let (code, tail) = running.wait();
    let elapsed = util::now_ms().saturating_sub(started);
    scrub::scrub_game_folder(&prepared.game_dir); // a Java crash file lists the whole command line, token included
    log_line(st, &format!("Game closed (exit code {code})"), true);
    if !v.modern {
        if code != 0 && elapsed < 45_000 && cache_used {
            warm::spoiled(&warm_home);
        } else if code == 0 {
            if let Some(clone) = warm_clone {
                let mods = prepared.game_dir.join("mods");
                std::thread::spawn(move || warm::make(clone, warm_home, mods));
            }
        }
    }
    Ok(after_game(st, &prepared.game_dir, code, &tail, started))
}

/// The account to start with: a Microsoft one refreshed (its token for this start), an offline name as is.
/// One at a time: each refresh replaces the saved login the next one needs.
fn identity(settings: &Settings, say: &dyn Fn(&str)) -> Res<game::Identity> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    accounts::ensure_one(&settings.username())?;
    let account = accounts::selected()?.ok_or("Add an account under Accounts first")?;
    if !account.microsoft() {
        return Ok(game::Identity { name: account.name.clone(), uuid: account.uuid.clone(), access_token: "0".into(), user_type: "legacy".into() });
    }
    say("Signing in");
    let auth = msauth::Auth::new(settings.ms_client_id(), settings.ms_live_flow());
    let session = auth.refresh(&account.refresh, say)?;
    accounts::update_microsoft(&account.uuid, &session.name, &session.refresh_token)?;
    Ok(game::Identity { name: session.name, uuid: session.uuid, access_token: session.access_token, user_type: "msa".into() })
}

/// Play with idek (idek.rs): the account signed in to luka's API (Mojang proof), idek.exe brought to the API's
/// current early-access build, then started with the account and luka's 1.8.9 files.
fn run_idek(app: &AppHandle, st: &AppState) -> Res<PlayResult> {
    let root = util::root();
    let progress = |status: &str, f: f64| emit_progress(app, status, f, "preparing");
    let settings = Settings::load();
    let id = identity(&settings, &|t| progress(t, 0.01))?;
    progress("Signing in to luka", 0.02);
    let token = lukaapi::sign_in(&id)?;
    let p: &(dyn Fn(&str, f64) + Sync) = &progress;
    let exe = match idek::install(root, &token, p) {
        Err(e) if e == idek::NOT_TESTER => {
            idek::refused(&id.uuid);
            settings::set_from_ui("mcVersion", "1.8.9")?;
            return Err(e);
        }
        other => other?,
    };
    settingsync::before_play(idek::ID);
    let prepared = game::Prepared { command: idek::command(root, &exe, &id), game_dir: idek::dir(root), env: vec![] };
    log_line(st, &format!("Command: {}", game::printable(&prepared.command, &id.access_token)), true);
    if std::env::var("LUKA_NEXT_AUTOTEST").as_deref() == Ok("dryrun") {
        return Ok(PlayResult { status: "Dry run: the command is in launcher.log".into(), problem: None, after: None, crash: None, offer_logs: false, switched: false });
    }
    let buffer = st.log.clone();
    let on_line: Arc<dyn Fn(String) + Send + Sync> = Arc::new(move |line| buffer.lock().unwrap().push(line));
    let running = game::start(&prepared, on_line, settings.on_launch() != "close")?;
    emit_progress(app, "Playing", 1.0, "running");
    if settings.on_launch() == "hide" {
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.hide();
        }
    } else if settings.on_launch() == "close" {
        util::log("idek started; closing the launcher (Settings: when the game starts, close)");
        std::thread::sleep(Duration::from_millis(500));
        app.exit(0);
    }
    let (code, _tail) = running.wait();
    log_line(st, &format!("idek closed (exit code {code})"), true);
    let status = if code == 0 { "Game closed".to_string() } else { format!("idek stopped (exit code {code}); its log is client.log in {}", idek::log_place()) };
    Ok(PlayResult { status, problem: None, after: None, crash: None, offer_logs: false, switched: false })
}

/// What the closed game means: a clean close, a known problem in plain words, a Vulkan start failure (switch to
/// Normal), Windows blocking the renderer, or a crash that offers Send logs.
fn after_game(st: &AppState, game_dir: &std::path::Path, code: i32, tail: &str, started: u128) -> PlayResult {
    let settings = Settings::load();
    if code != 0 || diagnosis::crash_of(game_dir, code, started).is_some() {
        report::keep_console(tail, &settings.renderer(), code);
    }
    let blocked = code != 0 && diagnosis::is_windows_blocked(game_dir, started);
    let early = if code != 0 && !blocked { diagnosis::explain(game_dir, started, tail) } else { None };
    let quick = util::now_ms().saturating_sub(started) < 45_000;
    if code != 0 && settings.renderer() == "vulkan" && quick && !game::game_got_going(game_dir) && early.as_ref().map(|p| p.vulkan).unwrap_or_else(|| !diagnosis::crashed_elsewhere(game_dir, started)) {
        let switched = settings::set_from_ui("renderer", "normal").is_ok(); // not saved: a new start would fail the same way
        let why = if blocked { diagnosis::windows_blocked() } else { early.unwrap_or_else(diagnosis::vulkan_start_failed) };
        log_line(st, &format!("{}: {}", why.title, why.help), true);
        return PlayResult {
            status: format!("{}, so luka switched to Normal", why.title),
            after: switched.then(|| "luka starts the game again with the Normal renderer.".into()),
            problem: Some(why),
            crash: None,
            offer_logs: false,
            switched,
        };
    }
    if blocked {
        return PlayResult { status: "Windows blocked a game file".into(), problem: Some(diagnosis::windows_blocked()), after: None, crash: None, offer_logs: false, switched: false };
    }
    let crash = diagnosis::crash_of(game_dir, code, started);
    let why = if crash.is_some() { early } else { None };
    if let Some(c) = &crash {
        log_line(st, &format!("The game crashed ({c})"), true);
    }
    if let Some(w) = &why {
        log_line(st, &format!("{}: {}", w.title, w.help), true);
        return PlayResult { status: format!("{} - see the log", w.title), problem: why, after: None, crash, offer_logs: true, switched: false };
    }
    let own_args = !settings.java_args_text().is_empty();
    if code != 0 && own_args {
        log_line(st, "The game stopped with Java arguments from Settings in use: clear them if it keeps happening.", true);
    }
    let status = if code == 0 && crash.is_none() {
        "Game closed".to_string()
    } else {
        format!("Exit code {code}.{}", if own_args { " If it keeps happening, clear Java arguments in Settings." } else { "" })
    };
    PlayResult { status, problem: None, after: None, offer_logs: crash.is_some(), crash, switched: false }
}

/// Repair: the same install, hashing every file it has a hash for.
#[tauri::command]
async fn repair(app: AppHandle, state: tauri::State<'_, AppState>) -> Res<String> {
    if state.busy.swap(true, Ordering::SeqCst) {
        return Err("luka is busy".into());
    }
    let running = Arc::new(AtomicBool::new(true));
    start_log_flusher(app.clone(), state.log.clone(), running.clone());
    let app2 = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let st = app2.state::<AppState>();
        let r = prepare_files(&app2, &st, true).map(|(v, _)| format!("Minecraft {} and luka's files are repaired", v.id));
        if let Err(e) = &r {
            log_line(&st, &format!("Repair failed: {e}"), true);
        }
        r
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    running.store(false, Ordering::SeqCst);
    state.busy.store(false, Ordering::SeqCst);
    emit_progress(&app, "", 0.0, "idle");
    result
}

// ---------------------------------------------------------------- logs, folders, links

#[tauri::command]
fn log_parts() -> Vec<(String, String)> {
    report::PARTS.iter().map(|(k, l)| (k.to_string(), l.to_string())).collect()
}

/// Builds the report without sending it (what would go, and its size).
#[tauri::command]
async fn preview_logs(parts: Vec<String>) -> Res<report::Built> {
    tauri::async_runtime::spawn_blocking(move || report::build("", &parts).map(|(_, b)| b)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn send_logs(note: String, parts: Vec<String>, crash: bool) -> Res<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (zip, built) = report::build(&note, &parts)?;
        util::log(&format!("Send logs: {} file(s), {} bytes", built.files.len(), built.bytes));
        let id = report::send(zip, crash)?;
        util::log(&format!("Send logs: report {id}"));
        Ok(id)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn open_folder(which: String) -> Res<()> {
    let root = util::root();
    let path = match which.as_str() {
        "game" if Settings::load().version_id() == idek::ID => idek::data_dir(),
        "game" => GameVersion::of(&Settings::load().version_id()).home(root).join("game"),
        "launcher" => root.to_path_buf(),
        _ => return Err("Unknown folder".into()),
    };
    std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
    tauri_plugin_opener::open_path(path, None::<&str>).map_err(|e| e.to_string())
}

/// Opens the video editor: this same program started again with `--editor`, so it stays when the launcher closes.
#[tauri::command]
fn open_editor(recording: Option<String>) -> Res<()> {
    editor_app::open(recording.as_deref())
}

/// The servers saved in the chosen version (none for idek, which has a list of its own).
#[tauri::command]
async fn saved_servers() -> Vec<servers::SavedServer> {
    tauri::async_runtime::spawn_blocking(|| {
        let id = Settings::load().version_id();
        if id == idek::ID { vec![] } else { servers::saved(&GameVersion::of(&id).home(util::root()).join("game")) }
    })
    .await
    .unwrap_or_default()
}

/// Other Minecraft folders on this PC with something to bring over.
#[tauri::command]
async fn other_clients() -> Vec<otherclients::Found> {
    tauri::async_runtime::spawn_blocking(otherclients::find).await.unwrap_or_default()
}

/// Brings controls and options, servers, resource packs and HUD settings from one of them into luka. Not while the game runs: it
/// writes its own options when it closes.
#[tauri::command]
async fn bring_over(state: tauri::State<'_, AppState>, path: String, options: bool, servers: bool, packs: bool, mods: bool) -> Res<otherclients::Brought> {
    if state.busy.swap(true, Ordering::SeqCst) {
        return Err("Close the game first".into());
    }
    let out = tauri::async_runtime::spawn_blocking(move || otherclients::bring(&path, otherclients::Want { options, servers, packs, mods })).await.map_err(|e| e.to_string()).and_then(|r| r);
    state.busy.store(false, Ordering::SeqCst);
    out
}

/// Every recording, newest first. What is not known yet about a file is worked out after the answer; `recordings-read`
/// says when.
#[tauri::command]
async fn recordings(app: AppHandle) -> Res<Vec<editor::Take>> {
    tauri::async_runtime::spawn_blocking(move || {
        editor::takes(move || {
            let _ = app.emit("recordings-read", ());
        })
    })
    .await
    .map_err(|e| e.to_string())
}

/// Opens a link in the browser; only luka's own pages and the sign-in pages.
#[tauri::command]
fn open_link(url: String) -> Res<()> {
    const ALLOWED: &[&str] = &[
        "https://luka.wtf",
        "https://client.luka.wtf",
        "https://github.com/lukalul/",
        "https://www.microsoft.com/link",
        "https://microsoft.com/link",
        "https://login.live.com/",
        "https://www.minecraft.net/",
    ];
    if !ALLOWED.iter().any(|a| url.starts_with(a)) {
        return Err("That link is not one luka opens".into());
    }
    tauri_plugin_opener::open_url(url, None::<&str>).map_err(|e| e.to_string())
}

/// Test hooks for scripted runs (never set for players): `LUKA_NEXT_PAGE` opens a screen, `LUKA_NEXT_AUTOTEST=play`
/// presses Play once the window is up, `LUKA_NEXT_DEMO` puts the window in a state for screenshots (see README).
#[tauri::command]
fn dev_hooks() -> (Option<String>, Option<String>, Option<String>) {
    (std::env::var("LUKA_NEXT_PAGE").ok(), std::env::var("LUKA_NEXT_AUTOTEST").ok(), std::env::var("LUKA_NEXT_DEMO").ok())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(target_os = "linux")]
    linux::before_the_window();
    if editor_app::wanted() {
        return editor_app::run();
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            app_info,
            get_settings,
            set_setting,
            java_args_warning,
            cached_manifest,
            load_manifest,
            news_picture,
            refresh_idek_access,
            refresh_branches,
            choose_version,
            choose_renderer,
            list_accounts,
            select_account,
            remove_account,
            undo_remove_account,
            add_offline_account,
            microsoft_sign_in,
            cancel_microsoft_sign_in,
            play,
            repair,
            log_parts,
            preview_logs,
            send_logs,
            open_folder,
            open_link,
            update_launcher,
            open_editor,
            saved_servers,
            other_clients,
            bring_over,
            recordings,
            account_skin,
            dev_hooks
        ])
        .setup(|app| {
            selfupdate::clean_old_copy();
            if let Ok(t) = std::fs::read_to_string(util::root().join("launcher.log")) {
                if crate::scrub::clean(&t) != t {
                    crate::scrub::scrub_file(&util::root().join("launcher.log"));
                }
            }
            util::log(&format!("luka launcher (next) {} started, folder {}", env!("CARGO_PKG_VERSION"), util::root().display()));
            bans::note();
            #[cfg(target_os = "linux")]
            linux::menu_entry();
            // luka (2026-12-05): the window is made here instead of from tauri.conf.json ("create": false), so it can
            // draw without the graphics card after WebView2's GPU process kept dying (webview_guard.rs)
            let config = app.config().app.windows.iter().find(|w| w.label == "main").cloned().ok_or("no main window in tauri.conf.json")?;
            let mut builder = tauri::WebviewWindowBuilder::from_config(app.handle(), &config)?;
            if webview_guard::software() {
                util::log("window view: drawing without the graphics card (webview-no-gpu)");
                builder = builder.additional_browser_args(&format!("{} --disable-gpu", webview_guard::DEFAULT_ARGS));
            }
            #[cfg(windows)]
            let window = builder.build().unwrap_or_else(|e| webview_repair::offer(&e.to_string()));
            #[cfg(not(windows))]
            let window = builder.build()?;
            webview_guard::watch(&window);
            // luka (2026-12-06): the window starts hidden and the page shows it after its first paint (no white flash).
            // On Linux WebKitGTK never paints a hidden window, so that first paint never came and the launcher ran
            // with no window at all: show it at once there; the dark window background
            // (#0C0910) covers the moment before the page draws.
            #[cfg(target_os = "linux")]
            {
                let _ = window.show();
            }
            // and on every system: if the page has not shown the window after a few seconds (a script error, a stuck
            // view), show it anyway so the player is never left with a launcher that runs without a window
            let late = window.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(4));
                if !late.is_visible().unwrap_or(true) {
                    util::log("window: the page had not shown the window after 4 s; showing it");
                    let _ = late.show();
                }
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running the luka launcher");
}
