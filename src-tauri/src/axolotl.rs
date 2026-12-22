//! AxolotlClient's settings as luka's: it is a mod inside an ordinary game folder and keeps its settings in one JSON
//! file per profile, categories inside categories, every value as text. What luka has too (HUD boxes and where they
//! are, zoom, freelook, motion blur ...) is turned into luka's `config/cbui.json`. Its file is only read.

use serde_json::{json, Map, Value};
use std::path::Path;

const LARGEST: u64 = 8 * 1024 * 1024;

/// luka's values for one import: `cards` = card -> its fields, `options` = luka's own video options.
#[derive(Debug, Default, PartialEq)]
pub struct Set {
    pub cards: Map<String, Value>,
    pub options: Map<String, Value>,
    /// Resource pack skies (only 1.8.9 has the switch).
    pub custom_sky: Option<bool>,
}

fn json_file(p: &Path) -> Option<Value> {
    if std::fs::metadata(p).ok()?.len() > LARGEST {
        return None;
    }
    serde_json::from_slice(&std::fs::read(p).ok()?).ok()
}

/// The settings of the profile in use in this game folder (None: no AxolotlClient here).
fn config(dir: &Path) -> Option<Value> {
    let home = dir.join("config").join("axolotlclient");
    let profile = json_file(&home.join("profiles").join("profiles.json"))
        .and_then(|p| p.get("current")?.as_str().map(str::to_owned))
        .filter(|id| !id.is_empty() && !id.contains(['/', '\\', ':']) && !id.contains(".."));
    let all = profile
        .and_then(|id| json_file(&home.join("profiles").join(id).join("axolotlclient.json")))
        .or_else(|| json_file(&home.join("axolotlclient.json")))
        .or_else(|| json_file(&dir.join("config").join("AxolotlClient.json")))?;
    let inner = match all.get("config") {
        Some(c) if c.is_object() => c.clone(),
        _ => all,
    };
    inner.is_object().then_some(inner)
}

/// What luka takes from this folder; `gui` is its window in GUI units.
pub fn read(dir: &Path, gui: (f64, f64)) -> Option<Set> {
    config(dir).map(|c| convert(&c, gui))
}

/// A category of its settings.
#[derive(Clone, Copy)]
struct Part<'a>(Option<&'a Value>);

impl<'a> Part<'a> {
    fn part(self, name: &str) -> Part<'a> {
        Part(self.0.and_then(|v| v.get(name)).filter(|v| v.is_object()))
    }
    fn text(self, name: &str) -> Option<String> {
        match self.0?.get(name)? {
            Value::String(s) => Some(s.clone()),
            v @ (Value::Bool(_) | Value::Number(_)) => Some(v.to_string()),
            _ => None,
        }
    }
    fn on(self, name: &str) -> Option<bool> {
        self.text(name)?.parse().ok()
    }
    fn number(self, name: &str) -> Option<f64> {
        self.text(name)?.parse::<f64>().ok().filter(|n| n.is_finite())
    }
    /// A colour as luka keeps it (a signed ARGB number) and whether it runs through the rainbow.
    fn color(self, name: &str) -> Option<(i32, bool)> {
        let text = self.text(name)?;
        let mut parts = text.split(';');
        let first = parts.next()?.trim();
        let argb = match first.strip_prefix('#') {
            Some(h) if h.len() == 6 => 0xFF00_0000 | u32::from_str_radix(h, 16).ok()?,
            Some(h) if h.len() == 8 => u32::from_str_radix(h, 16).ok()?,
            Some(_) => return None,
            None => first.parse::<i32>().ok()? as u32,
        };
        Some((argb as i32, parts.next().is_some_and(|c| c.trim() == "true")))
    }
    /// The last word of a choice, in small letters without `_` ("anchorpoint.TOP_LEFT" -> "topleft").
    fn choice(self, name: &str) -> Option<String> {
        self.text(name).map(|t| t.rsplit('.').next().unwrap_or("").replace('_', "").to_lowercase())
    }
}

/// luka's cards, filled one value at a time.
struct Cards(Map<String, Value>);

impl Cards {
    fn card(&mut self, name: &str) -> &mut Map<String, Value> {
        self.0.entry(name).or_insert_with(|| json!({})).as_object_mut().unwrap()
    }
    fn on(&mut self, card: &str, v: Option<bool>) {
        if let Some(v) = v {
            self.card(card).insert("enabled".into(), json!(v));
        }
    }
    fn set(&mut self, card: &str, name: &str, v: Option<Value>) {
        if let Some(v) = v {
            self.card(card).entry("settings").or_insert_with(|| json!({})).as_object_mut().unwrap().insert(name.into(), v);
        }
    }
    fn flag(&mut self, card: &str, name: &str, v: Option<bool>) {
        self.set(card, name, v.map(|v| json!(v)));
    }
    fn number(&mut self, card: &str, name: &str, v: Option<f64>, low: f64, high: f64) {
        self.set(card, name, v.map(|v| json!((v.clamp(low, high) * 100.0).round() / 100.0)));
    }
}

/// Its HUD boxes that luka has: name, luka's card, usual size, whether switching it off there may switch luka's off
/// (its "off" shows Minecraft's own, luka's "off" hides the thing).
const BOXES: [(&str, &str, f64, f64, bool); 13] = [
    ("fpshud", "FPS", 53.0, 13.0, true),
    ("cpshud", "CPS", 53.0, 13.0, true),
    ("pinghud", "Ping", 53.0, 13.0, true),
    ("reachhud", "Reach", 53.0, 13.0, true),
    ("combohud", "Combo", 53.0, 13.0, true),
    ("coordshud", "Coordinates", 79.0, 31.0, true),
    ("armorhud", "Armour status", 20.0, 100.0, true),
    ("potionshud", "Potion status", 50.0, 200.0, true),
    ("keystrokehud", "Keystrokes", 53.0, 61.0, true),
    ("togglesprint", "Toggle sprint", 100.0, 13.0, true),
    ("mousemovementhud", "Mouse Movement", 53.0, 35.0, true),
    ("scoreboardhud", "Scoreboard", 200.0, 146.0, false),
    ("bossbarhud", "Boss bar", 184.0, 24.0, false),
];

/// Which part of a box its saved point is, from its corner choice (0 = left or top, 0.5 = middle, 1 = right or bottom).
fn handle(anchor: Option<&str>) -> (f64, f64) {
    let a = anchor.unwrap_or("topleft");
    let x = if a.ends_with("left") { 0.0 } else if a.ends_with("right") { 1.0 } else { 0.5 };
    let y = if a.starts_with("top") { 0.0 } else if a.starts_with("bottom") { 1.0 } else { 0.5 };
    (x, y)
}

/// One axis of a place: luka's third of the screen (0, 1, 2) and the distance from there.
fn axis(start: f64, size: f64, screen: f64) -> (usize, f64) {
    let start = start.clamp(0.0, (screen - size).max(0.0));
    let middle = start + size / 2.0;
    let round = |v: f64| (v * 10.0).round() / 10.0;
    if middle < screen / 3.0 {
        (0, round(start - 2.0))
    } else if middle < screen * 2.0 / 3.0 {
        (1, round(middle - screen / 2.0))
    } else {
        (2, round(start + size - screen + 2.0))
    }
}

/// Its places are parts (0 to 1) of the window.
fn place(cards: &mut Cards, card: &str, hud: Part, size: (f64, f64), gui: (f64, f64)) {
    const ANCHORS: [&str; 9] = ["TOP_LEFT", "TOP_CENTER", "TOP_RIGHT", "CENTER_LEFT", "CENTER", "CENTER_RIGHT", "BOTTOM_LEFT", "BOTTOM_CENTER", "BOTTOM_RIGHT"];
    let scale = hud.number("scale").filter(|s| *s > 0.0).unwrap_or(1.0).clamp(0.5, 2.0);
    let (Some(x), Some(y)) = (hud.number("x"), hud.number("y")) else { return };
    if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
        return;
    }
    let (w, h) = (size.0 * scale, size.1 * scale);
    let (hx, hy) = handle(hud.choice("anchorpoint").as_deref());
    let (col, dx) = axis(x * gui.0 - hx * w, w, gui.0);
    let (row, dy) = axis(y * gui.1 - hy * h, h, gui.1);
    let c = cards.card(card);
    c.insert("anchor".into(), json!(ANCHORS[row * 3 + col]));
    c.insert("x".into(), json!(dx));
    c.insert("y".into(), json!(dy));
    c.insert("scale".into(), json!(scale));
}

fn boxes(cards: &mut Cards, all: Part, gui: (f64, f64)) {
    let huds = all.part("hud");
    for (name, card, w, h, off) in BOXES {
        let hud = huds.part(name);
        let Some(on) = hud.on("enabled") else { continue };
        if on || off {
            cards.on(card, Some(on));
        }
        // a box that is off there keeps luka's own place
        if !on {
            continue;
        }
        place(cards, card, hud, (w, h), gui);
        if card == "Boss bar" || card == "Mouse Movement" {
            continue;
        }
        cards.flag(card, "Text shadow", hud.on("shadow"));
        cards.flag(card, "Background", hud.on("background"));
        let back = hud.color("bgcolor").or_else(|| hud.color("backgroundcolor"));
        cards.set(card, "Background color", back.map(|c| json!(c.0)));
        if card == "Scoreboard" {
            continue;
        }
        cards.flag(card, "Border", hud.on("outline"));
        if let Some((c, rainbow)) = hud.color("outlinecolor") {
            cards.set(card, "Border color", Some(json!(c)));
            cards.flag(card, "Chroma border", Some(rainbow));
        }
        if let Some((c, rainbow)) = hud.color("textcolor") {
            cards.set(card, "Text color", Some(json!(c)));
            cards.flag(card, "Chroma text", Some(rainbow));
        }
    }
    let on = |name: &str| huds.part(name).on("enabled") == Some(true);
    if on("cpshud") {
        cards.flag("CPS", "Right clicks", huds.part("cpshud").on("rightcps"));
    }
    if on("reachhud") {
        cards.number("Reach", "Decimals", huds.part("reachhud").number("decimalplaces"), 0.0, 3.0);
    }
    if on("coordshud") {
        cards.flag("Coordinates", "Numbers only", huds.part("coordshud").on("minimal"));
    }
    if on("armorhud") {
        let armor = huds.part("armorhud");
        if armor.on("show_durability_num") == Some(true) {
            cards.set("Armour status", "Durability", Some(json!("Remaining")));
        }
        let held = armor.0.and_then(|a| a.as_object()).and_then(|a| a.keys().find(|k| k.contains("main_hand_item_position")));
        if let Some(at) = held.and_then(|k| armor.choice(k)) {
            cards.flag("Armour status", "Show held item", Some(at != "disabled"));
        }
    }
    if on("potionshud") {
        let p = huds.part("potionshud");
        let names = p.on("showEffectNames").map(|n| n && p.on("iconsonly") != Some(true));
        cards.flag("Potion status", "Show names", names);
        cards.set("Potion status", "Time color", p.color("potionshud.timer_text_color").map(|c| json!(c.0)));
    }
    if on("keystrokehud") {
        let k = huds.part("keystrokehud");
        cards.set("Keystrokes", "Pressed text color", k.color("heldtextcolor").map(|c| json!(c.0)));
        if let Some((c, rainbow)) = k.color("heldbackgroundcolor") {
            cards.set("Keystrokes", "Pressed color", Some(json!(c)));
            cards.flag("Keystrokes", "Chroma pressed keys", Some(rainbow));
        }
        cards.number("Keystrokes", "Animation time", k.number("keystrokes.animation_time"), 0.0, 300.0);
    }
    if on("scoreboardhud") {
        cards.flag("Scoreboard", "Hide red score numbers", huds.part("scoreboardhud").on("scores").map(|s| !s));
    }
    let sprint = huds.part("togglesprint");
    if let (Some(run), sneak) = (sprint.on("toggleSprint"), sprint.on("toggleSneak")) {
        let used = run || sneak == Some(true);
        if used {
            // the switch works there without its box
            cards.on("Toggle sprint", Some(true));
            cards.card("Toggle sprint").insert("hudVisible".into(), json!(on("togglesprint")));
        }
        if used || on("togglesprint") {
            cards.set("Toggle sprint", "Sprint", Some(json!(if run { "Toggle" } else { "Off" })));
            cards.flag("Toggle sprint", "Toggle sneak", sneak);
        }
    }
    // off there is Minecraft's own crosshair; only a crosshair they made is worth taking
    let cross = huds.part("crosshairhud");
    if cross.on("enabled") == Some(true) {
        let shape = match cross.choice("crosshair_type").as_deref() {
            Some("cross") => Some("Cross"),
            Some("dot") => Some("Dot"),
            _ => None, // drawn or from a pack: luka cannot read those
        };
        if let Some(shape) = shape {
            cards.on("Crosshair", Some(true));
            cards.set("Crosshair", "Default - shape", Some(json!(shape)));
            cards.set("Crosshair", "Default - colour", cross.color("defaultcolor").map(|c| json!(c.0)));
            cards.flag("Crosshair", "Default - invert background", cross.on("applyBlend"));
            cards.flag("Crosshair", "Default - third person", cross.on("showInF5"));
        }
    }
}

fn convert(all: &Value, gui: (f64, f64)) -> Set {
    let all = Part(Some(all));
    let mut cards = Cards(Map::new());
    let c = &mut cards;
    let mut options = Map::new();
    boxes(c, all, gui);

    let r = all.part("rendering");
    c.on("Fullbright", r.on("fullBright"));
    if let Some(v) = r.on("dynamicFov") {
        c.on("FOVChanger", Some(true));
        c.flag("FOVChanger", "Dynamic FOV", Some(v));
    }
    if let Some(v) = r.on("noHurtCam") {
        c.flag("Camera", "Camera hurt tilt off", Some(v));
        c.flag("Camera", "Hand hurt tilt off", Some(v));
    }
    if let Some(v) = r.on("lowFire") {
        c.number("Overlay Tweaks", "Lower the flames", Some(if v { 30.0 } else { 0.0 }), 0.0, 50.0);
    }
    if let Some((color, _)) = r.color("hitColor") {
        c.on("DamageTint", Some(true));
        c.set("DamageTint", "Hurt overlay colour", Some(json!(color)));
    }
    if r.on("noRain") == Some(true) {
        c.on("Custom Weather", Some(true));
        c.set("Custom Weather", "Current Weather", Some(json!("Clear")));
    }
    if let Some(v) = r.on("removeVignette") {
        options.insert("vignette".into(), json!(!v));
    }
    if let Some(v) = r.number("cloudHeight") {
        options.insert("cloudHeight".into(), json!(v.clamp(64.0, 256.0).round() as i64));
    }
    if let Some(v) = r.part("fpsLimiter").on("enabled") {
        options.insert("unfocusedLimit".into(), json!(v));
    }

    let time = r.part("timeChanger");
    c.on("Time Changer", time.on("enabled"));
    // 0 is six in the morning; luka's slider has half hours
    c.number("Time Changer", "Hour of day", time.number("time").map(|t| ((t / 1000.0 + 6.0).rem_euclid(24.0) * 2.0).round() / 2.0), 0.0, 24.0);

    let lines = r.part("blockOutlines");
    c.on("Block Overlay", lines.on("enabled"));
    if lines.on("enabled") == Some(true) {
        c.flag("Block Overlay", "Outline", Some(true));
        c.flag("Block Overlay", "Fill", Some(false));
        if let Some((color, rainbow)) = lines.color("color") {
            c.set("Block Overlay", "Outline color", Some(json!(color)));
            c.flag("Block Overlay", "Chroma", Some(rainbow));
        }
        c.number("Block Overlay", "Outline width", lines.number("outlineWidth"), 1.0, 8.0);
    }

    let zoom = r.part("zoom");
    c.number("Zoom", "Magnification", zoom.number("zoomDivisor").map(f64::round), 1.0, 50.0);
    c.flag("Zoom", "Mouse wheel refines zoom", zoom.on("zoomScrolling"));
    c.number("Zoom", "Slow aim when magnified (%)", zoom.on("decreaseSensitivity").map(|v| if v { 100.0 } else { 0.0 }), 0.0, 100.0);
    c.number("Zoom", "Smooth aim while zoomed", zoom.on("smoothCamera").map(|v| if v { 50.0 } else { 0.0 }), 0.0, 100.0);

    c.on("Menu Blur", r.part("menublur").on("enabled"));
    let blur = r.part("motionBlur");
    c.on("Motion Blur", blur.on("enabled"));
    c.number("Motion Blur", "Level", blur.number("strength").map(|s| (s / 10.0).round()), 1.0, 10.0);
    c.flag("Motion Blur", "Blur while in menus", blur.on("inGuis"));
    let tnt = r.part("tnttime");
    c.on("TNTCountdown", tnt.on("enabled"));
    c.number("TNTCountdown", "Decimals", tnt.number("decimalplaces"), 0.0, 3.0);

    let tags = all.part("nametagOptions");
    c.flag("Nametags", "Show my own name", tags.on("showOwnNametag"));
    c.flag("Nametags", "Shadow under letters", tags.on("useShadows"));
    c.flag("Nametags", "Box behind name", tags.on("nametagBackground"));

    // its raw mouse is off by default and luka's is on: only "on" says anything
    if all.part("general").on("rawMouseInput") == Some(true) {
        c.on("Raw Input", Some(true));
    }

    let look = all.part("freelook");
    c.on("Freelook", look.on("enabled"));
    c.set("Freelook", "Key behaviour", look.on("toggle").map(|t| json!(if t { "Press on / press off" } else { "While held" })));
    c.flag("Freelook", "Reverse up and down", look.on("invert"));
    let view = look.choice("perspective").and_then(|p| [("back", "Behind you"), ("front", "Facing you"), ("first", "Own eyes")].iter().find(|(k, _)| p.contains(k)).map(|(_, v)| *v));
    c.set("Freelook", "Camera view while looking", view.map(|v| json!(v)));

    let nick = all.part("hypixel-mods").part("nickhider");
    let hides = [("hideOwnName", "Hide my name"), ("hideOwnSkin", "Hide my skin"), ("hideOtherSkins", "Hide other skins")];
    let hidden: Vec<_> = hides.iter().filter_map(|(k, v)| nick.on(k).map(|on| (*v, on))).collect();
    if !hidden.is_empty() {
        c.on("Nick Hider", Some(hidden.iter().any(|h| h.1)));
        for (name, on) in hidden {
            c.flag("Nick Hider", name, Some(on));
        }
        c.set("Nick Hider", "Fake name", nick.text("hiddenNameSelf").filter(|n| !n.trim().is_empty() && n.chars().count() <= 32).map(|n| json!(n)));
    }

    Set { cards: cards.0, options, custom_sky: r.on("customSky") }
}

/// luka's settings file with these values set; everything else in it stays. None: the file there is not one of luka's.
pub fn merge(now: &str, set: &Set, sky_too: bool) -> Option<String> {
    let mut all: Value = if now.trim().is_empty() { json!({ "version": 2 }) } else { serde_json::from_str(now).ok()? };
    let top = all.as_object_mut()?;
    fn inside<'a>(o: &'a mut Map<String, Value>, k: &str) -> Option<&'a mut Map<String, Value>> {
        o.entry(k).or_insert_with(|| json!({})).as_object_mut()
    }
    let options = inside(top, "options")?;
    for (k, v) in &set.options {
        options.insert(k.clone(), v.clone());
    }
    if let (Some(sky), true) = (set.custom_sky, sky_too) {
        inside(options, "packFeatures")?.insert("luka.customSky".into(), json!(sky));
    }
    let modules = inside(top, "modules")?;
    for (name, card) in &set.cards {
        let mine = inside(modules, name)?;
        for (k, v) in card.as_object()? {
            if k == "settings" {
                let settings = inside(mine, "settings")?;
                for (k, v) in v.as_object()? {
                    settings.insert(k.clone(), v.clone());
                }
            } else {
                mine.insert(k.clone(), v.clone());
            }
        }
    }
    serde_json::to_string_pretty(&all).ok()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A made-up settings file with something in every part luka takes.
    pub const SAMPLE: &str = r##"{"version":"5.0.0","config":{
      "general":{"rawMouseInput":"true","customWindowTitle":"true"},
      "nametagOptions":{"showOwnNametag":"true","useShadows":"true","nametagBackground":"false"},
      "rendering":{"customSky":"false","cloudHeight":"400","dynamicFov":"false","fullBright":"true","removeVignette":"true","lowFire":"true",
        "hitColor":"#4D00FF00;false;1.0","noHurtCam":"true","noRain":"true",
        "timeChanger":{"enabled":"true","time":"18000"},
        "blockOutlines":{"enabled":"true","color":"#DD102030;true;1.0","outlineWidth":"10"},
        "zoom":{"zoomDivisor":"6.0","zoomSpeed":"7.5","zoomScrolling":"true","decreaseSensitivity":"false","smoothCamera":"true"},
        "menublur":{"enabled":"true","strength":"8"},
        "motionBlur":{"enabled":"true","strength":"72.0","inGuis":"true"},
        "tnttime":{"enabled":"false","decimalplaces":"6"},
        "fpsLimiter":{"enabled":"true","reduceFPS":"true"}},
      "freelook":{"enabled":"true","mode":"freelook","invert":"true","perspective":"THIRD_PERSON_FRONT","toggle":"true"},
      "hypixel-mods":{"nickhider":{"hiddenNameSelf":"Somebody","hideOwnName":"true","hideOwnSkin":"false","hideOtherSkins":"true"}},
      "hud":{"enabled":"true",
        "fpshud":{"enabled":"false","x":"0.5","y":"0.5","scale":"1.0"},
        "cpshud":{"enabled":"true","scale":"1.5","x":"1.0","y":"0.0","anchorpoint":"anchorpoint.TOP_RIGHT","textcolor":"#FFFF0000;true;1.0","shadow":"false","background":"true","bgcolor":"#64000000","outline":"true","outlinecolor":"#FFFFFFFF;false;1.0","rightcps":"true"},
        "coordshud":{"enabled":"true","scale":"1.0","x":"0.25","y":"0.5","anchorpoint":"MIDDLE_LEFT","minimal":"true"},
        "keystrokehud":{"enabled":"true","scale":"1.0","x":"0.9","y":"0.9","heldtextcolor":"#FF000000","heldbackgroundcolor":"#64FFFFFF"},
        "scoreboardhud":{"enabled":"false","x":"0.0","y":"0.0"},
        "togglesprint":{"enabled":"false","toggleSprint":"true","toggleSneak":"false","x":"0","y":"0"},
        "crosshairhud":{"enabled":"true","crosshair_type":"DOT","defaultcolor":"#FF00FF00","applyBlend":"false","showInF5":"true"},
        "memoryhud":{"enabled":"true","x":"0.1","y":"0.1"}}}}"##;

    fn sample() -> Set {
        let all: Value = serde_json::from_str(SAMPLE).unwrap();
        convert(&all["config"], (640.0, 360.0))
    }

    fn setting<'a>(s: &'a Set, card: &str, name: &str) -> &'a Value {
        &s.cards[card]["settings"][name]
    }

    #[test]
    fn takes_every_setting_luka_has_too() {
        let s = sample();
        for (card, on) in [
            ("Fullbright", true), ("Raw Input", true), ("Time Changer", true), ("Block Overlay", true), ("Menu Blur", true), ("Motion Blur", true), ("TNTCountdown", false), ("Freelook", true), ("Nick Hider", true),
            ("Custom Weather", true), ("FPS", false), ("CPS", true), ("Coordinates", true), ("Keystrokes", true), ("Toggle sprint", true), ("Crosshair", true), ("FOVChanger", true), ("DamageTint", true),
        ] {
            assert_eq!(s.cards[card]["enabled"], json!(on), "{card}");
        }
        for (card, name, v) in [
            ("Nametags", "Show my own name", json!(true)), ("Nametags", "Shadow under letters", json!(true)), ("Nametags", "Box behind name", json!(false)),
            ("FOVChanger", "Dynamic FOV", json!(false)), ("Camera", "Camera hurt tilt off", json!(true)), ("Camera", "Hand hurt tilt off", json!(true)), ("Overlay Tweaks", "Lower the flames", json!(30.0)),
            ("DamageTint", "Hurt overlay colour", json!(0x4D00FF00)), ("Time Changer", "Hour of day", json!(0.0)), ("Block Overlay", "Outline color", json!(0xDD102030u32 as i32)), ("Block Overlay", "Chroma", json!(true)),
            ("Block Overlay", "Outline width", json!(8.0)), ("Zoom", "Magnification", json!(6.0)), ("Zoom", "Mouse wheel refines zoom", json!(true)), ("Zoom", "Slow aim when magnified (%)", json!(0.0)),
            ("Motion Blur", "Level", json!(7.0)), ("Motion Blur", "Blur while in menus", json!(true)), ("TNTCountdown", "Decimals", json!(3.0)),
            ("Freelook", "Key behaviour", json!("Press on / press off")), ("Freelook", "Camera view while looking", json!("Facing you")), ("Freelook", "Reverse up and down", json!(true)),
            ("Nick Hider", "Fake name", json!("Somebody")), ("Nick Hider", "Hide my name", json!(true)), ("Nick Hider", "Hide my skin", json!(false)), ("Nick Hider", "Hide other skins", json!(true)),
            ("CPS", "Text color", json!(0xFFFF0000u32 as i32)), ("CPS", "Chroma text", json!(true)), ("CPS", "Text shadow", json!(false)), ("CPS", "Border", json!(true)), ("CPS", "Right clicks", json!(true)),
            ("Coordinates", "Numbers only", json!(true)), ("Keystrokes", "Pressed color", json!(0x64FFFFFF)), ("Toggle sprint", "Sprint", json!("Toggle")), ("Crosshair", "Default - shape", json!("Dot")),
            ("Crosshair", "Default - invert background", json!(false)),
        ] {
            assert_eq!(setting(&s, card, name), &v, "{card}: {name}");
        }
        assert_eq!(Value::Object(s.options.clone()), json!({ "vignette": false, "cloudHeight": 256, "unfocusedLimit": true }));
        assert_eq!(s.custom_sky, Some(false));
        // Minecraft's own scoreboard was on there: luka's must not go; boxes luka does not have are left out
        assert!(!s.cards.contains_key("Scoreboard"));
        assert_eq!(s.cards["Toggle sprint"]["hudVisible"], json!(false));
    }

    #[test]
    fn boxes_land_where_they_were() {
        let s = sample();
        let at = |card: &str| (s.cards[card]["anchor"].as_str().unwrap().to_owned(), s.cards[card]["x"].as_f64().unwrap(), s.cards[card]["y"].as_f64().unwrap(), s.cards[card]["scale"].as_f64().unwrap());
        // top right corner of the window: 2 past luka's own margin
        assert_eq!(at("CPS"), ("TOP_RIGHT".into(), 2.0, -2.0, 1.5));
        // left edge at 160 of 640, middle of the height: its centre (199.5) is in the left third
        assert_eq!(at("Coordinates"), ("CENTER_LEFT".into(), 158.0, 0.0, 1.0));
        // 61 high at 324 would leave the window: moved up until it fits
        assert_eq!(at("Keystrokes"), ("BOTTOM_RIGHT".into(), -9.0, 2.0, 1.0));
        // off there: no place is taken
        assert!(s.cards["FPS"].get("anchor").is_none());
    }

    #[test]
    fn finds_the_profile_in_use_and_older_files() {
        let d = std::env::temp_dir().join(format!("luka-axolotl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let put = |p: &str, t: &str| {
            let p = d.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, t).unwrap();
        };
        let bright = |b: bool| read(&d, (640.0, 360.0)).map(|s| s.cards["Fullbright"]["enabled"] == json!(b));
        assert_eq!(read(&d, (640.0, 360.0)), None);
        put("config/AxolotlClient.json", r#"{"rendering":{"fullBright":"true"}}"#);
        assert_eq!(bright(true), Some(true));
        put("config/axolotlclient/axolotlclient.json", r#"{"version":"5.0.0","config":{"rendering":{"fullBright":"false"}}}"#);
        assert_eq!(bright(false), Some(true));
        put("config/axolotlclient/profiles/profiles.json", r#"{"current":"b1","available":[{"name":"A","id":"a1"},{"name":"B","id":"b1"}]}"#);
        put("config/axolotlclient/profiles/a1/axolotlclient.json", r#"{"config":{"rendering":{"fullBright":"false"}}}"#);
        put("config/axolotlclient/profiles/b1/axolotlclient.json", r#"{"config":{"rendering":{"fullBright":"true"}}}"#);
        assert_eq!(bright(true), Some(true));
        // a profile name that is a path is never followed
        put("config/axolotlclient/profiles/profiles.json", r#"{"current":"../../../x"}"#);
        assert_eq!(bright(false), Some(true));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn broken_values_are_left_out() {
        let s = convert(&json!({ "rendering": { "fullBright": "maybe", "hitColor": "#12", "cloudHeight": "NaN", "zoom": "no" }, "hud": { "cpshud": { "enabled": "true", "x": "7", "y": "nope", "textcolor": "red" } } }), (640.0, 360.0));
        assert_eq!(s.cards.keys().collect::<Vec<_>>(), ["CPS"]);
        assert_eq!(s.cards["CPS"], json!({ "enabled": true }));
        assert!(s.options.is_empty());
    }

    #[test]
    fn merging_keeps_everything_else() {
        let now = r#"{"version":3,"options":{"fxaa":true,"vignette":true},"modules":{"Zoom":{"enabled":false,"settings":{"Key mode":"Hold","Magnification":4.0}},"Alerts":{"enabled":true}}}"#;
        let out: Value = serde_json::from_str(&merge(now, &sample(), true).unwrap()).unwrap();
        assert_eq!(out["version"], json!(3));
        assert_eq!(out["options"]["fxaa"], json!(true));
        assert_eq!(out["options"]["vignette"], json!(false));
        assert_eq!(out["options"]["packFeatures"], json!({ "luka.customSky": false }));
        assert_eq!(out["modules"]["Alerts"], json!({ "enabled": true }));
        assert_eq!(out["modules"]["Zoom"]["enabled"], json!(false));
        assert_eq!(out["modules"]["Zoom"]["settings"]["Key mode"], json!("Hold"));
        assert_eq!(out["modules"]["Zoom"]["settings"]["Magnification"], json!(6.0));
        let fresh: Value = serde_json::from_str(&merge("", &sample(), false).unwrap()).unwrap();
        assert_eq!(fresh["version"], json!(2));
        assert!(fresh["options"].get("packFeatures").is_none());
        assert_eq!(merge("not json", &sample(), true), None);
    }
}
