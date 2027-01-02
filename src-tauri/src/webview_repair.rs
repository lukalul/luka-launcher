//! What the player sees when WebView2, the part of Windows that draws the launcher's window, cannot start: a plain
//! Windows message with a button that runs Microsoft's own repair. Without it the launcher closed without a word.
//! Nothing here may need a web page or a Tauri window.

#![cfg_attr(not(windows), allow(dead_code))]

use std::path::{Component, Path, PathBuf};

/// WebView2's own id in Microsoft's updater.
const WEBVIEW_ID: &str = "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
/// Where Microsoft offers the installer.
pub const PAGE: &str = "https://developer.microsoft.com/microsoft-edge/webview2/";

/// How this PC can repair WebView2.
#[derive(Debug, PartialEq, Clone)]
pub struct Repair {
    pub program: PathBuf,
    pub args: String,
    /// Installed for the whole PC: Windows asks for permission.
    pub admin: bool,
}

/// What the message offers.
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Offer {
    /// A repair command is there and was not tried in this round.
    Repair,
    /// The repair ran and WebView2 still does not start.
    StillBroken,
    /// No repair command on this PC: WebView2 is most likely not installed.
    Missing,
}

/// The repair command from the "ModifyPath" text in the registry, or None when it is anything else than Microsoft's
/// updater (MicrosoftEdgeUpdate.exe directly in `updater_dir`) asked to handle WebView2.
pub fn repair_from(modify_path: &str, updater_dir: &Path, admin: bool) -> Option<Repair> {
    let rest = modify_path.strip_prefix('"')?;
    let end = rest.find('"')?;
    let program = &rest[..end];
    let args = rest[end + 1..].trim();
    let path = Path::new(program);
    if path.components().any(|c| matches!(c, Component::CurDir | Component::ParentDir)) {
        return None;
    }
    if !path.file_name()?.to_str()?.eq_ignore_ascii_case("MicrosoftEdgeUpdate.exe") {
        return None;
    }
    if !same_path(path.parent()?, updater_dir) {
        return None;
    }
    if !args.split_whitespace().any(|w| w.eq_ignore_ascii_case("/install")) {
        return None;
    }
    let needle = format!("appguid={WEBVIEW_ID}").to_ascii_lowercase();
    if !args.to_ascii_lowercase().contains(&needle) {
        return None;
    }
    Some(Repair { program: PathBuf::from(program), args: args.to_string(), admin })
}

fn same_path(a: &Path, b: &Path) -> bool {
    let mut a = a.components();
    let mut b = b.components();
    loop {
        match (a.next(), b.next()) {
            (None, None) => return true,
            (Some(x), Some(y)) => {
                if !x.as_os_str().to_string_lossy().eq_ignore_ascii_case(&y.as_os_str().to_string_lossy()) {
                    return false;
                }
            }
            _ => return false,
        }
    }
}

pub fn offer_for(repair: Option<&Repair>, tried: bool) -> Offer {
    if tried {
        Offer::StillBroken
    } else if repair.is_some() {
        Offer::Repair
    } else {
        Offer::Missing
    }
}

/// The message's text and the label of its first button; the second button is always "Close".
pub fn wording(offer: Offer) -> (&'static str, &'static str) {
    match offer {
        Offer::Repair => (
            "luka can't open its window because Microsoft WebView2 is damaged on this PC.\n\nThe repair takes about a minute. Windows asks for permission. luka opens again afterwards.",
            "Repair WebView2",
        ),
        Offer::StillBroken => (
            "luka still can't open its window.\n\nRestart your PC and open luka again. If that does not help, install Microsoft WebView2 from Microsoft's page.",
            "Open download page",
        ),
        Offer::Missing => (
            "luka needs Microsoft WebView2 to draw its window, and it is missing.\n\nInstall Microsoft WebView2 from Microsoft's page, then open luka again.",
            "Open download page",
        ),
    }
}

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn wide_path(p: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    p.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn read_modify_path(root: windows_sys::Win32::System::Registry::HKEY, flags: windows_sys::Win32::System::Registry::REG_SAM_FLAGS) -> Option<String> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::*;
    let key = wide(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Microsoft EdgeWebView");
    let name = wide("ModifyPath");
    let mut hkey: HKEY = std::ptr::null_mut();
    let ret = unsafe { RegOpenKeyExW(root, key.as_ptr(), 0, flags, &mut hkey) };
    if ret != ERROR_SUCCESS {
        return None;
    }
    let mut kind: REG_VALUE_TYPE = 0;
    let mut size: u32 = 0;
    let ret = unsafe { RegQueryValueExW(hkey, name.as_ptr(), std::ptr::null(), &mut kind, std::ptr::null_mut(), &mut size) };
    if ret != ERROR_SUCCESS || kind != REG_SZ || size == 0 || size > 1 << 20 {
        unsafe { RegCloseKey(hkey) };
        return None;
    }
    let mut buf = vec![0u16; (size as usize + 1) / 2];
    let mut got = size;
    let ret = unsafe { RegQueryValueExW(hkey, name.as_ptr(), std::ptr::null(), &mut kind, buf.as_mut_ptr() as *mut u8, &mut got) };
    unsafe { RegCloseKey(hkey) };
    if ret != ERROR_SUCCESS {
        return None;
    }
    let len = (got as usize / 2).min(buf.len());
    let text = String::from_utf16_lossy(&buf[..len]);
    Some(text.trim_end_matches('\0').to_string())
}

#[cfg(windows)]
fn registry_repair() -> Option<Repair> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY};
    if let Some(dir) = std::env::var_os("ProgramFiles(x86)") {
        let dir = PathBuf::from(dir).join("Microsoft").join("EdgeUpdate");
        if let Some(text) = read_modify_path(HKEY_LOCAL_MACHINE, KEY_READ | KEY_WOW64_32KEY) {
            if let Some(r) = repair_from(&text, &dir, true) {
                if r.program.is_file() {
                    return Some(r);
                }
            }
        }
    }
    if let Some(dir) = std::env::var_os("LOCALAPPDATA") {
        let dir = PathBuf::from(dir).join("Microsoft").join("EdgeUpdate");
        if let Some(text) = read_modify_path(HKEY_CURRENT_USER, KEY_READ) {
            if let Some(r) = repair_from(&text, &dir, false) {
                if r.program.is_file() {
                    return Some(r);
                }
            }
        }
    }
    None
}

#[cfg(windows)]
fn find_repair() -> Option<Repair> {
    #[cfg(debug_assertions)]
    if let Some(p) = std::env::var_os("LUKA_TEST_WEBVIEW_REPAIR") {
        if !p.is_empty() {
            return Some(Repair { program: PathBuf::from(p), args: String::new(), admin: false });
        }
    }
    registry_repair()
}

#[cfg(windows)]
enum Ran {
    Cancelled,
    Failed(String),
    Code(u32),
}

#[cfg(windows)]
fn run_repair(r: &Repair) -> Ran {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_CANCELLED, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
    use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let verb = wide(if r.admin { "runas" } else { "open" });
    let program = wide_path(&r.program);
    let args = if r.args.is_empty() { None } else { Some(wide(&r.args)) };
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS;
    info.lpVerb = verb.as_ptr();
    info.lpFile = program.as_ptr();
    info.lpParameters = args.as_ref().map(|a| a.as_ptr()).unwrap_or(std::ptr::null());
    info.nShow = SW_SHOWNORMAL;
    let ok = unsafe { ShellExecuteExW(&mut info) };
    if ok == 0 {
        let err = unsafe { GetLastError() };
        if err == ERROR_CANCELLED {
            return Ran::Cancelled;
        }
        return Ran::Failed(format!("ShellExecuteExW error {err}"));
    }
    let process = info.hProcess;
    if process.is_null() {
        return Ran::Failed("no process handle".into());
    }
    let waited = unsafe { WaitForSingleObject(process, INFINITE) };
    let mut code: u32 = 0;
    let got = unsafe { GetExitCodeProcess(process, &mut code) };
    unsafe { CloseHandle(process) };
    if waited != WAIT_OBJECT_0 {
        return Ran::Failed(format!("wait failed ({waited})"));
    }
    if got == 0 {
        return Ran::Failed("could not read the exit code".into());
    }
    Ran::Code(code)
}

#[cfg(windows)]
fn open_page() {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let verb = wide("open");
    let page = wide(PAGE);
    let r = unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), page.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
    if (r as isize) <= 32 {
        crate::util::log(&format!("window view: could not open the WebView2 page ({})", r as isize));
    }
}

#[cfg(windows)]
fn restart() -> ! {
    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(e) => {
            crate::util::log(&format!("window view: could not find luka to start it again ({e})"));
            std::process::exit(1);
        }
    };
    match std::process::Command::new(exe).env("LUKA_WEBVIEW_REPAIRED", "1").spawn() {
        Ok(_) => std::process::exit(0),
        Err(e) => {
            crate::util::log(&format!("window view: could not start luka again ({e})"));
            std::process::exit(1);
        }
    }
}

/// Shows the message and runs the repair or opens the download page. Never returns.
#[cfg(windows)]
pub fn offer(error: &str) -> ! {
    crate::util::log(&format!("window view: WebView2 cannot start: {error}"));
    let repair = find_repair();
    let mut tried = std::env::var("LUKA_WEBVIEW_REPAIRED").map(|v| v == "1").unwrap_or(false);
    loop {
        let offer = offer_for(repair.as_ref(), tried);
        let (text, label) = wording(offer);
        let result = rfd::MessageDialog::new()
            .set_title("luka")
            .set_description(text)
            .set_level(rfd::MessageLevel::Error)
            .set_buttons(rfd::MessageButtons::OkCancelCustom(label.to_string(), "Close".to_string()))
            .show();
        let pressed = matches!(&result, rfd::MessageDialogResult::Custom(s) if s == label);
        if !pressed {
            std::process::exit(1);
        }
        if offer != Offer::Repair {
            open_page();
            std::process::exit(1);
        }
        let Some(r) = repair.as_ref() else {
            std::process::exit(1);
        };
        match run_repair(r) {
            Ran::Cancelled => {
                crate::util::log("window view: WebView2 repair was not allowed (permission refused)");
            }
            Ran::Failed(why) => {
                crate::util::log(&format!("window view: WebView2 repair could not run: {why}"));
                tried = true;
            }
            Ran::Code(code) => {
                crate::util::log(&format!("window view: WebView2 repair ended with code {code}"));
                if code == 0 {
                    restart();
                }
                tried = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIR: &str = r"C:\Program Files (x86)\Microsoft\EdgeUpdate";
    const ARGS: &str = "/install appguid={F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}&appname=Microsoft%20Edge%20WebView&needsadmin=true&repairtype=windowsonlinerepair /installsource core";

    fn from(text: &str) -> Option<Repair> {
        repair_from(text, Path::new(DIR), true)
    }

    #[test]
    fn microsofts_command_is_taken_apart() {
        let r = from(&format!("\"{DIR}\\MicrosoftEdgeUpdate.exe\" {ARGS}")).expect("the usual text");
        assert_eq!(r, Repair { program: Path::new(DIR).join("MicrosoftEdgeUpdate.exe"), args: ARGS.into(), admin: true });
        // Windows does not care about upper and lower case
        let r = repair_from(&format!("\"{}\\microsoftedgeupdate.EXE\" {}", DIR.to_lowercase(), ARGS.to_lowercase()), Path::new(DIR), false).expect("other case");
        assert!(!r.admin);
    }

    #[test]
    fn nothing_else_is_ever_run() {
        for text in [
            "".to_string(),
            "\"".to_string(),
            format!("\"{DIR}\\MicrosoftEdgeUpdate.exe\""),                       // no arguments
            format!("{DIR}\\MicrosoftEdgeUpdate.exe {ARGS}"),                    // no quotes: ambiguous with spaces
            format!("\"C:\\Users\\someone\\MicrosoftEdgeUpdate.exe\" {ARGS}"),         // another folder
            format!("\"{DIR}\\..\\evil\\MicrosoftEdgeUpdate.exe\" {ARGS}"),      // out of the folder
            format!("\"{DIR}\\sub\\MicrosoftEdgeUpdate.exe\" {ARGS}"),           // below the folder
            format!("\"{DIR}\\cmd.exe\" {ARGS}"),                                // another program
            format!("\"{DIR}\\MicrosoftEdgeUpdate.exe\" /uninstall"),            // another job
            format!("\"{DIR}\\MicrosoftEdgeUpdate.exe\" /install appguid={{56EB18F8-B008-4CBD-B6D2-8C97FE7E9062}}"), // another app
            format!("\"{DIR}\\MicrosoftEdgeUpdate.exe\" /uninstall {{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}}"),
        ] {
            assert_eq!(from(&text), None, "{text}");
        }
    }

    #[test]
    fn the_offer_follows_what_was_tried() {
        let r = Repair { program: PathBuf::from("x"), args: String::new(), admin: true };
        assert_eq!(offer_for(Some(&r), false), Offer::Repair);
        assert_eq!(offer_for(Some(&r), true), Offer::StillBroken);
        assert_eq!(offer_for(None, false), Offer::Missing);
        assert_eq!(offer_for(None, true), Offer::StillBroken);
    }

    #[test]
    fn every_message_names_webview2_and_says_what_to_do() {
        for (offer, button) in [(Offer::Repair, "Repair WebView2"), (Offer::StillBroken, "Open download page"), (Offer::Missing, "Open download page")] {
            let (text, label) = wording(offer);
            assert!(text.contains("WebView2"), "{text}");
            assert_eq!(label, button);
        }
        assert!(wording(Offer::StillBroken).0.contains("Restart your PC"));
    }
}
