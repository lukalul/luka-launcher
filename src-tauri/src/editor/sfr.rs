//! Reads what the editor needs from a SubFrame recording (.sfr) without starting the game: its Minecraft version, the
//! player, the length, the moments of the player's kills (from the recorded chat, same rules as SubFrame's KillMarks) and
//! hits, and who else was there.

use fancy_regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

const MAGIC_18: &[u8; 4] = b"SFR1";
const MAGIC_17: &[u8; 4] = b"SF17";
const VERSION: i32 = 16;
const REC_FRAME: u8 = 3;
const REC_PACKET: u8 = 1;
const REC_TICK: u8 = 2;
const REC_TICK_START: u8 = 5;
/// a small JPEG of the view, once a second (recordings since 2026-12-30)
const REC_PICTURE: u8 = 10;
const JOIN: i32 = 0x01;
const STATUS: i32 = 0x1a;
const HURT: u8 = 2;
const SPAWN_MOB: i32 = 0x0f;
const MOVE: i32 = 0x15;
const MOVE_LOOK: i32 = 0x17;
const TELEPORT: i32 = 0x18;
/// Where a tick record says whether the player's arm is swinging: the type, the tick, 6 doubles, 16 floats and an int
/// come before it.
const SWINGING: usize = 1 + 4 + 6 * 8 + 16 * 4 + 4;
/// The server's answer to a hit can take this long (nanoseconds).
const ANSWER: i64 = 450_000_000;
const CHAT: i32 = 2;
const SPAWN_PLAYER: i32 = 0x0c;
const TAB_LIST: i32 = 0x38;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub mc: String,
    pub player: String,
    pub duration: f64,
    /// pictures the game drew that the recording kept; 0 in info files from before this was written down
    #[serde(default)]
    pub frames: usize,
    pub kills: Vec<Kill>,
    /// kept in a file of its own (`players_of`), so info files written before there was a list stay good
    #[serde(skip)]
    pub players: Vec<Player>,
    /// kept in a file of its own too (`hits`)
    #[serde(skip)]
    pub hits: Vec<Hit>,
    /// seconds and JPEG; the timeline shows them until the preview copy is there
    #[serde(skip)]
    pub pictures: Vec<(f64, Vec<u8>)>,
}

/// A moment something the player hit turned red, `s` = how much it counts (a kill counts three times).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Hit {
    pub t: f64,
    pub s: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Kill {
    pub t: f64,
    pub victim: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Player {
    pub name: String,
    /// was close enough to be drawn; the others were only in the player list
    pub near: bool,
}

struct In<R: Read>(R);

impl<R: Read> In<R> {
    fn bytes<const N: usize>(&mut self) -> std::io::Result<[u8; N]> {
        let mut b = [0u8; N];
        self.0.read_exact(&mut b)?;
        Ok(b)
    }
    fn i32(&mut self) -> std::io::Result<i32> {
        Ok(i32::from_be_bytes(self.bytes()?))
    }
    fn utf(&mut self) -> std::io::Result<String> {
        let n = u16::from_be_bytes(self.bytes()?) as usize;
        let mut b = vec![0u8; n];
        self.0.read_exact(&mut b)?;
        Ok(String::from_utf8_lossy(&b).into_owned())
    }
}

/// Only the version, read in a moment: which game has to render this recording.
pub fn version(path: &Path) -> Result<&'static str, String> {
    let f = File::open(path).map_err(|e| e.to_string())?;
    let mut i = In(flate2::read::GzDecoder::new(BufReader::new(f)));
    head(&mut i)
}

fn head<R: Read>(i: &mut In<R>) -> Result<&'static str, String> {
    let magic: [u8; 4] = i.bytes().map_err(|_| "This file is not a luka recording".to_string())?;
    let mc = match &magic {
        MAGIC_18 => "1.8.9",
        MAGIC_17 => "1.7.10",
        _ => return Err("This file is not a luka recording".into()),
    };
    let version = i.i32().map_err(|e| e.to_string())?;
    if version != VERSION {
        return Err(format!("This recording was made by a different luka version (format {version})"));
    }
    Ok(mc)
}

/// Reads the whole recording once. A recording that was cut off (the game was closed) gives what is there.
pub fn read(path: &Path) -> Result<Info, String> {
    let f = File::open(path).map_err(|e| e.to_string())?;
    let mut i = In(BufReader::with_capacity(1 << 17, flate2::read::GzDecoder::new(BufReader::with_capacity(1 << 17, f))));
    let mc = head(&mut i)?;
    let mut header = || -> std::io::Result<String> {
        let player = i.utf()?;
        i.utf()?; // uuid
        i.bytes::<4>()?; // fov
        i.bytes::<4>()?; // render distance
        i.bytes::<1>()?; // view bobbing
        i.bytes::<8>()?; // seed
        Ok(player)
    };
    let player = header().map_err(|e| e.to_string())?;
    let finder = KillFinder::new(&player);
    let mut people = People::new(mc == "1.7.10");
    let (mut first, mut last) = (None::<i64>, 0i64);
    let mut kills: Vec<(i64, String)> = vec![];
    let mut hits = Hits::new(mc == "1.7.10");
    let mut tick_at = 0;
    let mut pictures: Vec<(i64, Vec<u8>)> = vec![];
    let mut rec = Vec::new();
    while let Ok(len) = i.i32() {
        if len <= 0 || len > (64 << 20) {
            break;
        }
        rec.resize(len as usize, 0);
        if i.0.read_exact(&mut rec).is_err() {
            break;
        }
        match rec[0] {
            REC_FRAME if rec.len() >= 9 => {
                let t = i64::from_be_bytes(rec[1..9].try_into().unwrap());
                first.get_or_insert(t);
                last = t;
                hits.frames.push(t);
            }
            REC_PICTURE if rec.len() > 9 && rec.len() < (1 << 18) => pictures.push((i64::from_be_bytes(rec[1..9].try_into().unwrap()), rec[9..].to_vec())),
            REC_TICK if rec.len() > SWINGING => hits.tick(&rec, if tick_at > 0 { tick_at } else { last }),
            REC_TICK_START if rec.len() >= 13 => tick_at = i64::from_be_bytes(rec[5..13].try_into().unwrap()),
            REC_PACKET if rec.len() > 21 => {
                let id = i32::from_be_bytes(rec[13..17].try_into().unwrap());
                people.packet(id, &rec[21..]);
                hits.packet(id, &rec[21..], i64::from_be_bytes(rec[1..9].try_into().unwrap()));
                if id == CHAT {
                    let t = i64::from_be_bytes(rec[1..9].try_into().unwrap());
                    if let Some(victim) = chat_text(&rec[21..]).and_then(|text| finder.victim(&text)) {
                        if !kills.last().map(|(at, v)| t - at < 100_000_000 && v.eq_ignore_ascii_case(&victim)).unwrap_or(false) {
                            kills.push((t, victim));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let start = first.ok_or("This recording has no pictures in it")?;
    let kills: Vec<Kill> = kills.into_iter().filter(|(t, _)| *t >= start).map(|(t, victim)| Kill { t: (t - start) as f64 / 1e9, victim }).collect();
    Ok(Info {
        frames: hits.frames.len(),
        hits: hits.list(start, &kills),
        pictures: pictures.into_iter().map(|(t, jpeg)| ((t - start) as f64 / 1e9, jpeg)).collect(),
        mc: mc.into(),
        players: people.list(&player),
        player,
        duration: (last - start) as f64 / 1e9,
        kills,
    })
}

/// The player's hits. A recording has no list of them, but it has both sides: every tick says where the player stood and
/// looked and whether the arm was swinging, and the server says who got hurt. Someone in front of the player who is hurt
/// right after a swing counts as hit by the player. The packets of a file come before its frames, so all of it is
/// brought together at the end.
struct Hits {
    old: bool,
    me: Option<i32>,
    /// where everyone is, in 1/32 blocks
    places: HashMap<i32, [i32; 3]>,
    hurt: Vec<(i64, Option<[f64; 3]>)>,
    ticks: Vec<Tick>,
    frames: Vec<i64>,
}

struct Tick {
    t: i64,
    swings: bool,
    at: [f64; 3],
    yaw: f64,
}

impl Hits {
    fn new(old: bool) -> Hits {
        Hits { old, me: None, places: HashMap::new(), hurt: vec![], ticks: vec![], frames: vec![] }
    }

    fn packet(&mut self, id: i32, data: &[u8], t: i64) {
        let _ = self.take(id, Fields(data), t);
    }

    fn take(&mut self, id: i32, mut f: Fields, t: i64) -> Option<()> {
        match id {
            JOIN => {
                self.me = Some(f.int()?);
                self.places.clear();
            }
            STATUS => {
                let who = f.int()?;
                if f.take(1)?[0] == HURT && self.me != Some(who) {
                    self.hurt.push((t, self.places.get(&who).map(|p| p.map(|v| v as f64 / 32.0))));
                }
            }
            SPAWN_PLAYER => {
                let who = f.var()?;
                if self.old {
                    f.text()?;
                    f.text()?;
                    for _ in 0..f.var()? {
                        f.text()?;
                        f.text()?;
                        f.text()?;
                    }
                } else {
                    f.take(16)?;
                }
                self.places.insert(who, [f.int()?, f.int()?, f.int()?]);
            }
            SPAWN_MOB => {
                let who = f.var()?;
                f.take(1)?;
                self.places.insert(who, [f.int()?, f.int()?, f.int()?]);
            }
            MOVE | MOVE_LOOK => {
                let who = if self.old { f.int()? } else { f.var()? };
                let by = f.take(3)?;
                let p = self.places.get_mut(&who)?;
                (0..3).for_each(|i| p[i] += by[i] as i8 as i32);
            }
            TELEPORT => {
                let who = if self.old { f.int()? } else { f.var()? };
                let to = [f.int()?, f.int()?, f.int()?];
                *self.places.get_mut(&who)? = to;
            }
            _ => {}
        }
        Some(())
    }

    fn tick(&mut self, rec: &[u8], t: i64) {
        let double = |i: usize| f64::from_be_bytes(rec[i..i + 8].try_into().unwrap());
        self.ticks.push(Tick { t, swings: rec[SWINGING] != 0, at: [double(5), double(13), double(21)], yaw: f32::from_be_bytes(rec[53..57].try_into().unwrap()) as f64 });
    }

    /// Whether the player hit what was hurt at `t` at this place.
    fn mine(&self, t: i64, place: Option<[f64; 3]>) -> bool {
        let next = self.ticks.partition_point(|k| k.t <= t);
        let recent = self.ticks[..next].iter().rev().take_while(|k| t - k.t < ANSWER);
        recent.filter(|k| k.swings).any(|k| {
            let Some(p) = place else { return true };
            let (x, y, z) = (p[0] - k.at[0], p[1] - k.at[1], p[2] - k.at[2]);
            let flat = x.hypot(z);
            let turn = ((-x).atan2(z).to_degrees() - k.yaw + 180.0).rem_euclid(360.0) - 180.0;
            // the place is the server's and a little old: a wide look, and none when they stand in each other
            flat < 6.5 && y.abs() < 5.0 && (flat < 1.2 || turn.abs() < 40.0)
        })
    }

    /// With the kills: the last hit before the kill message is the one that counts, a kill without one stands alone.
    fn list(mut self, start: i64, kills: &[Kill]) -> Vec<Hit> {
        self.ticks.sort_by_key(|k| k.t);
        let mut times: Vec<i64> = vec![];
        for (t, place) in &self.hurt {
            if *t < start || !self.mine(*t, *place) {
                continue;
            }
            // the game reads the message in its next tick and shows it in the frame after that
            let read = self.ticks.get(self.ticks.partition_point(|k| k.t < *t)).map_or(*t, |k| k.t).min(t + 60_000_000);
            let seen = self.frames.get(self.frames.partition_point(|f| *f < read)).copied().unwrap_or(read);
            // a sweep through several players at once is one hit
            if times.last().is_none_or(|l| seen - l > 40_000_000) {
                times.push(seen);
            }
        }
        let mut out: Vec<Hit> = times.into_iter().map(|t| Hit { t: ((t - start) as f64 / 1e5).round() / 1e4, s: 1.0 }).collect();
        for k in kills {
            match out.iter_mut().rev().find(|h| h.t <= k.t + 0.1 && h.t > k.t - 0.6) {
                Some(h) => h.s = 3.0,
                None => out.push(Hit { t: k.t, s: 3.0 }),
            }
        }
        out.sort_by(|a, b| a.t.total_cmp(&b.t));
        out
    }
}

/// The fields of one packet, one after another; None when it ends too early.
struct Fields<'a>(&'a [u8]);

impl<'a> Fields<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let part = self.0.get(..n)?;
        self.0 = &self.0[n..];
        Some(part)
    }
    fn int(&mut self) -> Option<i32> {
        self.take(4).map(|b| i32::from_be_bytes(b.try_into().unwrap()))
    }
    fn var(&mut self) -> Option<i32> {
        let mut n = 0u32;
        for shift in (0..35).step_by(7) {
            let b = self.take(1)?[0];
            n |= ((b & 127) as u32) << shift;
            if b & 128 == 0 {
                return Some(n as i32);
            }
        }
        None
    }
    /// a text with its length in front
    fn text(&mut self) -> Option<&'a [u8]> {
        let n = usize::try_from(self.var()?).ok()?;
        self.take(n)
    }
    fn flag(&mut self) -> Option<bool> {
        Some(self.take(1)?[0] != 0)
    }
}

type Uuid = [u8; 16];

/// Everyone a recording names. In 1.8.9 the player list brings the names and a player who appears only has an id; in
/// 1.7.10 whoever appears brings the name along, and the rows of the player list are just texts.
struct People {
    old: bool,
    names: HashMap<Uuid, String>,
    listed: BTreeSet<String>,
    near_ids: HashSet<Uuid>,
    near: BTreeSet<String>,
}

impl People {
    fn new(old: bool) -> People {
        People { old, names: HashMap::new(), listed: BTreeSet::new(), near_ids: HashSet::new(), near: BTreeSet::new() }
    }

    fn packet(&mut self, id: i32, data: &[u8]) {
        // an unreadable one is left out, the rest still counts
        let _ = match id {
            SPAWN_PLAYER => self.spawn(Fields(data)),
            TAB_LIST if !self.old => self.tab(Fields(data)),
            _ => None,
        };
    }

    fn spawn(&mut self, mut f: Fields) -> Option<()> {
        f.var()?; // entity number
        if self.old {
            f.text()?; // id
            self.near.extend(player_name(f.text()?));
        } else {
            self.near_ids.insert(f.take(16)?.try_into().ok()?);
        }
        Some(())
    }

    fn tab(&mut self, mut f: Fields) -> Option<()> {
        const ADD: i32 = 0;
        if f.var()? != ADD {
            return None;
        }
        for _ in 0..f.var()? {
            let id: Uuid = f.take(16)?.try_into().ok()?;
            let name = player_name(f.text()?);
            for _ in 0..f.var()? {
                f.text()?;
                f.text()?;
                if f.flag()? {
                    f.text()?; // signature
                }
            }
            f.var()?; // game mode
            f.var()?; // ping
            if f.flag()? {
                f.text()?; // the text shown instead of the name
            }
            if let Some(name) = name {
                self.listed.insert(name.clone());
                self.names.insert(id, name);
            }
        }
        Some(())
    }

    /// The recording player first, then who came near, then the rest, each part by name.
    fn list(mut self, me: &str) -> Vec<Player> {
        self.near.extend(self.near_ids.iter().filter_map(|id| self.names.get(id).cloned()));
        let sorted = |names: BTreeSet<String>| {
            let mut all: Vec<String> = names.into_iter().filter(|n| n != me).collect();
            all.sort_by_key(|n| n.to_lowercase());
            all
        };
        let far = self.listed.difference(&self.near).cloned().collect();
        let mut out = vec![];
        out.extend((!me.is_empty()).then(|| Player { name: me.into(), near: true }));
        out.extend(sorted(self.near).into_iter().map(|name| Player { name, near: true }));
        out.extend(sorted(far).into_iter().map(|name| Player { name, near: false }));
        out
    }
}

/// Servers fill the player list with coloured rows that are nobody: only what can be a player's name counts.
fn player_name(text: &[u8]) -> Option<String> {
    let ok = (1..=16).contains(&text.len()) && text.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_');
    ok.then(|| String::from_utf8_lossy(text).into_owned())
}

/// The plain text of a chat packet: a length-prefixed JSON chat component.
fn chat_text(data: &[u8]) -> Option<String> {
    let json: Value = serde_json::from_slice(Fields(data).text()?).ok()?;
    let mut raw = String::new();
    flatten(&json, &mut raw);
    let mut out = String::new();
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c == '\u{a7}' {
            chars.next();
        } else {
            out.push(c);
        }
    }
    Some(out.trim().to_string())
}

fn flatten(v: &Value, out: &mut String) {
    match v {
        Value::String(s) => out.push_str(s),
        Value::Array(a) => a.iter().for_each(|x| flatten(x, out)),
        Value::Object(o) => {
            if let Some(t) = o.get("text") {
                flatten(t, out);
            }
            if let Some(key) = o.get("translate").and_then(|k| k.as_str()) {
                let args: Vec<String> = o.get("with").and_then(|w| w.as_array()).map(|w| {
                    w.iter().map(|x| { let mut s = String::new(); flatten(x, &mut s); s }).collect()
                }).unwrap_or_default();
                out.push_str(&translated(key, &args));
            }
            if let Some(extra) = o.get("extra") {
                flatten(extra, out);
            }
        }
        _ => {}
    }
}

/// The vanilla death messages that name a killer; anything else is its arguments one after another.
fn translated(key: &str, a: &[String]) -> String {
    let verb = match key {
        "death.attack.player" | "death.attack.player.item" | "death.attack.mob" => "was slain by",
        "death.attack.arrow" | "death.attack.arrow.item" => "was shot by",
        "death.attack.fireball" | "death.attack.fireball.item" => "was fireballed by",
        "death.attack.thrown" | "death.attack.thrown.item" => "was pummeled by",
        "death.attack.indirectMagic" | "death.attack.indirectMagic.item" => "was killed by",
        "death.attack.explosion.player" => "was blown up by",
        "death.fell.assist" | "death.fell.assist.item" => "was doomed to fall by",
        _ => "",
    };
    if !verb.is_empty() && a.len() >= 2 { format!("{} {} {}", a[0], verb, a[1]) } else { a.join(" ") }
}

// The same rules as SubFrame's KillMarks and the client's kill counter; some servers put kill counts behind names ("Steve[3]").
const COUNT: &str = r"(?:\s?[\[(]\d+[\])])?";
const START: &str = r"(?i)^\W*(?:\[[^\]]*\]\s*)*";
const NO_DEATH: &str = r"(?!(?:invited|kicked|banned|muted|promoted|demoted|added|removed|healed|revived|accepted|warned|given|summoned|teleported|tagged|selected|challenged|saved|reported|unmuted|unbanned|granted|awarded|joined|left)\b)";
const KILLED: &str = "(?:slain|shot|killed|blown up|fireballed|pummeled|squashed|impaled|speared|stung|doomed|finished off|finished|knocked|burned|burnt|struck|obliterated|cooked|slaughtered|eliminated|murdered|destroyed|executed|slew|slayed|took down|ended)";
const NO_NAME: &str = r"(?!(?:the|your|all|and|you)\b)";

struct KillFinder {
    me: String,
    passive: Option<Regex>,
    active: Option<Regex>,
}

impl KillFinder {
    fn new(me: &str) -> KillFinder {
        let q = fancy_regex::escape(me).into_owned();
        let make = |s: String| if me.is_empty() { None } else { Regex::new(&s).ok() };
        KillFinder {
            me: me.into(),
            passive: make(format!(r"{START}(\w{{3,16}}){COUNT} (?:was|were|got) {NO_DEATH}[^:]{{2,60}}? by (?:{q}|you)\b.*")),
            active: make(format!(r"{START}(?:{q}{COUNT} {KILLED}|you (?:have )?(?:killed|slain|slew|eliminated|murdered|slaughtered|finished)) {NO_NAME}(\w{{3,16}}){COUNT}\b.*")),
        }
    }

    fn victim(&self, text: &str) -> Option<String> {
        let find = |r: &Option<Regex>| r.as_ref()?.captures(text).ok().flatten()?.get(1).map(|m| m.as_str().to_string());
        find(&self.passive).or_else(|| find(&self.active)).filter(|v| !v.eq_ignore_ascii_case(&self.me))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_kills() {
        let f = KillFinder::new("Notch");
        assert_eq!(f.victim("Steve was slain by Notch").as_deref(), Some("Steve"));
        assert_eq!(f.victim("[HCF] Steve was shot by Notch using Bow").as_deref(), Some("Steve"));
        assert_eq!(f.victim("Notch killed Steve").as_deref(), Some("Steve"));
        assert_eq!(f.victim("Steve[3] was slain by Notch[7] using [Sword]").as_deref(), Some("Steve"));
        assert_eq!(f.victim("Steve was thrown into the void by Notch.").as_deref(), Some("Steve"));
        assert_eq!(f.victim("You killed Steve!").as_deref(), Some("Steve"));
        assert_eq!(f.victim("You killed the boss"), None);
        assert_eq!(f.victim("Steve was invited by Notch"), None);
        assert_eq!(f.victim("Steve: I was killed by Notch"), None);
        assert_eq!(f.victim("Steve was slain by Notch2"), None);
        assert_eq!(f.victim("Notch was slain by Steve"), None);
        assert_eq!(f.victim("<Steve> hi"), None);
    }

    #[test]
    fn reads_translated_chat() {
        let json = br#"{"translate":"death.attack.player","with":[{"text":"Steve"},{"text":"Notch"}]}"#;
        let mut data = vec![json.len() as u8];
        data.extend_from_slice(json);
        assert_eq!(chat_text(&data).as_deref(), Some("Steve was slain by Notch"));
    }

    fn text(s: &str) -> Vec<u8> {
        assert!(s.len() < 128);
        [&[s.len() as u8], s.as_bytes()].concat()
    }

    fn row(id: u8, name: &str) -> Vec<u8> {
        // a signed skin, a mode, a long ping and a shown name behind every name: the next row starts in the right place
        [vec![id; 16], text(name), vec![1], text("textures"), text("abc"), vec![1], text("sig"), vec![0, 0xac, 2, 1], text("{}")].concat()
    }

    /// A small recording file: header, packets, two frames.
    fn recording(magic: &[u8; 4], me: &str, packets: &[(i32, Vec<u8>)]) -> Vec<u8> {
        use std::io::Write;
        let mut b = magic.to_vec();
        b.extend(VERSION.to_be_bytes());
        for s in [me, "id"] {
            b.extend((s.len() as u16).to_be_bytes());
            b.extend(s.as_bytes());
        }
        b.extend([0; 17]);
        let mut add = |body: Vec<u8>| {
            b.extend((body.len() as i32).to_be_bytes());
            b.extend(body);
        };
        for (id, data) in packets {
            add([&[REC_PACKET][..], &5i64.to_be_bytes(), &0i32.to_be_bytes(), &id.to_be_bytes(), &(data.len() as i32).to_be_bytes(), data].concat());
        }
        for t in [10i64, 2_000_000_010] {
            add([&[REC_FRAME][..], &t.to_be_bytes()].concat());
        }
        let mut z = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
        z.write_all(&b).unwrap();
        z.finish().unwrap()
    }

    #[test]
    fn finds_hits() {
        use std::io::Write;
        let mut b = MAGIC_18.to_vec();
        b.extend(VERSION.to_be_bytes());
        b.extend([0, 5]);
        b.extend(b"Notch");
        b.extend([0, 2, b'i', b'd']);
        b.extend([0; 17]);
        let ms = 1_000_000i64;
        let mut add = |body: Vec<u8>| { b.extend((body.len() as i32).to_be_bytes()); b.extend(body); };
        let packet = |t: i64, id: i32, data: &[u8]| [&[REC_PACKET][..], &(t * ms).to_be_bytes(), &0i32.to_be_bytes(), &id.to_be_bytes(), &(data.len() as i32).to_be_bytes(), data].concat();
        let hurt = |who: i32| [&who.to_be_bytes()[..], &[HURT]].concat();
        let spawn = |who: u8, x: i32, z: i32| [vec![who], vec![who; 16], (x * 32).to_be_bytes().to_vec(), 0i32.to_be_bytes().to_vec(), (z * 32).to_be_bytes().to_vec(), vec![0; 8]].concat();
        // the player stands at 0, 0 and looks along +z; the packets of a file come before its frames
        add(packet(-90_000, JOIN, &[&7i32.to_be_bytes()[..], &[0; 6]].concat()));
        add(packet(-80_000, SPAWN_PLAYER, &spawn(9, 0, 60)));
        add(packet(-80_000, SPAWN_PLAYER, &spawn(10, 1, 3)));
        add(packet(-80_000, SPAWN_PLAYER, &spawn(11, 0, -3))); // behind
        add(packet(-70_000, TELEPORT, &[&[9][..], &0i32.to_be_bytes(), &0i32.to_be_bytes(), &(5i32 * 32).to_be_bytes(), &[0; 3]].concat()));
        add(packet(-60_000, MOVE, &[9, 0, 0, (-64i8) as u8, 0])); // now 3 blocks in front
        add(packet(303, STATUS, &hurt(9))); // before any swing: someone else's
        add(packet(563, STATUS, &hurt(9))); // a hit
        add(packet(622, STATUS, &hurt(7))); // the player got hurt
        add(packet(640, STATUS, &hurt(11))); // behind the player
        add(packet(642, STATUS, &[0, 0, 0, 9, 3])); // died: not a hit of its own
        add(packet(2112, STATUS, &hurt(9)));
        add(packet(2113, STATUS, &hurt(10))); // two at once
        add(packet(2203, CHAT, &{ let j = br#"{"text":"Steve was slain by Notch"}"#; [&[j.len() as u8][..], j].concat() }));
        add(packet(3502, STATUS, &hurt(9))); // long after the last swing
        // 4 seconds, a frame every 10 ms, a tick every 50; swings at 0.5 to 0.8 and 2.0 to 2.3
        for t in (0..4000i64).step_by(10) {
            if t % 50 == 0 {
                add([&[REC_TICK_START][..], &[0; 4], &(t * ms + 1).to_be_bytes()].concat());
                let mut tick = vec![REC_TICK];
                tick.extend([0; 300]);
                tick[SWINGING] = ((500..800).contains(&t) || (2000..2300).contains(&t)) as u8;
                add(tick);
            }
            add([&[REC_FRAME][..], &(t * ms + 2).to_be_bytes()].concat());
        }
        let mut z = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
        z.write_all(&b).unwrap();
        let file = std::env::temp_dir().join(format!("luka-hits-{}.sfr", std::process::id()));
        std::fs::write(&file, z.finish().unwrap()).unwrap();
        let info = read(&file);
        std::fs::remove_file(&file).unwrap();
        // shown in the first frame after the next tick; the kill is the hit before its message
        assert_eq!(info.unwrap().hits, [Hit { t: 0.6, s: 1.0 }, Hit { t: 2.15, s: 3.0 }]);
    }

    /// On a real PC: `LUKA_SFR=<file> cargo test real_hits -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_hits() {
        let i = read(Path::new(&std::env::var("LUKA_SFR").unwrap())).unwrap();
        println!("{} s, {} kills, {} hits: {:?}", i.duration, i.kills.len(), i.hits.len(), i.hits.iter().take(40).map(|h| h.t).collect::<Vec<_>>());
    }

    fn players(name: &str, bytes: &[u8]) -> Vec<(String, bool)> {
        let file = std::env::temp_dir().join(format!("luka-{name}-{}.sfr", std::process::id()));
        std::fs::write(&file, bytes).unwrap();
        let info = read(&file);
        std::fs::remove_file(&file).unwrap();
        let info = info.unwrap();
        assert_eq!(info.duration, 2.0);
        info.players.into_iter().map(|p| (p.name, p.near)).collect()
    }

    fn want(list: &[(&str, bool)]) -> Vec<(String, bool)> {
        list.iter().map(|(n, near)| (n.to_string(), *near)).collect()
    }

    #[test]
    fn lists_the_players_of_a_1_8_recording() {
        let spawn = |id: u8| [vec![0xac, 2], vec![id; 16], vec![0; 20]].concat();
        let tab = [vec![0, 5], row(1, "Notch"), row(2, "zed"), row(3, "\u{a7}aOnline: 5"), row(4, "Alex_1"), row(5, "Bob")].concat();
        let packets = vec![
            (SPAWN_PLAYER, spawn(4)), // appears before the list names them
            (TAB_LIST, tab),
            (SPAWN_PLAYER, spawn(2)),
            (SPAWN_PLAYER, spawn(9)), // never named
            (TAB_LIST, [vec![4, 1], vec![5; 16]].concat()), // left: still in the recording
            (TAB_LIST, [vec![0, 1], row(6, "seventeen_letters")].concat()),
            (TAB_LIST, vec![0, 3, 1, 2]), // cut off
        ];
        assert_eq!(players("p18", &recording(MAGIC_18, "Notch", &packets)), want(&[("Notch", true), ("Alex_1", true), ("zed", true), ("Bob", false)]));
    }

    #[test]
    fn lists_the_players_of_a_1_7_recording() {
        let spawn = |name: &str| [vec![7], text("00000000-0000-0000-0000-000000000001"), text(name), vec![0; 20]].concat();
        let packets = vec![
            (TAB_LIST, [text("Online"), vec![1, 0, 0]].concat()),
            (SPAWN_PLAYER, spawn("Steve")),
            (SPAWN_PLAYER, spawn("\u{a7}6Shop")),
            (SPAWN_PLAYER, spawn("alex")),
            (SPAWN_PLAYER, spawn("Steve")),
        ];
        assert_eq!(players("p17", &recording(MAGIC_17, "Notch", &packets)), want(&[("Notch", true), ("alex", true), ("Steve", true)]));
    }
}
