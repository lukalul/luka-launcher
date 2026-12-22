//! Settings shared by luka 1.8.9, luka 1.7.10 and idek: the game options (`options.txt`), luka's mod settings
//! (`config/cbui.json`; idek keeps the same file beside its options) and luka's other setting files. At each Play
//! the changes made in any of them since the last sync are merged into one set (`<root>/settings-sync.json`), newest
//! last, and that set is written into the game being started. The first sync starts from luka 1.8.9's settings; a game
//! seen for the first time later starts as it is (its defaults never override the set). idek's options have names
//! and units of their own and are converted. Resource pack lists are left alone (each game has its own pack folder).
//! luka 1.8.9 and 1.7.10 keep their own values: only settings changed after the first sync are written into them,
//! plus settings they do not have at all; idek gets the whole set. A resource pack switch (`packFeatures`) a game has
//! no row for is never written into it (1.7.10 would apply it with no way to turn it back).
//! A setting that turns up in a game for the first time is not a change: the installer's first `options.txt` holds two
//! lines and the game writes the rest (its defaults) later. Such a value never replaces one the set already has. An
//! `options.txt` the game has not written yet gets the set's other options as extra lines.

use crate::util::Res;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

type Flat = BTreeMap<String, String>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Game {
    Luka18,
    Luka17,
    Idek,
}

impl Game {
    const ALL: [Game; 3] = [Game::Luka18, Game::Luka17, Game::Idek];

    fn id(self) -> &'static str {
        match self {
            Game::Luka18 => "1.8.9",
            Game::Luka17 => "1.7.10",
            Game::Idek => "idek",
        }
    }

    /// The game a launcher version id stands for (None: not synced, as 1.21.11).
    pub fn of_version(id: &str) -> Option<Game> {
        match id {
            "1.8.9" => Some(Game::Luka18),
            "1.7.10" => Some(Game::Luka17),
            crate::idek::ID => Some(Game::Idek),
            _ => None,
        }
    }
}

/// Each game's folder (the one holding `options.txt`).
pub struct Places {
    pub luka18: PathBuf,
    pub luka17: PathBuf,
    pub idek: PathBuf,
}

impl Places {
    pub fn real(root: &Path) -> Places {
        Places { luka18: root.join("game"), luka17: root.join("1.7.10").join("game"), idek: crate::idek::data_dir() }
    }

    fn dir(&self, g: Game) -> &Path {
        match g {
            Game::Luka18 => &self.luka18,
            Game::Luka17 => &self.luka17,
            Game::Idek => &self.idek,
        }
    }

    fn cbui(&self, g: Game) -> PathBuf {
        match g {
            Game::Idek => self.idek.join("cbui.json"),
            _ => self.dir(g).join("config").join("cbui.json"),
        }
    }
}

/// luka's other setting files (in `config/`), kept whole, between the two luka games.
const FILES: [&str; 8] = [
    "astatine.json",
    "hcfopt.json",
    "motionblur.json",
    "envoy.properties",
    "luka-soundtweaks.txt",
    "luka-staff-keys.txt",
    "cbui/macro-keys.json",
    "cbui/instant-replay-key.txt",
];

/// Files kept whole between all three games (idek keeps luka's waypoints file layout).
const SHARED_FILES: [&str; 1] = ["envoy/waypoints.json"];

/// The whole files `game` shares.
fn files_for(game: Game) -> Vec<&'static str> {
    let mut v: Vec<&'static str> = if game == Game::Idek { Vec::new() } else { FILES.to_vec() };
    v.extend(SHARED_FILES);
    v
}

/// The resource pack switches luka 1.7.10 has rows for (1.8.9 has more; idek keeps them all).
const PACK_FEATURES_17: [&str; 1] = ["luka.connectedTextures"];

/// Whether `game` has a row for the resource pack switch `feature`.
fn has_pack_feature(game: Game, feature: &str) -> bool {
    game != Game::Luka17 || PACK_FEATURES_17.contains(&feature)
}

/// The key of one resource pack switch in the set.
fn pack_key(feature: &str) -> String {
    format!("cbui:p{SEP}{feature}")
}

/// Sets of older launchers keep `packFeatures` as one value: split it into one key per switch.
fn split_pack_features(flat: &mut Flat) {
    let Some(v) = flat.remove(&format!("cbui:o{SEP}packFeatures")) else { return };
    if let Ok(Value::Object(m)) = serde_json::from_str::<Value>(&v) {
        for (feature, on) in m {
            flat.insert(pack_key(&feature), on.to_string());
        }
    }
}

/// Options never synced: the pack lists name files of each game's own pack folder.
const SKIP: [&str; 2] = ["resourcePacks", "incompatibleResourcePacks"];

#[derive(Clone, Copy)]
enum Form {
    Same,
    Float,
    Fov,
    Clouds,
    Volume,
    Bind,
}

/// idek's option name, the game's, and how the value converts.
const IDEK: [(&str, &str, Form); 33] = [
    ("mouse_sensitivity", "mouseSensitivity", Form::Float),
    ("fov", "fov", Form::Fov),
    ("gamma", "gamma", Form::Float),
    ("invert_mouse", "invertYMouse", Form::Same),
    ("render_distance", "renderDistance", Form::Same),
    ("gui_scale", "guiScale", Form::Same),
    ("particles", "particles", Form::Same),
    ("view_bobbing", "bobView", Form::Same),
    ("anaglyph3d", "anaglyph3d", Form::Same),
    ("max_fps", "maxFps", Form::Same),
    ("fancy_graphics", "fancyGraphics", Form::Same),
    ("smooth_lighting", "ao", Form::Same),
    ("clouds", "renderClouds", Form::Clouds),
    ("last_server", "lastServer", Form::Same),
    ("language", "lang", Form::Same),
    ("chat_visibility", "chatVisibility", Form::Same),
    ("chat_colours", "chatColors", Form::Same),
    ("chat_links", "chatLinks", Form::Same),
    ("chat_links_prompt", "chatLinksPrompt", Form::Same),
    ("chat_opacity", "chatOpacity", Form::Float),
    ("fullscreen", "fullscreen", Form::Same),
    ("vsync", "enableVsync", Form::Same),
    ("use_vbo", "useVbo", Form::Same),
    ("advanced_tooltips", "advancedItemTooltips", Form::Same),
    ("pause_on_lost_focus", "pauseOnLostFocus", Form::Same),
    ("chat_height_focused", "chatHeightFocused", Form::Float),
    ("chat_height_unfocused", "chatHeightUnfocused", Form::Float),
    ("chat_scale", "chatScale", Form::Float),
    ("chat_width", "chatWidth", Form::Float),
    ("show_inventory_achievement_hint", "showInventoryAchievementHint", Form::Same),
    ("mipmap_levels", "mipmapLevels", Form::Same),
    ("force_unicode_font", "forceUnicodeFont", Form::Same),
    ("reduced_debug_info", "reducedDebugInfo", Form::Same),
];

/// More of them: block alternatives and entity shadows.
const IDEK_MORE: [(&str, &str, Form); 2] = [("block_alternatives", "allowBlockAlternatives", Form::Same), ("entity_shadows", "entityShadows", Form::Same)];

const SOUNDS: [&str; 9] = ["master", "music", "record", "weather", "block", "hostile", "neutral", "player", "ambient"];
const PARTS: [&str; 7] = ["cape", "jacket", "left_sleeve", "right_sleeve", "left_pants_leg", "right_pants_leg", "hat"];

/// idek's binds of luka's keys and luka's descriptions of them.
const LUKA_BINDS: [(&str, &str); 20] = [
    ("luka.zoom.magnify", "Zoom: magnify"),
    ("luka.zoom.cinematic", "Zoom: cinematic zoom"),
    ("luka.zoom.closer", "Zoom: step closer"),
    ("luka.zoom.back", "Zoom: step back"),
    ("luka.freelook", "Look around without turning"),
    ("luka.snaplook", "Snaplook"),
    ("luka.hurtcam.toggle", "Toggle HurtCam"),
    ("luka.replay.save", "Save instant replay clip"),
    ("luka.time.later", "Time Changer - push clock ahead"),
    ("luka.time.earlier", "Time Changer - pull clock back"),
    ("luka.profiler", "Toggle FPS profiler"),
    ("luka.motionblur", "Toggle Motion Blur"),
    ("luka.waypoint.create", "Create a Waypoint"),
    ("luka.waypoint.manage", "Manage Waypoints"),
    ("luka.macro.1", "Macro 1"),
    ("luka.macro.2", "Macro 2"),
    ("luka.macro.3", "Macro 3"),
    ("luka.macro.4", "Macro 4"),
    ("luka.macro.5", "Macro 5"),
    ("luka.macro.6", "Macro 6"),
];

/// The binds past the table's size.
const LUKA_BINDS_MORE: [(&str, &str); 3] = [("luka.macro.7", "Macro 7"), ("luka.macro.8", "Macro 8"), ("luka.friends", "Open friends")];

/// The set key and form of an idek option name (None: idek's own, not synced).
fn idek_key(name: &str) -> Option<(String, Form)> {
    if let Some((_, theirs, form)) = IDEK.iter().chain(IDEK_MORE.iter()).find(|(ours, _, _)| *ours == name) {
        return Some((format!("opt:{theirs}"), *form));
    }
    if let Some(c) = name.strip_prefix("volume_").filter(|c| SOUNDS.contains(c)) {
        return Some((format!("opt:soundCategory_{c}"), Form::Volume));
    }
    if let Some(p) = name.strip_prefix("skin_").filter(|p| PARTS.contains(p)) {
        return Some((format!("opt:modelPart_{p}"), Form::Same));
    }
    if let Some((_, desc)) = LUKA_BINDS.iter().chain(LUKA_BINDS_MORE.iter()).find(|(ours, _)| *ours == name) {
        return Some((format!("opt:key_{desc}"), Form::Bind));
    }
    if name.starts_with("key.") {
        return Some((format!("opt:key_{name}"), Form::Bind));
    }
    None
}

fn float(v: &str) -> Option<f32> {
    match v.trim() {
        "true" => Some(1.0),
        "false" => Some(0.0),
        t => t.trim_end_matches(['f', 'F', 'd', 'D']).parse::<f32>().ok(),
    }
}

/// An idek value in the game's form.
fn to_game(form: Form, v: &str) -> Option<String> {
    Some(match form {
        Form::Same => v.to_owned(),
        Form::Float => float(v)?.to_string(),
        Form::Fov => ((v.trim().parse::<f32>().ok()? - 70.0) / 40.0).to_string(),
        Form::Clouds => match v.trim() {
            "2" => "true".to_owned(),
            "1" => "fast".to_owned(),
            _ => "false".to_owned(),
        },
        Form::Volume => (v.trim().parse::<i32>().ok()? as f32 / 100.0).to_string(),
        Form::Bind => bind_code(v.trim())?.to_string(),
    })
}

/// A game value in idek's form.
fn to_idek(form: Form, v: &str) -> Option<String> {
    Some(match form {
        Form::Same => v.to_owned(),
        Form::Float => float(v)?.to_string(),
        Form::Fov => ((float(v)? * 40.0 + 70.0).round() as i32).to_string(),
        Form::Clouds => match v.trim() {
            "true" => "2".to_owned(),
            "fast" => "1".to_owned(),
            _ => "0".to_owned(),
        },
        Form::Volume => ((float(v)? * 100.0).round() as i32).to_string(),
        Form::Bind => bind_name(v.trim().parse::<i32>().ok()?)?,
    })
}

/// idek's bind name as the game's code: a key's LWJGL code, -100 plus a mouse button, 256 plus a typed character's
/// code, 0 for none.
fn bind_code(name: &str) -> Option<i32> {
    if name == "NONE" {
        return Some(0);
    }
    if let Some(n) = name.strip_prefix("BUTTON").and_then(|n| n.parse::<i32>().ok()) {
        return (1..=100).contains(&n).then(|| n - 101);
    }
    if let Some(c) = name.strip_prefix("CHAR:").and_then(|c| c.chars().next()) {
        return Some(256 + c as i32);
    }
    KEY_NAMES.iter().find(|(_, n)| *n == name).map(|(c, _)| *c as i32)
}

fn bind_name(code: i32) -> Option<String> {
    match code {
        0 => Some("NONE".to_owned()),
        c if c < 0 => (c >= -100).then(|| format!("BUTTON{}", c + 101)),
        c if c > 256 => char::from_u32((c - 256) as u32).map(|ch| format!("CHAR:{ch}")),
        c => KEY_NAMES.iter().find(|(k, _)| *k as i32 == c).map(|(_, n)| (*n).to_owned()),
    }
}

/// A luka options line as (name, value): binds end at the last colon (their names hold colons), the rest at the
/// first (a server address holds one).
fn luka_line(line: &str) -> Option<(&str, &str)> {
    if line.starts_with("key_") {
        line.rsplit_once(':')
    } else {
        line.split_once(':')
    }
}

fn luka_key(game: Game, name: &str) -> Option<String> {
    if SKIP.contains(&name) {
        return None;
    }
    // 1.7.10 calls the clouds option "clouds".
    let name = if game == Game::Luka17 && name == "clouds" { "renderClouds" } else { name };
    Some(format!("opt:{name}"))
}

fn read_options(game: Game, text: &str, flat: &mut Flat) {
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if game == Game::Idek {
            if line.starts_with('#') {
                continue;
            }
            let Some((name, v)) = line.split_once(':') else { continue };
            if let Some((key, form)) = idek_key(name) {
                if let Some(v) = to_game(form, v) {
                    flat.insert(key, v);
                }
            }
        } else if let Some((name, v)) = luka_line(line) {
            if let Some(key) = luka_key(game, name) {
                flat.insert(key, v.to_owned());
            }
        }
    }
}

/// Every luka game writes this option whenever it saves; a file without it is still the installer's own.
const WRITTEN_BY_GAME: &str = "mouseSensitivity:";

/// A set value as `game` stores it: 1.7.10's clouds are only on or off.
fn luka_value<'a>(game: Game, key: &str, v: &'a str) -> &'a str {
    if game == Game::Luka17 && key == "opt:renderClouds" && v == "fast" { "true" } else { v }
}

/// The set's options a luka file has no line for, as lines.
fn missing_options(game: Game, text: &str, set: &Flat) -> Vec<String> {
    let has: BTreeSet<String> = text.lines().filter_map(|l| luka_key(game, luka_line(l)?.0)).collect();
    set.iter()
        .filter(|(k, _)| !has.contains(*k))
        .filter_map(|(k, v)| {
            let name = k.strip_prefix("opt:").filter(|n| !SKIP.contains(n))?;
            let name = if game == Game::Luka17 && name == "renderClouds" { "clouds" } else { name };
            Some(format!("{name}:{}", luka_value(game, k, v)))
        })
        .collect()
}

/// The options text with the set's values in place: only names the file already has, except in a file the game has not
/// written yet (first run), which gets the missing ones too.
fn write_options(game: Game, text: &str, set: &Flat) -> String {
    let mut out: Vec<String> = Vec::new();
    for line in text.lines() {
        let bare = line.trim_end_matches('\r');
        let replaced = if game == Game::Idek {
            (!bare.starts_with('#')).then(|| bare.split_once(':')).flatten().and_then(|(name, v)| {
                let (key, form) = idek_key(name)?;
                let new = to_idek(form, set.get(&key)?)?;
                (new != v).then(|| format!("{name}:{new}"))
            })
        } else {
            luka_line(bare).and_then(|(name, v)| {
                let key = luka_key(game, name)?;
                let new = luka_value(game, &key, set.get(&key)?);
                (new != v).then(|| format!("{name}:{new}"))
            })
        };
        out.push(replaced.unwrap_or_else(|| bare.to_owned()));
    }
    if game != Game::Idek && !text.lines().any(|l| l.starts_with(WRITTEN_BY_GAME)) {
        out.extend(missing_options(game, text, set));
    }
    let mut s = out.join(if text.contains("\r\n") { "\r\n" } else { "\n" });
    if text.ends_with('\n') {
        s.push_str(if text.contains("\r\n") { "\r\n" } else { "\n" });
    }
    s
}

const SEP: char = '\u{1}';

fn read_cbui(game: Game, o: &Map<String, Value>, flat: &mut Flat) {
    if let Some(Value::Object(opts)) = o.get("options") {
        for (k, v) in opts {
            if k == "packFeatures" {
                if let Value::Object(features) = v {
                    for (feature, on) in features {
                        if has_pack_feature(game, feature) {
                            flat.insert(pack_key(feature), on.to_string());
                        }
                    }
                }
                continue;
            }
            flat.insert(format!("cbui:o{SEP}{k}"), v.to_string());
        }
    }
    if let Some(Value::Object(mods)) = o.get("modules") {
        for (name, m) in mods {
            let Value::Object(m) = m else { continue };
            for (field, v) in m {
                match (field.as_str(), v) {
                    ("settings", Value::Object(s)) => {
                        for (label, sv) in s {
                            flat.insert(format!("cbui:m{SEP}{name}{SEP}s{SEP}{label}"), sv.to_string());
                        }
                    }
                    _ => {
                        flat.insert(format!("cbui:m{SEP}{name}{SEP}f{SEP}{field}"), v.to_string());
                    }
                }
            }
        }
    }
}

/// The set's luka settings put into a cbui.json object; whether anything changed. Resource pack switches `game` has no
/// row for are taken out of its file.
fn write_cbui(game: Game, o: &mut Map<String, Value>, set: &Flat) -> bool {
    let mut changed = false;
    if let Some(Value::Object(features)) = o.get_mut("options").and_then(|x| x.get_mut("packFeatures")) {
        let before = features.len();
        features.retain(|feature, _| has_pack_feature(game, feature));
        changed |= features.len() != before;
    }
    let mut put = |path: &[&str], v: &str| {
        let Ok(v) = serde_json::from_str::<Value>(v) else { return };
        let mut at = &mut *o;
        for p in &path[..path.len() - 1] {
            let slot = at.entry((*p).to_owned()).or_insert_with(|| Value::Object(Map::new()));
            if !slot.is_object() {
                *slot = Value::Object(Map::new());
            }
            at = slot.as_object_mut().unwrap();
        }
        let last = path[path.len() - 1];
        if at.get(last) != Some(&v) {
            at.insert(last.to_owned(), v);
            changed = true;
        }
    };
    for (k, v) in set {
        let Some(rest) = k.strip_prefix("cbui:") else { continue };
        let parts: Vec<&str> = rest.split(SEP).collect();
        match parts.as_slice() {
            ["o", "packFeatures"] => {}
            ["o", key] => put(&["options", key], v),
            ["p", feature] if has_pack_feature(game, feature) => put(&["options", "packFeatures", feature], v),
            ["m", name, "s", label] => put(&["modules", name, "settings", label], v),
            ["m", name, "f", field] => put(&["modules", name, field], v),
            _ => {}
        }
    }
    changed
}

fn mtime(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// A game's settings as one flat set, and when its newest file changed; None when the game is not installed.
fn read(places: &Places, game: Game) -> Option<(Flat, SystemTime)> {
    let dir = places.dir(game);
    if !dir.is_dir() {
        return None;
    }
    let mut flat = Flat::new();
    let mut newest = SystemTime::UNIX_EPOCH;
    let mut seen = |p: &Path| {
        if let Some(t) = mtime(p) {
            newest = newest.max(t);
        }
    };
    let options = dir.join("options.txt");
    if let Ok(text) = std::fs::read_to_string(&options) {
        read_options(game, &text, &mut flat);
        seen(&options);
    }
    let cbui = places.cbui(game);
    if let Ok(text) = std::fs::read_to_string(&cbui) {
        if let Ok(Value::Object(o)) = serde_json::from_str::<Value>(&text) {
            read_cbui(game, &o, &mut flat);
        }
        seen(&cbui);
    }
    for f in files_for(game) {
        let p = dir.join("config").join(f);
        if let Ok(text) = std::fs::read_to_string(&p) {
            flat.insert(format!("file:{f}"), text);
            seen(&p);
        }
    }
    Some((flat, newest))
}

/// Written through a temporary file so a crash never leaves half a file.
fn save(p: &Path, text: &str) -> Res<()> {
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    let tmp = p.with_extension("sync-tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, p).map_err(|e| format!("{}: {e}", p.display()))
}

fn write(places: &Places, game: Game, set: &Flat) -> Res<usize> {
    let dir = places.dir(game);
    let mut files = 0;
    let options = dir.join("options.txt");
    if let Ok(text) = std::fs::read_to_string(&options) {
        let new = write_options(game, &text, set);
        if new != text {
            save(&options, &new)?;
            files += 1;
        }
    }
    let cbui = places.cbui(game);
    let mut o = match std::fs::read_to_string(&cbui).ok().map(|t| serde_json::from_str::<Value>(&t)) {
        Some(Ok(Value::Object(o))) => o,
        // A file that does not parse is left alone.
        Some(_) => return Ok(files),
        None => Map::new(),
    };
    if write_cbui(game, &mut o, set) {
        let text = serde_json::to_string_pretty(&Value::Object(o)).map_err(|e| e.to_string())?;
        save(&cbui, &text)?;
        files += 1;
    }
    for f in files_for(game) {
        let Some(v) = set.get(&format!("file:{f}")) else { continue };
        let p = dir.join("config").join(f);
        if std::fs::read_to_string(&p).ok().as_deref() != Some(v.as_str()) {
            save(&p, v)?;
            files += 1;
        }
    }
    Ok(files)
}

#[derive(serde::Serialize, serde::Deserialize, Default)]
struct State {
    merged: Flat,
    seen: BTreeMap<String, Flat>,
    /// Keys changed in some game after the first sync: the only ones written over luka's own values.
    #[serde(default)]
    changed: BTreeSet<String>,
}

/// The same value, also when only the number is written differently ("1" and "1.0").
fn same_value(a: &str, b: &str) -> bool {
    a == b || matches!((a.parse::<f64>(), b.parse::<f64>()), (Ok(x), Ok(y)) if x == y)
}

/// Merges every game's changes since the last sync and writes the result into `target`. Returns a line for the log.
pub fn sync(state_file: &Path, places: &Places, target: Game) -> Res<String> {
    let first = !state_file.exists();
    let mut state: State = if first {
        State::default()
    } else {
        serde_json::from_str(&std::fs::read_to_string(state_file).map_err(|e| e.to_string())?).unwrap_or_default()
    };
    split_pack_features(&mut state.merged);
    for flat in state.seen.values_mut() {
        split_pack_features(flat);
    }
    let mut reads: Vec<(Game, Flat, SystemTime)> = Game::ALL.iter().filter_map(|g| read(places, *g).map(|(f, t)| (*g, f, t))).collect();
    let mut taken = 0;
    if first || state.seen.is_empty() {
        // luka 1.8.9 is where the settings start (else the newest game).
        reads.sort_by_key(|r| r.2);
        let base = reads.iter().find(|r| r.0 == Game::Luka18).or(reads.last());
        state.merged = base.map(|r| r.1.clone()).unwrap_or_default();
        taken = state.merged.len();
        for (g, flat, _) in &reads {
            state.seen.insert(g.id().to_owned(), flat.clone());
        }
    } else {
        // Oldest first: the newest change of a setting wins.
        reads.sort_by_key(|r| r.2);
        for (g, flat, _) in &reads {
            match state.seen.get_mut(g.id()) {
                // A game seen for the first time starts as it is.
                None => {
                    state.seen.insert(g.id().to_owned(), flat.clone());
                }
                Some(seen) => {
                    for (k, v) in flat {
                        match seen.get(k) {
                            Some(old) if same_value(old, v) => {}
                            Some(_) => {
                                state.merged.insert(k.clone(), v.clone());
                                state.changed.insert(k.clone());
                                taken += 1;
                            }
                            // First seen in this game: recorded, never put over the set's value.
                            None => {
                                state.merged.entry(k.clone()).or_insert_with(|| v.clone());
                            }
                        }
                    }
                    *seen = flat.clone();
                }
            }
        }
    }
    // luka keeps its own values: only later changes, and what it does not have at all; idek takes the whole set.
    let set: Flat = if target == Game::Idek {
        state.merged.clone()
    } else {
        let own = reads.iter().find(|r| r.0 == target).map(|r| &r.1);
        state.merged.iter().filter(|(k, _)| state.changed.contains(*k) || own.is_none_or(|o| !o.contains_key(*k))).map(|(k, v)| (k.clone(), v.clone())).collect()
    };
    let written = write(places, target, &set)?;
    if let Some((flat, _)) = read(places, target) {
        state.seen.insert(target.id().to_owned(), flat);
    }
    save(state_file, &serde_json::to_string(&state).map_err(|e| e.to_string())?)?;
    Ok(format!("settings sync: {taken} changes taken{}, {written} files written into {}", if first { " (first sync, from 1.8.9)" } else { "" }, target.id()))
}

/// The launcher's sync before a Play: never stops the start, only logs.
pub fn before_play(version_id: &str) {
    let Some(target) = Game::of_version(version_id) else { return };
    let root = crate::util::root();
    match sync(&root.join("settings-sync.json"), &Places::real(root), target) {
        Ok(line) => crate::util::log(&line),
        Err(e) => crate::util::log(&format!("settings sync failed: {e}")),
    }
}

const KEY_NAMES: [(u8, &str); 121] = [
    (0x01, "ESCAPE"),
    (0x02, "1"),
    (0x03, "2"),
    (0x04, "3"),
    (0x05, "4"),
    (0x06, "5"),
    (0x07, "6"),
    (0x08, "7"),
    (0x09, "8"),
    (0x0A, "9"),
    (0x0B, "0"),
    (0x0C, "MINUS"),
    (0x0D, "EQUALS"),
    (0x0E, "BACK"),
    (0x0F, "TAB"),
    (0x10, "Q"),
    (0x11, "W"),
    (0x12, "E"),
    (0x13, "R"),
    (0x14, "T"),
    (0x15, "Y"),
    (0x16, "U"),
    (0x17, "I"),
    (0x18, "O"),
    (0x19, "P"),
    (0x1A, "LBRACKET"),
    (0x1B, "RBRACKET"),
    (0x1C, "RETURN"),
    (0x1D, "LCONTROL"),
    (0x1E, "A"),
    (0x1F, "S"),
    (0x20, "D"),
    (0x21, "F"),
    (0x22, "G"),
    (0x23, "H"),
    (0x24, "J"),
    (0x25, "K"),
    (0x26, "L"),
    (0x27, "SEMICOLON"),
    (0x28, "APOSTROPHE"),
    (0x29, "GRAVE"),
    (0x2A, "LSHIFT"),
    (0x2B, "BACKSLASH"),
    (0x2C, "Z"),
    (0x2D, "X"),
    (0x2E, "C"),
    (0x2F, "V"),
    (0x30, "B"),
    (0x31, "N"),
    (0x32, "M"),
    (0x33, "COMMA"),
    (0x34, "PERIOD"),
    (0x35, "SLASH"),
    (0x36, "RSHIFT"),
    (0x37, "MULTIPLY"),
    (0x38, "LMENU"),
    (0x39, "SPACE"),
    (0x3A, "CAPITAL"),
    (0x3B, "F1"),
    (0x3C, "F2"),
    (0x3D, "F3"),
    (0x3E, "F4"),
    (0x3F, "F5"),
    (0x40, "F6"),
    (0x41, "F7"),
    (0x42, "F8"),
    (0x43, "F9"),
    (0x44, "F10"),
    (0x45, "NUMLOCK"),
    (0x46, "SCROLL"),
    (0x47, "NUMPAD7"),
    (0x48, "NUMPAD8"),
    (0x49, "NUMPAD9"),
    (0x4A, "SUBTRACT"),
    (0x4B, "NUMPAD4"),
    (0x4C, "NUMPAD5"),
    (0x4D, "NUMPAD6"),
    (0x4E, "ADD"),
    (0x4F, "NUMPAD1"),
    (0x50, "NUMPAD2"),
    (0x51, "NUMPAD3"),
    (0x52, "NUMPAD0"),
    (0x53, "DECIMAL"),
    (0x57, "F11"),
    (0x58, "F12"),
    (0x64, "F13"),
    (0x65, "F14"),
    (0x66, "F15"),
    (0x67, "F16"),
    (0x68, "F17"),
    (0x69, "F18"),
    (0x70, "KANA"),
    (0x71, "F19"),
    (0x79, "CONVERT"),
    (0x7B, "NOCONVERT"),
    (0x7D, "YEN"),
    (0x8D, "NUMPADEQUALS"),
    (0x94, "KANJI"),
    (0x9C, "NUMPADENTER"),
    (0x9D, "RCONTROL"),
    (0xB3, "NUMPADCOMMA"),
    (0xB5, "DIVIDE"),
    (0xB7, "SYSRQ"),
    (0xB8, "RMENU"),
    (0xC5, "PAUSE"),
    (0xC7, "HOME"),
    (0xC8, "UP"),
    (0xC9, "PRIOR"),
    (0xCB, "LEFT"),
    (0xCD, "RIGHT"),
    (0xCF, "END"),
    (0xD0, "DOWN"),
    (0xD1, "NEXT"),
    (0xD2, "INSERT"),
    (0xD3, "DELETE"),
    (0xDA, "CLEAR"),
    (0xDB, "LMETA"),
    (0xDC, "RMETA"),
    (0xDD, "APPS"),
    (0xDE, "POWER"),
    (0xDF, "SLEEP"),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn places(dir: &Path) -> Places {
        Places { luka18: dir.join("18"), luka17: dir.join("17"), idek: dir.join("idek") }
    }

    fn put(p: &Path, text: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    fn get(p: &Path) -> String {
        std::fs::read_to_string(p).unwrap()
    }

    fn touch_later(p: &Path, text: &str) {
        std::thread::sleep(std::time::Duration::from_millis(30));
        put(p, text);
    }

    #[test]
    fn syncs_between_luka_and_idek() {
        let dir = std::env::temp_dir().join(format!("luka-settingsync-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let pl = places(&dir);
        let state = dir.join("settings-sync.json");
        put(&pl.luka18.join("options.txt"), "fov:0.6\nrenderClouds:fast\nsoundCategory_master:0.25\nkey_key.attack:-100\nkey_Zoom: magnify:46\nresourcePacks:[\"a.zip\"]\nlastServer:arch.mc:25565\n");
        put(&pl.luka18.join("config/cbui.json"), r#"{"version":3,"options":{"menuLook":"glass"},"modules":{"Keystrokes":{"enabled":true,"x":4.0,"settings":{"Show CPS":true}}}}"#);
        put(&pl.luka18.join("config/hcfopt.json"), "{\"a\":1}");
        put(&pl.luka17.join("options.txt"), "fov:0.0\nclouds:true\nkey_key.attack:-100\n");
        put(&pl.idek.join("options.txt"), "# idek options\nfov:70\nclouds:2\nvolume_master:100\nkey.attack:BUTTON2\nluka.zoom.magnify:NONE\nresource_packs:[]\nlast_server:\nlog_level_file:trace\n");
        put(&pl.idek.join("cbui.json"), r#"{"modules":{"Motion Blur":{"enabled":false}},"options":{"uiFont":0}}"#);

        // First sync into idek: luka 1.8.9's settings, in idek's names and units.
        sync(&state, &pl, Game::Idek).unwrap();
        let idek = get(&pl.idek.join("options.txt"));
        for line in ["fov:94", "clouds:1", "volume_master:25", "key.attack:BUTTON1", "luka.zoom.magnify:C", "last_server:arch.mc:25565", "resource_packs:[]", "log_level_file:trace", "# idek options"] {
            assert!(idek.lines().any(|l| l == line), "{line} in\n{idek}");
        }
        let cbui: Value = serde_json::from_str(&get(&pl.idek.join("cbui.json"))).unwrap();
        assert_eq!(cbui["modules"]["Keystrokes"]["settings"]["Show CPS"], Value::Bool(true));
        assert_eq!(cbui["modules"]["Motion Blur"]["enabled"], Value::Bool(false));
        assert_eq!(cbui["options"]["menuLook"], Value::String("glass".into()));

        // A change in idek reaches 1.7.10 (its clouds option has its own name) and 1.8.9; a change in 1.8.9 made
        // later wins over idek's.
        touch_later(&pl.idek.join("options.txt"), &idek.replace("fov:94", "fov:110").replace("clouds:1", "clouds:0"));
        touch_later(&pl.luka18.join("options.txt"), &get(&pl.luka18.join("options.txt")).replace("key_key.attack:-100", "key_key.attack:-99"));
        sync(&state, &pl, Game::Luka17).unwrap();
        let l17 = get(&pl.luka17.join("options.txt"));
        assert!(l17.contains("fov:1\n") && l17.contains("clouds:false\n") && l17.contains("key_key.attack:-99\n"), "{l17}");
        assert_eq!(get(&pl.luka17.join("config/hcfopt.json")), "{\"a\":1}");
        sync(&state, &pl, Game::Luka18).unwrap();
        let l18 = get(&pl.luka18.join("options.txt"));
        assert!(l18.contains("fov:1\n") && l18.contains("renderClouds:false\n") && l18.contains("resourcePacks:[\"a.zip\"]"), "{l18}");
        sync(&state, &pl, Game::Idek).unwrap();
        assert!(get(&pl.idek.join("options.txt")).lines().any(|l| l == "key.attack:BUTTON2"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn luka_keeps_its_own_settings_and_pack_switches() {
        let dir = std::env::temp_dir().join(format!("luka-settingsync-own-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let pl = places(&dir);
        let state = dir.join("settings-sync.json");
        put(&pl.luka18.join("options.txt"), "fov:0.6\nrenderDistance:16\n");
        put(&pl.luka18.join("config/cbui.json"), r#"{"options":{"menuFps":60,"packFeatures":{"luka.customSky":false,"luka.connectedTextures":false}},"modules":{"Zoom":{"enabled":true}}}"#);
        put(&pl.luka18.join("config/motionblur.json"), "{\"on\":true}");
        put(&pl.luka17.join("options.txt"), "fov:0.2\nrenderDistance:8\n");
        put(&pl.luka17.join("config/cbui.json"), r#"{"options":{"menuFps":30,"packFeatures":{"luka.customSky":false}},"modules":{"Zoom":{"enabled":false}}}"#);

        // The first sync into 1.7.10 leaves its values alone, fills what it lacks, and drops the switch it has no row for.
        sync(&state, &pl, Game::Luka17).unwrap();
        let l17 = get(&pl.luka17.join("options.txt"));
        assert!(l17.contains("fov:0.2\n") && l17.contains("renderDistance:8\n"), "{l17}");
        let cbui: Value = serde_json::from_str(&get(&pl.luka17.join("config/cbui.json"))).unwrap();
        assert_eq!(cbui["options"]["menuFps"], Value::from(30));
        assert_eq!(cbui["modules"]["Zoom"]["enabled"], Value::Bool(false));
        assert_eq!(cbui["options"]["packFeatures"], serde_json::json!({"luka.connectedTextures": false}));
        assert_eq!(get(&pl.luka17.join("config/motionblur.json")), "{\"on\":true}");

        // A later change in 1.8.9 reaches 1.7.10; Custom sky (no row in 1.7.10) still does not.
        touch_later(&pl.luka18.join("options.txt"), "fov:0.9\nrenderDistance:16\n");
        touch_later(&pl.luka18.join("config/cbui.json"), r#"{"options":{"menuFps":60,"packFeatures":{"luka.customSky":true,"luka.connectedTextures":true}},"modules":{"Zoom":{"enabled":true}}}"#);
        sync(&state, &pl, Game::Luka17).unwrap();
        let l17 = get(&pl.luka17.join("options.txt"));
        assert!(l17.contains("fov:0.9\n") && l17.contains("renderDistance:8\n"), "{l17}");
        let cbui: Value = serde_json::from_str(&get(&pl.luka17.join("config/cbui.json"))).unwrap();
        assert_eq!(cbui["options"]["packFeatures"], serde_json::json!({"luka.connectedTextures": true}));
        assert_eq!(cbui["options"]["menuFps"], Value::from(30));

        // 1.8.9 keeps its own values too, and its Custom sky switch is untouched by 1.7.10.
        sync(&state, &pl, Game::Luka18).unwrap();
        let cbui: Value = serde_json::from_str(&get(&pl.luka18.join("config/cbui.json"))).unwrap();
        assert_eq!(cbui["options"]["packFeatures"]["luka.customSky"], Value::Bool(true));
        assert_eq!(cbui["options"]["menuFps"], Value::from(60));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_first_run_does_not_reset_the_other_game() {
        let dir = std::env::temp_dir().join(format!("luka-settingsync-first-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let pl = places(&dir);
        let state = dir.join("settings-sync.json");
        let own18 = "fov:0.6\nmouseSensitivity:0.3\nguiScale:2\nmaxFps:144\nrenderClouds:fast\nsoundCategory_master:0.25\nkey_key.forward:17\nkey_Zoom: magnify:46\nresourcePacks:[\"a.zip\"]\n";
        put(&pl.luka18.join("options.txt"), own18);
        sync(&state, &pl, Game::Luka18).unwrap();

        // The installer's two lines, then the first Play of 1.7.10: 1.8.9's options come along.
        put(&pl.luka17.join("options.txt"), "maxFps:260\r\nenableVsync:false\r\n");
        sync(&state, &pl, Game::Luka17).unwrap();
        let l17 = get(&pl.luka17.join("options.txt"));
        for line in ["maxFps:260", "enableVsync:false", "fov:0.6", "mouseSensitivity:0.3", "guiScale:2", "clouds:true", "soundCategory_master:0.25", "key_Zoom: magnify:46"] {
            assert!(l17.split("\r\n").any(|l| l == line), "{line} in\n{l17}");
        }
        assert!(l17.ends_with("\r\n") && !l17.contains("resourcePacks"), "{l17}");
        assert_eq!(l17.matches("maxFps:").count(), 1);
        assert_eq!(get(&pl.luka18.join("options.txt")), own18);

        // The game writes its whole file: the same values, and options of its own.
        touch_later(&pl.luka17.join("options.txt"), &format!("{l17}difficulty:2\r\nanisotropicFiltering:1\r\n"));
        sync(&state, &pl, Game::Luka18).unwrap();
        assert_eq!(get(&pl.luka18.join("options.txt")), own18);

        // A change made in 1.7.10 afterwards still reaches 1.8.9.
        touch_later(&pl.luka17.join("options.txt"), &get(&pl.luka17.join("options.txt")).replace("guiScale:2", "guiScale:3"));
        sync(&state, &pl, Game::Luka18).unwrap();
        assert_eq!(get(&pl.luka18.join("options.txt")), own18.replace("guiScale:2", "guiScale:3"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A set saved by an older launcher that remembers only the installer's two lines of 1.7.10.
    #[test]
    fn a_full_default_file_after_two_remembered_lines_is_no_change() {
        let dir = std::env::temp_dir().join(format!("luka-settingsync-two-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let pl = places(&dir);
        let state_file = dir.join("settings-sync.json");
        let own18 = "fov:0.6\nmouseSensitivity:0.3\nguiScale:2\nmaxFps:144\nkey_key.forward:44\nsoundCategory_master:0.25\n";
        put(&pl.luka18.join("options.txt"), own18);
        put(&pl.luka18.join("config/hcfopt.json"), "{\"a\":1}");
        put(&pl.luka17.join("options.txt"), "maxFps:260\nenableVsync:false\n");
        let mut state = State { merged: read(&pl, Game::Luka18).unwrap().0, ..State::default() };
        for g in [Game::Luka18, Game::Luka17] {
            state.seen.insert(g.id().into(), read(&pl, g).unwrap().0);
        }
        put(&state_file, &serde_json::to_string(&state).unwrap());
        let defaults = "fov:0.0\nmouseSensitivity:0.5\nguiScale:0\nmaxFps:260\nenableVsync:false\nkey_key.forward:17\nsoundCategory_master:1.0\n";
        touch_later(&pl.luka17.join("options.txt"), defaults);
        touch_later(&pl.luka17.join("config/hcfopt.json"), "{\"a\":0}");
        sync(&state_file, &pl, Game::Luka18).unwrap();
        assert_eq!(get(&pl.luka18.join("options.txt")), own18);
        assert_eq!(get(&pl.luka18.join("config/hcfopt.json")), "{\"a\":1}");
        sync(&state_file, &pl, Game::Luka17).unwrap();
        assert_eq!(get(&pl.luka17.join("options.txt")), defaults);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn older_sets_split_pack_switches() {
        let mut flat = Flat::new();
        flat.insert(format!("cbui:o{SEP}packFeatures"), r#"{"luka.customSky":false,"luka.hdFonts":true}"#.into());
        split_pack_features(&mut flat);
        assert_eq!(flat.get(&pack_key("luka.customSky")).map(String::as_str), Some("false"));
        assert_eq!(flat.get(&pack_key("luka.hdFonts")).map(String::as_str), Some("true"));
        assert!(!flat.contains_key(&format!("cbui:o{SEP}packFeatures")));
        let mut o = serde_json::json!({"options": {"packFeatures": {"luka.customSky": false}}}).as_object().unwrap().clone();
        assert!(write_cbui(Game::Luka17, &mut o, &flat));
        assert_eq!(o["options"]["packFeatures"], serde_json::json!({}));
    }

    /// Tries a sync on copies: `LUKA_SYNC_TRY=<dir with 18, 17, idek>`.
    #[test]
    #[ignore]
    fn try_on_copies() {
        let Ok(dir) = std::env::var("LUKA_SYNC_TRY") else { return };
        let dir = PathBuf::from(dir);
        let pl = places(&dir);
        for g in [Game::Idek, Game::Luka17, Game::Luka18] {
            println!("{}", sync(&dir.join("settings-sync.json"), &pl, g).unwrap());
        }
    }

    #[test]
    fn binds_both_ways() {
        for (name, code) in [("NONE", 0), ("BUTTON1", -100), ("BUTTON3", -98), ("C", 46), ("LSHIFT", 42), ("CHAR:é", 256 + 'é' as i32)] {
            assert_eq!(bind_code(name), Some(code), "{name}");
            assert_eq!(bind_name(code).as_deref(), Some(name), "{code}");
        }
    }
}
