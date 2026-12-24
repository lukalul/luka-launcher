//! Bring settings over from another Minecraft folder on this PC (the Minecraft launcher, other clients, Prism,
//! CurseForge ...): controls and comfort options, the server list, and resource packs luka's versions can show. They all
//! write Minecraft's own files, so one reader does; AxolotlClient's own settings are read too (see `axolotl`). The other
//! folder is only read. luka's files that are changed are copied beside themselves first (`*.before-import`).

use crate::axolotl;
use crate::servers;
use crate::util::{self, Res};
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub name: String,
    pub path: String,
    /// When its options were last written (ms).
    pub used: u64,
    /// How many of its controls and options luka takes.
    pub options: usize,
    pub servers: usize,
    pub packs: usize,
    /// How many of luka's mods its own settings say something about.
    pub mods: usize,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct Brought {
    pub options: usize,
    pub servers: usize,
    pub packs: usize,
    pub mods: usize,
}

/// The parts to bring over.
#[derive(Clone, Copy)]
pub struct Want {
    pub options: bool,
    pub servers: bool,
    pub packs: bool,
    pub mods: bool,
}

const DEEPEST: usize = 5;
const MOST_FOLDERS: usize = 6000;
/// Folders that never hold a game folder and may be huge.
const SKIP: [&str; 17] = [
    "assets", "libraries", "versions", "saves", "logs", "mods", "resourcepacks", "shaderpacks", "screenshots", "config", "natives", "cache", "Cache",
    "node_modules", "crash-reports", "server-resource-packs", "runtime",
];

// ---- finding them ----

fn roots() -> Vec<PathBuf> {
    let var = |k: &str| std::env::var(k).ok().filter(|s| !s.is_empty()).map(PathBuf::from);
    let mut out = vec![];
    if let Some(a) = var("APPDATA") {
        for d in [".minecraft", ".feather", ".labymod", "PrismLauncher/instances", "PolyMC/instances", "MultiMC/instances", "ModrinthApp/profiles", "com.modrinth.theseus/profiles", "gdlauncher_next/instances", ".tlauncher", ".technic"] {
            out.push(a.join(d));
        }
        out.extend(one_client(&a));
    }
    if let Some(l) = var("LOCALAPPDATA") {
        out.extend(one_client(&l));
    }
    if let Some(h) = var("USERPROFILE").or_else(|| var("HOME")) {
        for d in [".lunarclient", "curseforge/minecraft/Instances", ".minecraft", ".local/share/PrismLauncher/instances", ".local/share/ModrinthApp/profiles", ".var/app/org.prismlauncher.PrismLauncher/data/PrismLauncher/instances", ".var/app/com.mojang.Minecraft/.minecraft", "Library/Application Support/minecraft", "Library/Application Support/PrismLauncher/instances"] {
            out.push(h.join(d));
        }
        for d in [".local/share", ".config", "Library/Application Support"] {
            out.extend(one_client(&h.join(d)));
        }
    }
    out
}

/// OneClient's folder is named after its maker or itself, depending on its version and the system.
fn is_one_client(name: &str) -> bool {
    let n = name.to_lowercase();
    ["polyfrost", "oneclient", "onelauncher"].iter().any(|k| n.contains(k))
}

/// OneClient's folders right inside this app data folder.
fn one_client(data: &Path) -> Vec<PathBuf> {
    let Ok(d) = std::fs::read_dir(data) else { return vec![] };
    let mut out: Vec<PathBuf> = d.flatten().map(|e| e.path()).filter(|p| p.is_dir() && p.file_name().is_some_and(|n| is_one_client(&n.to_string_lossy()))).collect();
    out.sort();
    out
}

/// Every folder under `roots` that holds an `options.txt` and is not luka's own.
fn folders(roots: &[PathBuf], own: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = vec![];
    let mut seen = HashSet::new();
    let mut left = MOST_FOLDERS;
    for r in roots {
        let mut next = vec![(r.clone(), 0)];
        while let Some((dir, depth)) = next.pop() {
            if left == 0 || dir.starts_with(own) {
                continue;
            }
            left -= 1;
            let Ok(entries) = std::fs::read_dir(&dir) else { continue };
            if dir.join("options.txt").is_file() && seen.insert(dir.canonicalize().unwrap_or_else(|_| dir.clone())) {
                out.push(dir.clone());
            }
            if depth == DEEPEST {
                continue;
            }
            for e in entries.flatten() {
                // links are not followed: they may lead anywhere, also back up
                if e.file_type().is_ok_and(|t| t.is_dir()) && !SKIP.contains(&e.file_name().to_string_lossy().as_ref()) {
                    next.push((e.path(), depth + 1));
                }
            }
        }
    }
    out
}

fn name_of(dir: &Path) -> String {
    let name = place_name(dir);
    if !dir.join("config/axolotlclient").is_dir() && !dir.join("config/AxolotlClient.json").is_file() {
        name
    } else if name.to_lowercase().contains("axolotl") {
        name
    } else if name.contains(": ") {
        format!("{name} (AxolotlClient)")
    } else {
        format!("{name} and AxolotlClient")
    }
}

fn place_name(dir: &Path) -> String {
    let parts: Vec<String> = dir.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    let after = |what: &str| parts.iter().position(|p| p.eq_ignore_ascii_case(what)).and_then(|i| parts.get(i + 1)).cloned();
    let has = |what: &str| parts.iter().any(|p| p.eq_ignore_ascii_case(what));
    let with = |who: &str, inner: Option<String>| inner.map_or(who.to_string(), |i| format!("{who}: {i}"));
    if has(".lunarclient") {
        "Lunar Client".into()
    } else if has(".feather") {
        "Feather".into()
    } else if has(".labymod") {
        "LabyMod".into()
    } else if let Some(i) = parts.iter().position(|p| is_one_client(p)) {
        // the version's or profile's folder, when there is one below
        const PLAIN: [&str; 8] = ["game", "minecraft", ".minecraft", "clusters", "instances", "profiles", "oneclient", "onelauncher"];
        let inner = parts[i + 1..].iter().rev().find(|p| !PLAIN.contains(&p.to_lowercase().as_str()));
        with("OneClient", inner.cloned())
    } else if has("PrismLauncher") || has("PolyMC") || has("MultiMC") {
        with("Prism", after("instances"))
    } else if has("curseforge") {
        with("CurseForge", after("Instances"))
    } else if has("ModrinthApp") || has("com.modrinth.theseus") {
        with("Modrinth", after("profiles"))
    } else if has(".minecraft") || has("minecraft") {
        if dir.join("badlion_settings.json").exists() { "Minecraft and Badlion".into() } else { "Minecraft".into() }
    } else {
        parts.last().cloned().unwrap_or_default()
    }
}

/// What can be brought over, last used first.
pub fn find() -> Vec<Found> {
    find_in(&roots(), util::root())
}

fn find_in(roots: &[PathBuf], own: &Path) -> Vec<Found> {
    let mut out: Vec<Found> = folders(roots, own)
        .iter()
        .map(|dir| {
            Found {
                name: name_of(dir),
                path: dir.to_string_lossy().into_owned(),
                used: std::fs::metadata(dir.join("options.txt"))
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_millis() as u64),
                options: options(&read(&dir.join("options.txt"))).len(),
                servers: std::fs::read(dir.join("servers.dat")).ok().and_then(|b| servers::entries(&b).map(|l| l.len())).unwrap_or(0),
                packs: packs(dir).len(),
                mods: axolotl::read(dir, window(dir)).map_or(0, |s| s.cards.len()),
            }
        })
        .filter(|f| f.options + f.servers + f.packs + f.mods > 0)
        .collect();
    out.sort_by_key(|f| std::cmp::Reverse(f.used));
    out
}

fn read(path: &Path) -> String {
    std::fs::read(path).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()
}

/// The size of its window in GUI units, as far as its options tell: a full HD screen at its GUI scale.
fn window(dir: &Path) -> (f64, f64) {
    let scale = read(&dir.join("options.txt")).lines().find_map(|l| l.strip_prefix("guiScale:")?.trim().parse::<f64>().ok()).filter(|s| (1.0..=4.0).contains(s)).unwrap_or(4.0);
    ((1920.0 / scale).ceil(), (1080.0 / scale).ceil())
}

// ---- options ----

const KEYS: [&str; 23] = [
    "attack", "use", "forward", "left", "back", "right", "jump", "sneak", "drop", "inventory", "chat", "playerlist", "pickItem", "command", "screenshot",
    "togglePerspective", "smoothCamera", "fullscreen", "sprint", "spectatorOutlines", "saveToolbarActivator", "loadToolbarActivator", "swapHands",
];
const TOGGLES: [&str; 13] = [
    "invertYMouse", "bobView", "chatColors", "chatLinks", "chatLinksPrompt", "touchscreen", "modelPart_cape", "modelPart_jacket", "modelPart_left_sleeve",
    "modelPart_right_sleeve", "modelPart_left_pants_leg", "modelPart_right_pants_leg", "modelPart_hat",
];
/// Numbers and the range the game takes them in.
const NUMBERS: [(&str, f64, f64); 10] = [
    ("mouseSensitivity", 0.0, 1.0), ("fov", -1.0, 1.0), ("gamma", 0.0, 1.0), ("guiScale", 0.0, 32.0), ("chatVisibility", 0.0, 2.0), ("chatOpacity", 0.0, 1.0),
    ("chatScale", 0.0, 1.0), ("chatWidth", 0.0, 1.0), ("chatHeightFocused", 0.0, 1.0), ("chatHeightUnfocused", 0.0, 1.0),
];

/// A key as 1.8.9 and 1.7.10 write it (LWJGL 2 numbers); newer versions write names.
fn key_code(value: &str) -> Option<i32> {
    if let Ok(n) = value.parse::<i32>() {
        return (-100..=255).contains(&n).then_some(n);
    }
    if let Some(m) = value.strip_prefix("key.mouse.") {
        return match m {
            "left" => Some(-100),
            "right" => Some(-99),
            "middle" => Some(-98),
            n => n.parse::<i32>().ok().filter(|n| (1..=16).contains(n)).map(|n| n - 101),
        };
    }
    let k = value.strip_prefix("key.keyboard.")?;
    const ROWS: [(i32, &str); 5] = [(2, "1234567890"), (16, "qwertyuiop"), (30, "asdfghjkl"), (44, "zxcvbnm"), (71, "")];
    if k.len() == 1 {
        return ROWS.iter().find_map(|(from, row)| row.find(k).map(|i| from + i as i32));
    }
    if let Some(n) = k.strip_prefix('f').and_then(|n| n.parse::<i32>().ok()) {
        return match n {
            1..=10 => Some(58 + n),
            11 | 12 => Some(76 + n),
            13..=15 => Some(87 + n),
            _ => None,
        };
    }
    Some(match k {
        "unknown" => 0,
        "escape" => 1,
        "minus" => 12,
        "equal" => 13,
        "backspace" => 14,
        "tab" => 15,
        "left.bracket" => 26,
        "right.bracket" => 27,
        "enter" => 28,
        "left.control" => 29,
        "semicolon" => 39,
        "apostrophe" => 40,
        "grave.accent" => 41,
        "left.shift" => 42,
        "backslash" => 43,
        "comma" => 51,
        "period" => 52,
        "slash" => 53,
        "right.shift" => 54,
        "keypad.multiply" => 55,
        "left.alt" => 56,
        "space" => 57,
        "caps.lock" => 58,
        "num.lock" => 69,
        "scroll.lock" => 70,
        "keypad.7" => 71,
        "keypad.8" => 72,
        "keypad.9" => 73,
        "keypad.subtract" => 74,
        "keypad.4" => 75,
        "keypad.5" => 76,
        "keypad.6" => 77,
        "keypad.add" => 78,
        "keypad.1" => 79,
        "keypad.2" => 80,
        "keypad.3" => 81,
        "keypad.0" => 82,
        "keypad.decimal" => 83,
        "keypad.enter" => 156,
        "right.control" => 157,
        "keypad.divide" => 181,
        "print.screen" => 183,
        "right.alt" => 184,
        "pause" => 197,
        "home" => 199,
        "up" => 200,
        "page.up" => 201,
        "left" => 203,
        "right" => 205,
        "end" => 207,
        "down" => 208,
        "page.down" => 209,
        "insert" => 210,
        "delete" => 211,
        "left.win" => 219,
        "right.win" => 220,
        "menu" => 221,
        _ => return None,
    })
}

/// The controls and comfort options worth taking, in 1.8.9's own form. Graphics stay luka's.
fn options(text: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for line in text.lines() {
        let Some((key, value)) = line.trim_end().split_once(':') else { continue };
        let taken = if let Some(k) = key.strip_prefix("key_key.") {
            (KEYS.contains(&k) || k.strip_prefix("hotbar.").is_some_and(|n| matches!(n.parse::<u8>(), Ok(1..=9)))).then(|| key_code(value)).flatten().map(|c| c.to_string())
        } else if TOGGLES.contains(&key) {
            matches!(value, "true" | "false").then(|| value.to_string())
        } else if key.starts_with("soundCategory_") {
            number(value, 0.0, 1.0)
        } else {
            NUMBERS.iter().find(|(k, ..)| *k == key).and_then(|(_, low, high)| number(value, *low, *high))
        };
        if let Some(v) = taken {
            out.insert(key.to_string(), v);
        }
    }
    // these keys exist only in newer versions
    for k in ["key_key.saveToolbarActivator", "key_key.loadToolbarActivator", "key_key.swapHands"] {
        out.remove(k);
    }
    out
}

fn number(value: &str, low: f64, high: f64) -> Option<String> {
    value.parse::<f64>().ok().filter(|n| (low..=high).contains(n)).map(|_| value.to_string())
}

/// AxolotlClient's keys (kept among the game's) under luka's names.
fn mod_keys(text: &str) -> BTreeMap<String, String> {
    const NAMES: [(&str, &str); 4] = [
        ("key_key.zoom", "key_Zoom: magnify"), ("key_key.zoom.increase", "key_Zoom: step closer"), ("key_key.zoom.decrease", "key_Zoom: step back"),
        ("key_key.freelook", "key_Look around without turning"),
    ];
    text.lines()
        .filter_map(|l| {
            let (key, value) = l.trim_end().split_once(':')?;
            let (_, ours) = NAMES.iter().find(|(k, _)| *k == key)?;
            Some((ours.to_string(), key_code(value)?.to_string()))
        })
        .collect()
}

/// An option line's name: a key's ends at the last colon (luka's own hold colons), any other's at the first.
fn option_name(line: &str) -> Option<&str> {
    if line.starts_with("key_") { line.rsplit_once(':') } else { line.split_once(':') }.map(|(k, _)| k)
}

/// `text` with these options set: lines that are there are replaced, others are added.
fn with_options(text: &str, set: &BTreeMap<String, String>) -> String {
    let nl = if text.contains("\r\n") || (text.is_empty() && cfg!(windows)) { "\r\n" } else { "\n" };
    let mut left = set.clone();
    let mut lines: Vec<String> = text
        .lines()
        .map(|l| match option_name(l).and_then(|k| left.remove(k).map(|v| format!("{k}:{v}"))) {
            Some(new) => new,
            None => l.to_string(),
        })
        .collect();
    lines.extend(left.into_iter().map(|(k, v)| format!("{k}:{v}")));
    lines.join(nl) + nl
}

// ---- resource packs ----

/// Its packs made for Minecraft 1.6 to 1.12 (the textures kept their names until 1.13).
fn packs(dir: &Path) -> Vec<PathBuf> {
    let Ok(d) = std::fs::read_dir(dir.join("resourcepacks")) else { return vec![] };
    let mut out: Vec<PathBuf> = d.flatten().map(|e| e.path()).filter(|p| pack_format(p).is_some_and(|f| (1..=3).contains(&f))).collect();
    out.sort();
    out
}

fn pack_format(path: &Path) -> Option<i64> {
    use std::io::Read;
    let mut text = vec![];
    if path.is_dir() {
        text = std::fs::read(path.join("pack.mcmeta")).ok()?;
    } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) {
        let mut zip = zip::ZipArchive::new(std::io::BufReader::new(std::fs::File::open(path).ok()?)).ok()?;
        zip.by_name("pack.mcmeta").ok()?.take(256 * 1024).read_to_end(&mut text).ok()?;
    } else {
        return None;
    }
    let text = String::from_utf8_lossy(&text);
    // many old packs have broken JSON around the number, which the game forgives
    let after = text.split_once("\"pack_format\"")?.1.trim_start().strip_prefix(':')?.trim_start();
    after.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().ok()
}

/// On the same drive a zip gets a second name instead of a copy: instant, and no extra space. Deleting one leaves the
/// other. Folder packs are copied, since people edit those in place.
fn copy_pack(from: &Path, to: &Path) -> std::io::Result<()> {
    let _ = std::fs::remove_file(to); // left by an import that was cut off
    if from.is_file() && std::fs::hard_link(from, to).is_ok() {
        return Ok(());
    }
    copy_all(from, to)
}

fn copy_all(from: &Path, to: &Path) -> std::io::Result<()> {
    if !std::fs::symlink_metadata(from)?.is_dir() {
        return std::fs::copy(from, to).map(|_| ());
    }
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        if !e.file_type()?.is_symlink() {
            copy_all(&e.path(), &to.join(e.file_name()))?;
        }
    }
    Ok(())
}

// ---- bringing it over ----

/// `path` must be one [`find`] gave. `games`: the game folders to fill, the first one always.
pub fn bring(path: &str, want: Want) -> Res<Brought> {
    let from = find().into_iter().find(|f| f.path == path).ok_or("That Minecraft folder is not there any more")?;
    let root = util::root();
    let mut games = vec![root.join("game")];
    let old = root.join("1.7.10").join("game");
    if old.is_dir() {
        games.push(old);
    }
    let got = bring_into(Path::new(&from.path), &games, want)?;
    util::log(&format!("brought over from {}: {} options, {} servers, {} resource packs, {} mods", from.name, got.options, got.servers, got.packs, got.mods));
    Ok(got)
}

fn bring_into(from: &Path, games: &[PathBuf], want: Want) -> Res<Brought> {
    let mut got = Brought::default();
    let set = want.mods.then(|| axolotl::read(from, window(from))).flatten();
    let their_options = read(&from.join("options.txt"));
    for (i, game) in games.iter().enumerate() {
        std::fs::create_dir_all(game).map_err(|e| e.to_string())?;
        let mut now = Brought::default();
        // packs first: the options may name them
        if want.packs {
            let target = game.join("resourcepacks");
            std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
            for p in packs(from) {
                let name = p.file_name().unwrap_or_default();
                let to = target.join(name);
                if to.exists() {
                    continue;
                }
                // under another name until it is whole, so a full disk leaves no broken pack in the list
                let part = target.join(format!("{}.part", name.to_string_lossy()));
                if let Err(e) = copy_pack(&p, &part).and_then(|_| std::fs::rename(&part, &to)) {
                    if part.is_dir() { util::delete_tree(&part) } else { let _ = std::fs::remove_file(&part); }
                    return Err(format!("Could not copy {}: {e}", name.to_string_lossy()));
                }
                now.packs += 1;
            }
        }
        let taken = if want.options { options(&their_options) } else { BTreeMap::new() };
        now.options = taken.len();
        let mut lines = taken;
        if set.is_some() {
            lines.extend(mod_keys(&their_options));
        }
        if want.options || !lines.is_empty() {
            let file = game.join("options.txt");
            let text = if file.exists() {
                backup(&file)?;
                read(&file)
            } else {
                "maxFps:260\nenableVsync:false\n".to_string() // as the installer's first options
            };
            util::write_atomic(&file, with_options(&text, &lines).as_bytes())?;
        }
        if let Some(set) = &set {
            let file = game.join("config").join("cbui.json");
            let text = if file.exists() {
                std::fs::read_to_string(&file).map_err(|e| e.to_string())?
            } else {
                String::new()
            };
            let new = axolotl::merge(&text, set, i == 0).ok_or("luka's own settings could not be read, so they were left as they are")?;
            if file.exists() {
                backup(&file)?;
            } else {
                std::fs::create_dir_all(game.join("config")).map_err(|e| e.to_string())?;
            }
            util::write_atomic(&file, new.as_bytes())?;
            now.mods = set.cards.len();
        }
        if want.servers {
            let file = game.join("servers.dat");
            let theirs = std::fs::read(from.join("servers.dat")).unwrap_or_default();
            let ours = std::fs::read(&file).unwrap_or_default();
            if let Some((merged, new)) = servers::merge(&ours, &theirs) {
                if new > 0 {
                    if file.exists() {
                        backup(&file)?;
                    }
                    util::write_atomic(&file, &merged)?;
                }
                now.servers = new;
            } else if !ours.is_empty() {
                return Err("luka's own server list could not be read, so it was left as it is".into());
            }
        }
        if i == 0 {
            got = now;
        }
    }
    Ok(got)
}

/// Keeps the file as it was before the first import; later imports do not replace that copy.
fn backup(file: &Path) -> Res<()> {
    let copy = PathBuf::from(format!("{}.before-import", file.display()));
    if copy.exists() {
        return Ok(());
    }
    std::fs::copy(file, copy).map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const ALL: Want = Want { options: true, servers: true, packs: true, mods: true };

    fn place(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("luka-other-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn old_and_new_key_names() {
        for (text, code) in [("17", 17), ("-97", -97), ("key.keyboard.w", 17), ("key.mouse.left", -100), ("key.mouse.4", -97), ("key.mouse.5", -96), ("key.keyboard.left.shift", 42), ("key.keyboard.f5", 63), ("key.keyboard.f11", 87), ("key.keyboard.0", 11), ("key.keyboard.m", 50), ("key.keyboard.unknown", 0)] {
            assert_eq!(key_code(text), Some(code), "{text}");
        }
        for bad in ["", "9999", "key.keyboard.world.1", "key.keyboard.é", "scancode.12", "key.mouse.x"] {
            assert_eq!(key_code(bad), None, "{bad}");
        }
    }

    #[test]
    fn takes_controls_and_comfort_only_and_only_sane_values() {
        let got = options("version:3955\nfov:0.5\r\nmouseSensitivity:7\nrenderDistance:32\nlang:de_de\nkey_key.attack:key.mouse.left\nkey_key.hotbar.9:10\nkey_key.hotbar.10:10\nkey_key.swapHands:key.keyboard.f\nkey_key.advancements:key.keyboard.l\nsoundCategory_master:0.4\ninvertYMouse:maybe\nbobView:false\n");
        let got: Vec<_> = got.iter().map(|(k, v)| format!("{k}={v}")).collect();
        assert_eq!(got, ["bobView=false", "fov=0.5", "key_key.attack=-100", "key_key.hotbar.9=10", "soundCategory_master=0.4"]);
    }

    #[test]
    fn takes_the_larger_gui_scales() {
        assert_eq!(options("guiScale:6\n").get("guiScale").map(String::as_str), Some("6"));
        assert_eq!(options("guiScale:0\n").get("guiScale").map(String::as_str), Some("0"));
        assert!(options("guiScale:400\n").is_empty());
    }

    #[test]
    fn options_replace_lines_and_keep_the_rest() {
        let set = BTreeMap::from([("fov".to_string(), "0.5".to_string()), ("bobView".to_string(), "false".to_string())]);
        assert_eq!(with_options("maxFps:260\r\nfov:0.0\r\nlang:en_US\r\n", &set), "maxFps:260\r\nfov:0.5\r\nlang:en_US\r\nbobView:false\r\n");
    }

    #[test]
    fn finds_and_brings_over() {
        let d = place("all");
        let (from, own) = (d.join("curseforge/minecraft/Instances/My pack"), d.join("luka"));
        fs::create_dir_all(from.join("resourcepacks/Folder pack")).unwrap();
        fs::create_dir_all(own.join("game")).unwrap();
        fs::write(own.join("game/options.txt"), "fov:0.0\nmaxFps:260\n").unwrap();
        fs::write(from.join("options.txt"), "fov:1.0\nkey_key.jump:57\n").unwrap();
        fs::write(from.join("servers.dat"), servers::tests::list(&[("A", "a.example"), ("B", "b.example:25565")])).unwrap();
        fs::write(own.join("game/servers.dat"), servers::tests::list(&[("Mine", "B.example")])).unwrap();
        fs::write(from.join("resourcepacks/Folder pack/pack.mcmeta"), "{\"pack\":{\"pack_format\": 1,}}").unwrap();
        fs::create_dir_all(from.join("resourcepacks/New")).unwrap();
        fs::write(from.join("resourcepacks/New/pack.mcmeta"), "{\"pack\":{\"pack_format\":34}}").unwrap();
        fs::write(from.join("resourcepacks/broken.zip"), "no zip").unwrap();

        let found = find_in(&[d.clone()], &own);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!((found[0].name.as_str(), found[0].options, found[0].servers, found[0].packs), ("CurseForge: My pack", 2, 2, 1));

        let game = own.join("game");
        let got = bring_into(&from, std::slice::from_ref(&game), ALL).unwrap();
        assert_eq!(got, Brought { options: 2, servers: 1, packs: 1, mods: 0 });
        assert!(!game.join("config/cbui.json").exists());
        assert_eq!(read(&game.join("options.txt")), "fov:1.0\nmaxFps:260\nkey_key.jump:57\n");
        assert_eq!(read(&game.join("options.txt.before-import")), "fov:0.0\nmaxFps:260\n");
        assert_eq!(servers::saved(&game).iter().map(|s| s.address.as_str()).collect::<Vec<_>>(), ["B.example", "a.example"]);
        assert!(game.join("resourcepacks/Folder pack/pack.mcmeta").is_file());
        // again: nothing new, and the first copy of the options stays
        assert_eq!(bring_into(&from, std::slice::from_ref(&game), ALL).unwrap(), Brought { options: 2, servers: 0, packs: 0, mods: 0 });
        assert_eq!(read(&game.join("options.txt.before-import")), "fov:0.0\nmaxFps:260\n");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn one_client_folders() {
        let d = place("one");
        let game = |p: &str| {
            let g = d.join(p);
            fs::create_dir_all(&g).unwrap();
            fs::write(g.join("options.txt"), "fov:0.5\n").unwrap();
        };
        game("Roaming/Polyfrost/OneClient/clusters/1.8.9 Forge");
        game("Roaming/org.polyfrost.onelauncher/.minecraft");
        game("Local/OneClient/minecraft");
        game("Roaming/OneLaunch"); // another program with a like name
        game("Roaming/Other/OneClient");
        let roots: Vec<_> = ["Roaming", "Local"].iter().flat_map(|r| one_client(&d.join(r))).collect();
        assert_eq!(roots.len(), 3, "{roots:?}");
        let mut names: Vec<_> = find_in(&roots, &d.join("luka")).into_iter().map(|f| f.name).collect();
        names.sort();
        assert_eq!(names, ["OneClient", "OneClient", "OneClient: 1.8.9 Forge"]);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn brings_mod_settings_and_their_keys() {
        let d = place("axolotl");
        let from = d.join("PrismLauncher/instances/PvP/.minecraft");
        fs::create_dir_all(from.join("config/axolotlclient")).unwrap();
        fs::write(from.join("config/axolotlclient/axolotlclient.json"), axolotl::tests::SAMPLE).unwrap();
        fs::write(from.join("options.txt"), "guiScale:3\nkey_key.zoom:46\nkey_key.freelook:key.keyboard.v\nkey_key.jump:57\n").unwrap();
        let games = [d.join("luka/game"), d.join("luka/1.7.10/game")];
        fs::create_dir_all(games[0].join("config")).unwrap();
        fs::write(games[0].join("config/cbui.json"), "{\"version\":3,\"modules\":{\"Alerts\":{\"enabled\":true}}}").unwrap();
        fs::write(games[0].join("options.txt"), "key_Zoom: magnify:33\nkey_Zoom: cinematic zoom:0\nfov:0.0\n").unwrap();

        let found = find_in(&[d.join("PrismLauncher")], &d.join("luka"));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Prism: PvP (AxolotlClient)");
        assert_eq!(window(&from), (640.0, 360.0));
        let got = bring_into(&from, &games, Want { options: false, servers: false, packs: false, mods: true }).unwrap();
        assert_eq!((got.options, got.mods), (0, found[0].mods));
        assert!(got.mods > 15, "{}", got.mods);
        assert_eq!(read(&games[0].join("options.txt")), "key_Zoom: magnify:46\nkey_Zoom: cinematic zoom:0\nfov:0.0\nkey_Look around without turning:47\n");
        let of = |g: &Path| serde_json::from_str::<serde_json::Value>(&read(&g.join("config/cbui.json"))).unwrap();
        let (new, old) = (of(&games[0]), of(&games[1]));
        assert_eq!(new["modules"]["Alerts"]["enabled"], true);
        assert_eq!(new["modules"]["Zoom"]["settings"]["Magnification"], 6.0);
        assert_eq!(new["options"]["packFeatures"]["luka.customSky"], false);
        // 1.7.10 has no row for that switch
        assert!(old["options"].get("packFeatures").is_none());
        assert_eq!(old["modules"]["Zoom"], new["modules"]["Zoom"]);
        assert!(read(&games[0].join("config/cbui.json.before-import")).contains("Alerts"));

        // without that part nothing of it is touched
        let other = d.join("other");
        bring_into(&from, std::slice::from_ref(&other), Want { mods: false, ..ALL }).unwrap();
        assert!(!other.join("config/cbui.json").exists());
        assert!(!read(&other.join("options.txt")).contains("magnify"));
        fs::remove_dir_all(&d).unwrap();
    }

    /// On a real PC: `cargo test real_folders -- --ignored --nocapture`. Fills a throwaway folder from the last used one.
    #[test]
    #[ignore]
    fn real_folders() {
        let t = std::time::Instant::now();
        let found = find();
        println!("{} folders in {:?}", found.len(), t.elapsed());
        for f in &found {
            println!("{}: {} options, {} servers, {} packs, {} mods", f.name, f.options, f.servers, f.packs, f.mods);
        }
        let d = std::env::var("LUKA_REAL").map(PathBuf::from).unwrap_or_else(|_| place("real"));
        let most = found.iter().max_by_key(|f| f.packs).unwrap();
        let t = std::time::Instant::now();
        println!("{:?} in {:?}", bring_into(Path::new(&most.path), &[d.join("game")], ALL).unwrap(), t.elapsed());
        println!("{}", read(&d.join("game/options.txt")));
        println!("servers read back: {}", servers::saved(&d.join("game")).len());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn into_a_game_that_was_never_started() {
        let d = place("fresh");
        let (from, game) = (d.join(".minecraft"), d.join("luka/game"));
        fs::create_dir_all(&from).unwrap();
        fs::write(from.join("options.txt"), "bobView:false\n").unwrap();
        fs::write(from.join("servers.dat"), servers::tests::list(&[("A", "a.example")])).unwrap();
        bring_into(&from, std::slice::from_ref(&game), Want { packs: false, ..ALL }).unwrap();
        assert_eq!(read(&game.join("options.txt")), "maxFps:260\nenableVsync:false\nbobView:false\n");
        assert_eq!(servers::saved(&game).len(), 1);
        fs::remove_dir_all(&d).unwrap();
    }
}
