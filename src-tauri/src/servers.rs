//! The chosen version's own server list (`servers.dat`, plain NBT), for the Join buttons on Play. Read only.

use base64::Engine;
use serde::Serialize;
use std::path::Path;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct SavedServer {
    pub name: String,
    pub address: String,
    pub icon: Option<String>,
}

const MOST: usize = 8;

pub fn saved(game_dir: &Path) -> Vec<SavedServer> {
    std::fs::read(game_dir.join("servers.dat")).ok().and_then(|b| parse(&b)).unwrap_or_default()
}

/// An address that may go on the game's command line: a host name or IP, with a port or without.
pub fn valid(address: &str) -> bool {
    !address.is_empty() && address.len() <= 255 && !address.starts_with('-') && address.chars().all(|c| c.is_alphanumeric() || ".:_-[]".contains(c))
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(n)?;
        let s = self.b.get(self.at..end)?;
        self.at = end;
        Some(s)
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn len(&mut self) -> Option<usize> {
        usize::try_from(i32::from_be_bytes(self.take(4)?.try_into().ok()?)).ok()
    }
    fn text(&mut self) -> Option<String> {
        let n = u16::from_be_bytes(self.take(2)?.try_into().ok()?) as usize;
        Some(String::from_utf8_lossy(self.take(n)?).into_owned())
    }
    fn skip(&mut self, kind: u8, depth: u8) -> Option<()> {
        if depth > 32 {
            return None;
        }
        match kind {
            1 => { self.take(1)?; }
            2 => { self.take(2)?; }
            3 | 5 => { self.take(4)?; }
            4 | 6 => { self.take(8)?; }
            7 => { let n = self.len()?; self.take(n)?; }
            8 => { self.text()?; }
            9 => {
                let of = self.u8()?;
                for _ in 0..self.len()? {
                    self.skip(of, depth + 1)?;
                }
            }
            10 => loop {
                let k = self.u8()?;
                if k == 0 {
                    break;
                }
                self.text()?;
                self.skip(k, depth + 1)?;
            },
            11 => { let n = self.len()?; self.take(n.checked_mul(4)?)?; }
            12 => { let n = self.len()?; self.take(n.checked_mul(8)?)?; }
            _ => return None,
        }
        Some(())
    }
}

/// Names are shown without Minecraft's colour codes.
fn plain(name: &str) -> String {
    let mut out = String::new();
    let mut chars = name.chars();
    while let Some(c) = chars.next() {
        if c == '\u{a7}' {
            chars.next();
        } else if !c.is_control() {
            out.push(c);
        }
    }
    out.trim().to_string()
}

fn parse(b: &[u8]) -> Option<Vec<SavedServer>> {
    let mut r = Reader { b, at: 0 };
    if r.u8()? != 10 {
        return None;
    }
    r.text()?;
    let mut out = vec![];
    loop {
        let kind = r.u8()?;
        if kind == 0 {
            return Some(out);
        }
        let name = r.text()?;
        if kind != 9 || name != "servers" {
            r.skip(kind, 0)?;
            continue;
        }
        let of = r.u8()?;
        let n = r.len()?;
        if of != 10 {
            return Some(out);
        }
        for _ in 0..n {
            let (mut title, mut address, mut icon, mut hidden) = (String::new(), String::new(), None, false);
            loop {
                let k = r.u8()?;
                if k == 0 {
                    break;
                }
                let key = r.text()?;
                match (k, key.as_str()) {
                    (8, "name") => title = plain(&r.text()?),
                    (8, "ip") => address = r.text()?.trim().to_string(),
                    (8, "icon") => icon = picture(&r.text()?),
                    (1, "hidden") => hidden = r.u8()? != 0,
                    _ => r.skip(k, 0)?,
                }
            }
            if !hidden && valid(&address) && out.len() < MOST {
                out.push(SavedServer { name: if title.is_empty() { address.clone() } else { title }, address, icon });
            }
        }
    }
}

/// Every server of a list as the file holds it: its address and the bytes of its entry.
pub fn entries(b: &[u8]) -> Option<Vec<(String, &[u8])>> {
    let mut r = Reader { b, at: 0 };
    if r.u8()? != 10 {
        return None;
    }
    r.text()?;
    let mut out = vec![];
    loop {
        let kind = r.u8()?;
        if kind == 0 {
            return Some(out);
        }
        if r.text()? != "servers" || kind != 9 {
            r.skip(kind, 0)?;
            continue;
        }
        let of = r.u8()?;
        for _ in 0..r.len()? {
            let from = r.at;
            r.skip(of, 0)?;
            if of == 10 {
                let whole = &b[from..r.at];
                let mut e = Reader { b: whole, at: 0 };
                let (mut address, mut hidden) = (String::new(), false);
                loop {
                    let k = e.u8()?;
                    if k == 0 {
                        break;
                    }
                    let key = e.text()?;
                    match (k, key.as_str()) {
                        (8, "ip") => address = e.text()?.trim().to_string(),
                        (1, "hidden") => hidden = e.u8()? != 0,
                        _ => e.skip(k, 0)?,
                    }
                }
                if !hidden && valid(&address) {
                    out.push((address, whole));
                }
            }
        }
    }
}

/// `ours` with the servers of `theirs` it does not have yet at the end, and how many those are. None when a list that
/// is there cannot be read (an empty one is no list yet).
pub fn merge(ours: &[u8], theirs: &[u8]) -> Option<(Vec<u8>, usize)> {
    let same = |a: &str| a.to_lowercase().trim_end_matches(":25565").to_string();
    let mut list = if ours.is_empty() { vec![] } else { entries(ours)? };
    let mut known: std::collections::HashSet<String> = list.iter().map(|(a, _)| same(a)).collect();
    let before = list.len();
    if !theirs.is_empty() {
        list.extend(entries(theirs)?.into_iter().filter(|(a, _)| known.insert(same(a))));
    }
    let mut out = vec![10, 0, 0, 9, 0, 7];
    out.extend(b"servers");
    out.push(10);
    out.extend((list.len() as i32).to_be_bytes());
    for (_, e) in &list {
        out.extend(*e);
    }
    out.push(0);
    Some((out, list.len() - before))
}

/// Only a real PNG of a sane size goes to the page.
fn picture(base: &str) -> Option<String> {
    let clean: String = base.chars().filter(|c| !c.is_whitespace()).collect();
    let png = base64::engine::general_purpose::STANDARD.decode(&clean).ok()?;
    (png.len() <= 128 * 1024 && png.starts_with(&[0x89, b'P', b'N', b'G'])).then(|| format!("data:image/png;base64,{clean}"))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn text(v: &mut Vec<u8>, s: &str) {
        v.extend((s.len() as u16).to_be_bytes());
        v.extend(s.as_bytes());
    }

    pub fn list(servers: &[(&str, &str)]) -> Vec<u8> {
        let mut v = vec![10, 0, 0, 3];
        text(&mut v, "other");
        v.extend(7i32.to_be_bytes());
        v.push(9);
        text(&mut v, "servers");
        v.push(10);
        v.extend((servers.len() as i32).to_be_bytes());
        for (name, ip) in servers {
            for (k, s) in [("ip", ip), ("name", name)] {
                v.push(8);
                text(&mut v, k);
                text(&mut v, s);
            }
            v.push(1);
            text(&mut v, "acceptTextures");
            v.extend([1, 0]);
        }
        v.push(0);
        v
    }

    #[test]
    fn reads_names_and_addresses() {
        let got = parse(&list(&[("\u{a7}aHypixel", "mc.hypixel.net"), ("", "127.0.0.1:25599")])).unwrap();
        assert_eq!(got.iter().map(|s| (s.name.as_str(), s.address.as_str())).collect::<Vec<_>>(), [("Hypixel", "mc.hypixel.net"), ("127.0.0.1:25599", "127.0.0.1:25599")]);
    }

    #[test]
    fn a_cut_off_or_wrong_file_is_no_list() {
        let whole = list(&[("a", "b.example")]);
        for n in 0..whole.len() {
            assert!(parse(&whole[..n]).is_none());
        }
        assert!(parse(b"garbage").is_none());
    }

    #[test]
    fn addresses_that_could_be_something_else_are_left_out() {
        for bad in ["", "-Dx=y", "a b", "a\"b", "a;b", "$(x)"] {
            assert!(!valid(bad), "{bad}");
        }
        for good in ["mc.hypixel.net", "10.0.0.2:25566", "[::1]:25565"] {
            assert!(valid(good), "{good}");
        }
        assert!(parse(&list(&[("x", "a b")])).unwrap().is_empty());
    }
}
