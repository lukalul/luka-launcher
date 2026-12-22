//! What only Linux needs: WebKitGTK's drawing on NVIDIA cards, the entry in the desktop's program menu, the folder for
//! videos, the graphics card's name and programs that run in the background. The parts that read or write text are
//! compiled everywhere, so their tests run on every system.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use crate::util;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------- the window

/// WebKitGTK's DMABUF drawing does not work with NVIDIA's own driver: the window stays empty, or the program ends with
/// "Error 71 (Protocol error)" on Wayland. Has to run before any thread or window starts. A value that is already set
/// stays, an empty one too.
#[cfg(target_os = "linux")]
pub fn before_the_window() {
    const OFF: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";
    if std::env::var_os(OFF).is_none() && Path::new("/proc/driver/nvidia/version").exists() {
        std::env::set_var(OFF, "1");
    }
}

// ---------------------------------------------------------------- background work

/// Runs the program with a lower priority (`nice` 10), and everything it starts too.
#[cfg(target_os = "linux")]
pub fn in_background(c: &mut std::process::Command) {
    use std::os::unix::process::CommandExt;
    extern "C" {
        fn nice(by: std::ffi::c_int) -> std::ffi::c_int;
    }
    // SAFETY: nice only makes a system call, which is allowed between fork and exec
    unsafe {
        c.pre_exec(|| {
            nice(10);
            Ok(())
        });
    }
}

// ---------------------------------------------------------------- the program menu

/// Writes the menu entry when it is missing or says something else (the program was moved). The entry starts luka with
/// its usual folder, so a start with another folder leaves it alone. Problems only go to the log.
#[cfg(target_os = "linux")]
pub fn menu_entry() {
    let test = cfg!(debug_assertions) || std::env::args().any(|a| a == "--headless") || std::env::var_os("LUKA_NEXT_AUTOTEST").is_some();
    if test || !util::usual_root() {
        return;
    }
    let Ok(program) = std::env::current_exe() else { return };
    match data_home().ok_or("no home folder".to_string()).and_then(|d| write_entry(&program, &d.join("applications"))) {
        Ok(Some(file)) => util::log(&format!("menu entry written: {}", file.display())),
        Ok(None) => {}
        Err(e) => util::log(&format!("menu entry not written: {e}")),
    }
}

fn data_home() -> Option<PathBuf> {
    let absolute = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    absolute("XDG_DATA_HOME").or_else(|| absolute("HOME").map(|h| h.join(".local/share")))
}

/// The file it wrote, or None when the entry was right already.
fn write_entry(program: &Path, applications: &Path) -> util::Res<Option<PathBuf>> {
    if !program.is_file() {
        return Err(format!("{} is not there any more", program.display()));
    }
    let path = program.to_str().filter(|p| !p.contains(char::is_control)).ok_or("the program's path has characters a menu entry cannot hold")?;
    // GTK names the window (app_id, WM_CLASS) after the program's file; desktops look for an entry of that name
    let name = util::file_name(program);
    let plain = name.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    let file = applications.join(format!("{}.desktop", if plain { &name } else { "luka" }));
    let icon = program.with_file_name("luka.png");
    let text = entry_text(path, icon.to_str().filter(|_| icon.is_file()), &name);
    if std::fs::read(&file).is_ok_and(|old| old == text.as_bytes()) {
        return Ok(None);
    }
    util::write_atomic(&file, text.as_bytes())?;
    Ok(Some(file))
}

fn entry_text(program: &str, icon: Option<&str>, window: &str) -> String {
    let run = exec_word(program);
    let icon = icon.map(|i| format!("Icon={}\n", value(i))).unwrap_or_default();
    format!(
        "[Desktop Entry]\nType=Application\nName=luka launcher\nComment=Installs, updates and starts luka, a Minecraft client\n\
         Exec={run}\nTryExec={}\n{icon}Terminal=false\nCategories=Game;\nKeywords=minecraft;replay;\nStartupWMClass={}\nActions=editor;\n\n\
         [Desktop Action editor]\nName=Replay editor\nExec={run} --editor\n",
        value(program),
        value(window)
    )
}

/// Text as a value of a .desktop file.
fn value(s: &str) -> String {
    s.replace('\\', "\\\\")
}

/// A path as one word of an Exec line: quoted, with the characters a shell would act on escaped and % doubled, then
/// escaped once more as any value.
fn exec_word(s: &str) -> String {
    let mut word = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '`' | '$' | '\\' => word.extend(['\\', c]),
            '%' => word.push_str("%%"),
            _ => word.push(c),
        }
    }
    word.push('"');
    value(&word)
}

// ---------------------------------------------------------------- the videos folder

/// The desktop's folder for videos, which has another name in other languages; None when there is none.
#[cfg(target_os = "linux")]
pub fn videos() -> Option<PathBuf> {
    let home = std::env::var("HOME").ok()?;
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| Path::new(&home).join(".config"));
    let set = std::env::var("XDG_VIDEOS_DIR").ok().and_then(|v| user_dir(&v, &home));
    set.or_else(|| videos_in(&std::fs::read_to_string(config.join("user-dirs.dirs")).ok()?, &home))
}

/// The videos folder a `user-dirs.dirs` file names: lines such as `XDG_VIDEOS_DIR="$HOME/Videos"`, the last one counts.
fn videos_in(file: &str, home: &str) -> Option<PathBuf> {
    let line = file.lines().rev().find_map(|l| l.trim().strip_prefix("XDG_VIDEOS_DIR")?.trim_start().strip_prefix('='))?;
    let mut text = String::new();
    let mut chars = line.trim().strip_prefix('"')?.chars();
    loop {
        match chars.next()? {
            '"' => break,
            '\\' => text.push(chars.next()?),
            c => text.push(c),
        }
    }
    user_dir(&text, home)
}

/// `$HOME/...` or a full path. The home folder itself means "no such folder" there.
fn user_dir(text: &str, home: &str) -> Option<PathBuf> {
    let home = home.trim_end_matches('/');
    let full = match text.strip_prefix("$HOME") {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("{home}{rest}"),
        Some(_) => return None,
        None => text.to_string(),
    };
    let full = full.trim_end_matches('/');
    (full.starts_with('/') && full != home).then(|| PathBuf::from(full))
}

// ---------------------------------------------------------------- the graphics card

/// The graphics cards' names ("" when unknown), several joined with " / ": from `lspci` where it is installed, else the
/// maker and the card's number from the kernel.
pub fn gpu_name() -> String {
    for program in ["lspci", "/usr/sbin/lspci", "/sbin/lspci"] {
        if let Ok(out) = util::quiet_command(program).arg("-mm").output() {
            let names = cards_of_lspci(&String::from_utf8_lossy(&out.stdout));
            if !names.is_empty() {
                return names;
            }
        }
    }
    cards_in(Path::new("/sys/class/drm"))
}

fn joined(names: impl Iterator<Item = String>) -> String {
    let mut all: Vec<String> = vec![];
    for n in names {
        if !all.contains(&n) {
            all.push(n);
        }
    }
    all.join(" / ")
}

/// Lines such as `01:00.0 "VGA compatible controller" "NVIDIA Corporation" "GA104 [GeForce RTX 3070]" -ra1 ...`.
fn cards_of_lspci(text: &str) -> String {
    joined(text.lines().filter_map(|l| {
        let mut quoted = l.split('"').skip(1).step_by(2);
        let (class, maker, card) = (quoted.next()?, quoted.next()?, quoted.next()?);
        if !["VGA compatible controller", "3D controller", "Display controller"].contains(&class) {
            return None;
        }
        let maker = if maker.contains("NVIDIA") {
            "NVIDIA"
        } else if maker.contains("[AMD") || maker.starts_with("Advanced Micro Devices") {
            "AMD"
        } else if maker.starts_with("Intel") {
            "Intel"
        } else {
            maker
        };
        // the name people know stands in the brackets after the chip's
        let known = card.rsplit_once('[').and_then(|(_, n)| n.strip_suffix(']')).unwrap_or(card);
        Some(if known.starts_with("Device ") { format!("{maker} graphics card ({known})") } else { format!("{maker} {known}") })
    }))
}

/// The cards in /sys/class/drm: folders `card0`, `card1` ... (`card0-HDMI-A-1` is a socket of one).
fn cards_in(drm: &Path) -> String {
    let mut cards: Vec<PathBuf> = std::fs::read_dir(drm)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| util::file_name(p).strip_prefix("card").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())))
        .collect();
    cards.sort();
    let id = |p: &Path, what: &str| std::fs::read_to_string(p.join("device").join(what)).ok();
    joined(cards.iter().filter_map(|p| card_of_ids(&id(p, "vendor")?, &id(p, "device")?)))
}

/// `0x10de` and `0x2484` as "NVIDIA graphics card (10de:2484)".
fn card_of_ids(vendor: &str, device: &str) -> Option<String> {
    let number = |s: &str| u32::from_str_radix(s.trim().trim_start_matches("0x"), 16).ok();
    let (v, d) = (number(vendor)?, number(device)?);
    let maker = match v {
        0x10de => "NVIDIA ",
        0x1002 | 0x1022 => "AMD ",
        0x8086 => "Intel ",
        0x15ad => "VMware ",
        0x80ee => "VirtualBox ",
        0x1af4 | 0x1b36 | 0x1234 => "QEMU ",
        _ => "",
    };
    Some(format!("{maker}graphics card ({v:04x}:{d:04x})"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_entry_text() {
        let t = entry_text("/home/a b/luka-launcher/luka", Some("/home/a b/luka-launcher/luka.png"), "luka");
        assert!(t.starts_with("[Desktop Entry]\nType=Application\nName=luka launcher\n"));
        for line in [
            "Exec=\"/home/a b/luka-launcher/luka\"",
            "TryExec=/home/a b/luka-launcher/luka",
            "Icon=/home/a b/luka-launcher/luka.png",
            "StartupWMClass=luka",
            "Actions=editor;",
            "[Desktop Action editor]",
            "Exec=\"/home/a b/luka-launcher/luka\" --editor",
        ] {
            assert!(t.lines().any(|l| l == line), "{line} is missing in\n{t}");
        }
        assert!(!entry_text("/luka", None, "luka").contains("Icon="));
    }

    #[test]
    fn exec_words_are_quoted() {
        // $ needs a backslash in the quotes, and that backslash one of its own as part of a value
        assert_eq!(exec_word("/a$b/luka"), r#""/a\\$b/luka""#);
        assert_eq!(exec_word("/100%/luka"), r#""/100%%/luka""#);
        assert_eq!(exec_word(r"/a\b"), r#""/a\\\\b""#);
        assert_eq!(exec_word("/a\"b"), r#""/a\\"b""#);
    }

    #[test]
    fn menu_entry_is_written_once() {
        let dir = std::env::temp_dir().join(format!("luka-menu-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("my programs")).unwrap();
        let (program, apps) = (dir.join("my programs/luka"), dir.join("share/applications"));
        assert!(write_entry(&program, &apps).is_err());
        std::fs::write(&program, "").unwrap();
        let file = write_entry(&program, &apps).unwrap().expect("written");
        assert_eq!(file, apps.join("luka.desktop"));
        assert!(!std::fs::read_to_string(&file).unwrap().contains("Icon="));
        assert_eq!(write_entry(&program, &apps).unwrap(), None);
        std::fs::write(dir.join("my programs/luka.png"), "").unwrap();
        assert!(write_entry(&program, &apps).unwrap().is_some());
        assert!(std::fs::read_to_string(&file).unwrap().contains("luka.png"));
        // a program with another name is another window name
        let other = dir.join("my programs/luka (1)");
        std::fs::write(&other, "").unwrap();
        assert_eq!(write_entry(&other, &apps).unwrap(), Some(file.clone()));
        assert!(std::fs::read_to_string(&file).unwrap().contains("StartupWMClass=luka (1)\n"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn videos_folder() {
        let dirs = |line: &str| videos_in(&format!("# made by xdg-user-dirs-update\nXDG_MUSIC_DIR=\"$HOME/Music\"\n{line}\n"), "/home/zoe");
        let path = |p: &str| Some(PathBuf::from(p));
        assert_eq!(dirs("XDG_VIDEOS_DIR=\"$HOME/Vidéos\""), path("/home/zoe/Vidéos"));
        assert_eq!(dirs("XDG_VIDEOS_DIR=\"/mnt/big disk/clips/\""), path("/mnt/big disk/clips"));
        assert_eq!(dirs("XDG_VIDEOS_DIR=\"$HOME/a \\\"b\\\" \\$c\""), path("/home/zoe/a \"b\" $c"));
        assert_eq!(dirs("XDG_VIDEOS_DIR=\"$HOME/old\"\nXDG_VIDEOS_DIR=\"$HOME/new\""), path("/home/zoe/new"));
        // the home folder itself: switched off
        assert_eq!(dirs("XDG_VIDEOS_DIR=\"$HOME/\""), None);
        assert_eq!(dirs("XDG_VIDEOS_DIR=\"$HOME\""), None);
        for odd in ["", "#XDG_VIDEOS_DIR=\"$HOME/x\"", "XDG_VIDEOS_DIR=Videos", "XDG_VIDEOS_DIR=\"Videos\"", "XDG_VIDEOS_DIR=\"$HOMER/x\"", "XDG_VIDEOS_DIR=\"$HOME/x"] {
            assert_eq!(dirs(odd), None, "{odd}");
        }
        assert_eq!(user_dir("/srv/v", "/home/zoe"), path("/srv/v"));
        assert_eq!(user_dir("", "/home/zoe"), None);
    }

    #[test]
    fn cards_from_lspci() {
        let text = "00:00.0 \"Host bridge\" \"Intel Corporation\" \"Device 4660\" -r02 \"\" \"\"\n\
                    00:02.0 \"VGA compatible controller\" \"Intel Corporation\" \"Alder Lake-P GT2 [Iris Xe Graphics]\" -r0c \"Dell\" \"Device 0b04\"\n\
                    01:00.0 \"3D controller\" \"NVIDIA Corporation\" \"GA104 [GeForce RTX 3070]\" -ra1 \"\" \"\"\n";
        assert_eq!(cards_of_lspci(text), "Intel Iris Xe Graphics / NVIDIA GeForce RTX 3070");
        assert_eq!(cards_of_lspci("03:00.0 \"VGA compatible controller\" \"Advanced Micro Devices, Inc. [AMD/ATI]\" \"Navi 22 [Radeon RX 6700/6700 XT]\" -rc1 \"\" \"\""), "AMD Radeon RX 6700/6700 XT");
        assert_eq!(cards_of_lspci("00:02.0 \"VGA compatible controller\" \"Intel Corporation\" \"HD Graphics 620\" -r02 \"\" \"\""), "Intel HD Graphics 620");
        assert_eq!(cards_of_lspci("01:00.0 \"VGA compatible controller\" \"NVIDIA Corporation\" \"Device 2c05\" -ra1 \"\" \"\""), "NVIDIA graphics card (Device 2c05)");
        assert_eq!(cards_of_lspci("nothing\n\"a\" \"b\""), "");
    }

    #[test]
    fn cards_from_ids() {
        assert_eq!(card_of_ids("0x10de\n", "0x2484\n").unwrap(), "NVIDIA graphics card (10de:2484)");
        assert_eq!(card_of_ids("0x1002", "0x73df").unwrap(), "AMD graphics card (1002:73df)");
        assert_eq!(card_of_ids("0x8086", "0x0046").unwrap(), "Intel graphics card (8086:0046)");
        assert_eq!(card_of_ids("0x1a03", "0x2000").unwrap(), "graphics card (1a03:2000)");
        assert!(card_of_ids("", "0x1").is_none());

        let dir = std::env::temp_dir().join(format!("luka-drm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (card, vendor, device) in [("card1", "0x10de\n", "0x2484\n"), ("card0", "0x8086\n", "0x46a6\n"), ("card0-HDMI-A-1", "0x8086\n", "0x1\n"), ("renderD128", "0x8086\n", "0x46a6\n")] {
            std::fs::create_dir_all(dir.join(card).join("device")).unwrap();
            std::fs::write(dir.join(card).join("device/vendor"), vendor).unwrap();
            std::fs::write(dir.join(card).join("device/device"), device).unwrap();
        }
        assert_eq!(cards_in(&dir), "Intel graphics card (8086:46a6) / NVIDIA graphics card (10de:2484)");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn background_programs_are_nice() {
        let own = |c: &mut std::process::Command| String::from_utf8(c.output().unwrap().stdout).unwrap().trim().parse::<i32>().unwrap();
        let before = own(&mut std::process::Command::new("nice"));
        let mut c = std::process::Command::new("nice");
        in_background(&mut c);
        assert_eq!(own(&mut c), (before + 10).min(19));
    }
}
