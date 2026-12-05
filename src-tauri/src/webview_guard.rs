//! luka (2026-12-05): keeps the window from staying black when WebView2's helper processes die.
//!
//! A player's launcher showed Ready and then turned black (only the window's background colour) a few seconds after
//! every start; pressing Play straight away still worked. That is what is left when WebView2's GPU or page process
//! exits: nothing in the launcher noticed, so nothing drew the page again. Now:
//! - every failure goes to launcher.log ("window view: ...") and the page is reloaded (the UI reads its state back
//!   from this side, so a reload loses nothing but an open dialog);
//! - when the GPU process has died twice in one run, the marker file `webview-no-gpu` is written in luka's folder and
//!   the launcher restarts itself (if nothing is running) drawing without the graphics card (`--disable-gpu`); later
//!   starts keep doing that. Deleting the file, or `LUKA_WEBVIEW_GPU=1`, goes back to the graphics card;
//!   `LUKA_WEBVIEW_GPU=0` forces the fallback (for testing);
//! - if WebView2's main process dies, the page cannot come back, so the launcher restarts itself (if nothing is
//!   running).

use crate::util;
use std::sync::atomic::{AtomicU32, Ordering};
use tauri::{AppHandle, Manager};

const MARKER: &str = "webview-no-gpu";
/// wry's own default arguments, kept when the fallback adds --disable-gpu (setting arguments replaces wry's)
pub const DEFAULT_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection";

static GPU_FAILS: AtomicU32 = AtomicU32::new(0);

/// Whether the window should draw without the graphics card this run.
pub fn software() -> bool {
    match std::env::var("LUKA_WEBVIEW_GPU").ok().as_deref() {
        Some("1") => false,
        Some("0") => true,
        _ => util::root().join(MARKER).exists(),
    }
}

fn busy(app: &AppHandle) -> bool {
    app.try_state::<crate::AppState>().map(|s| s.busy.load(Ordering::SeqCst)).unwrap_or(false)
}

fn restart(app: &AppHandle, why: &str) {
    if busy(app) {
        util::log(&format!("window view: {why}; not restarting while luka is busy"));
        return;
    }
    util::log(&format!("window view: {why}; restarting the launcher"));
    app.restart();
}

#[cfg(windows)]
pub fn watch(window: &tauri::WebviewWindow) {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use webview2_com::ProcessFailedEventHandler;

    let app = window.app_handle().clone();
    let result = window.with_webview(move |webview| {
        let core = match unsafe { webview.controller().CoreWebView2() } {
            Ok(core) => core,
            Err(e) => {
                util::log(&format!("window view: cannot watch its processes ({e})"));
                return;
            }
        };
        let app = app.clone();
        let handler = ProcessFailedEventHandler::create(Box::new(move |sender: Option<ICoreWebView2>, args: Option<ICoreWebView2ProcessFailedEventArgs>| {
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            if let Some(args) = args.as_ref() {
                let _ = unsafe { args.ProcessFailedKind(&mut kind) };
            }
            let name = match kind {
                COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED => "main process exited",
                COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED => "page process exited",
                COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE => "page process not responding",
                COREWEBVIEW2_PROCESS_FAILED_KIND_GPU_PROCESS_EXITED => "GPU process exited",
                _ => "a helper process exited",
            };
            util::log(&format!("window view: {name} (kind {}){}", kind.0, if software() { ", drawing without the graphics card" } else { "" }));
            if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED {
                restart(&app, "the page cannot come back");
                return Ok(());
            }
            if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_GPU_PROCESS_EXITED {
                let fails = GPU_FAILS.fetch_add(1, Ordering::SeqCst) + 1;
                if fails >= 2 && !software() {
                    let _ = std::fs::write(util::root().join(MARKER), "WebView2's GPU process kept exiting; delete this file to draw with the graphics card again\n");
                    restart(&app, "GPU process exited twice, from now on drawing without the graphics card");
                }
            }
            if let Some(sender) = sender {
                match unsafe { sender.Reload() } {
                    Ok(()) => util::log("window view: page reloaded"),
                    Err(e) => util::log(&format!("window view: reload failed ({e})")),
                }
            }
            Ok(())
        }));
        let mut token = 0i64;
        if let Err(e) = unsafe { core.add_ProcessFailed(&handler, &mut token) } {
            util::log(&format!("window view: cannot watch its processes ({e})"));
        }
    });
    if let Err(e) = result {
        util::log(&format!("window view: cannot reach WebView2 ({e})"));
    }
}

#[cfg(not(windows))]
pub fn watch(_window: &tauri::WebviewWindow) {}
