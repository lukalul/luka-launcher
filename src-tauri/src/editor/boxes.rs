//! Reads the few things the editor needs from an MP4 file by itself, where starting ffmpeg would take longer than the
//! work: how long a finished film is, and which parts of one that is still being written are complete.

use crate::util::Res;
use serde::Serialize;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

fn u32_at(b: &[u8], at: usize) -> Option<u64> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?) as u64)
}

fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

/// The boxes directly inside these bytes: name and content.
fn inside(b: &[u8]) -> Vec<(&[u8], &[u8])> {
    let (mut out, mut at) = (vec![], 0);
    while let Some(n) = u32_at(b, at) {
        let (head, size) = match n {
            1 => (16, u64_at(b, at + 8).unwrap_or(0) as usize),
            0 => (8, b.len() - at),
            n => (8, n as usize),
        };
        let Some(end) = at.checked_add(size).filter(|e| size >= head && *e <= b.len()) else { break };
        out.push((&b[at + 4..at + 8], &b[at + head..end]));
        at = end;
    }
    out
}

fn find<'a>(b: &'a [u8], path: &[&[u8; 4]]) -> Option<&'a [u8]> {
    path.iter().try_fold(b, |b, name| inside(b).into_iter().find(|(n, _)| n == &name.as_slice()).map(|(_, c)| c))
}

/// One box of the file: its name, where it starts and how long it is. None when it is not (completely) there yet.
fn box_at(f: &mut File, at: u64, len: u64) -> Option<([u8; 4], u64)> {
    let mut head = [0u8; 16];
    f.seek(SeekFrom::Start(at)).ok()?;
    if len < at + 8 {
        return None;
    }
    let have = (len - at).min(16) as usize;
    f.read_exact(&mut head[..have]).ok()?;
    let size = match u32_at(&head, 0)? {
        1 if have == 16 => u64_at(&head, 8)?,
        0 => return None, // to the end of the file: still being written
        n => n,
    };
    (size >= 8 && at + size <= len).then_some((head[4..8].try_into().unwrap(), size))
}

fn body(f: &mut File, at: u64, size: u64) -> Option<Vec<u8>> {
    if size > 64 << 20 {
        return None;
    }
    let mut b = vec![0u8; size as usize - 8];
    f.seek(SeekFrom::Start(at + 8)).ok()?;
    f.read_exact(&mut b).ok()?;
    Some(b)
}

pub struct Film {
    pub duration: f64,
    pub audio: bool,
    /// written in pieces, without a table of its pictures at the front
    pub pieces: bool,
}

/// What a finished file says about itself.
pub fn film(path: &Path) -> Res<Film> {
    let read = || -> Option<Film> {
        let mut f = File::open(path).ok()?;
        let len = f.metadata().ok()?.len();
        let mut at = 0;
        loop {
            let (name, size) = box_at(&mut f, at, len)?;
            if &name == b"moov" {
                let m = body(&mut f, at, size)?;
                let h = find(&m, &[b"mvhd"])?;
                let (scale, duration) = if h.first() == Some(&1) { (u32_at(h, 20)?, u64_at(h, 24)?) } else { (u32_at(h, 12)?, u32_at(h, 16)?) };
                let audio = inside(&m).iter().filter(|(n, _)| n == b"trak").any(|(_, t)| find(t, &[b"mdia", b"hdlr"]).and_then(|h| h.get(8..12)) == Some(b"soun"));
                return Some(Film { duration: duration as f64 / scale.max(1) as f64, audio, pieces: find(&m, &[b"mvex"]).is_some() });
            }
            at += size;
        }
    };
    read().ok_or_else(|| "The finished film cannot be read".into())
}

#[derive(Serialize, Debug, Default)]
pub struct Pieces {
    /// how many bytes the part before the first piece has, 0 while it is not there yet
    pub init: u64,
    /// what the page's player needs to know, such as avc1.640020
    pub codec: String,
    /// ticks in a second of the times in the pieces
    pub scale: u64,
    /// the new pieces: where, how many bytes, and the second they start at
    pub list: Vec<(u64, u64, f64)>,
    /// where to look for more the next time
    pub next: u64,
}

/// The pieces of a film that is being written, from byte `from` on (0, or the last answer's `next`).
pub fn pieces(path: &Path, from: u64, scale: u64) -> Res<Pieces> {
    let mut f = File::open(path).map_err(|_| "Not there yet")?;
    let len = f.metadata().map_err(|e| e.to_string())?.len();
    let mut p = Pieces { scale, next: from, ..Default::default() };
    let mut at = from;
    let mut start = None;
    while let Some((name, size)) = box_at(&mut f, at, len) {
        match &name {
            b"moov" => {
                let m = body(&mut f, at, size).ok_or("The film cannot be read")?;
                let media = inside(&m).into_iter().filter(|(n, _)| n == b"trak").find_map(|(_, t)| find(t, &[b"mdia"])).ok_or("The film has no picture")?;
                let h = find(media, &[b"mdhd"]).ok_or("The film has no times")?;
                p.scale = u32_at(h, if h.first() == Some(&1) { 20 } else { 12 }).unwrap_or(1).max(1);
                // the kind of H.264 stands in the first bytes of its settings
                let stsd = find(media, &[b"minf", b"stbl", b"stsd"]).unwrap_or(&[]);
                if let Some(i) = stsd.windows(4).position(|w| w == b"avcC").filter(|i| i + 8 <= stsd.len()) {
                    p.codec = format!("avc1.{:02x}{:02x}{:02x}", stsd[i + 5], stsd[i + 6], stsd[i + 7]);
                }
                p.init = at + size;
            }
            b"moof" => {
                let m = body(&mut f, at, size).ok_or("The film cannot be read")?;
                let t = find(&m, &[b"traf", b"tfdt"]).and_then(|t| if t.first() == Some(&1) { u64_at(t, 4) } else { u32_at(t, 4) }).unwrap_or(0);
                start = Some((at, t as f64 / p.scale.max(1) as f64));
            }
            b"mdat" => {
                if let Some((first, t)) = start.take() {
                    p.list.push((first, at + size - first, t));
                }
            }
            _ => {}
        }
        at += size;
        if start.is_none() {
            p.next = at; // a piece is only whole with its pictures
        }
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(name: &[u8; 4], content: &[u8]) -> Vec<u8> {
        [&(content.len() as u32 + 8).to_be_bytes()[..], name, content].concat()
    }

    #[test]
    fn a_film_that_grows() {
        let mdhd = b(b"mdhd", &[&[0u8; 12][..], &15360u32.to_be_bytes(), &[0; 8]].concat());
        let stsd = b(b"stsd", &[&[0u8; 30][..], &b(b"avcC", &[1, 0x64, 0, 0x20, 0xff])].concat());
        let media = b(b"mdia", &[mdhd, b(b"minf", &b(b"stbl", &stsd))].concat());
        let mvhd = b(b"mvhd", &[&[0u8; 12][..], &1000u32.to_be_bytes(), &2500u32.to_be_bytes()].concat());
        let moov = b(b"moov", &[mvhd, b(b"trak", &media), b(b"mvex", &[])].concat());
        let piece = |t: u32| [b(b"moof", &b(b"traf", &b(b"tfdt", &[&[0u8; 4][..], &t.to_be_bytes()].concat()))), b(b"mdat", &[7; 50])].concat();
        let start = [b(b"ftyp", b"isom"), moov].concat();
        let file = std::env::temp_dir().join(format!("luka-boxes-{}.mp4", std::process::id()));
        // the second piece is only half there
        let whole = [start.clone(), piece(0), piece(3072)].concat();
        std::fs::write(&file, &whole[..whole.len() - 20]).unwrap();
        let p = pieces(&file, 0, 0).unwrap();
        assert_eq!((p.init, p.codec.as_str(), p.scale, p.list.len()), (start.len() as u64, "avc1.640020", 15360, 1));
        std::fs::write(&file, &whole).unwrap();
        let q = pieces(&file, p.next, p.scale).unwrap();
        assert_eq!((q.list.len(), q.list[0].2, q.next), (1, 0.2, whole.len() as u64));
        let f = film(&file).unwrap();
        assert!(f.duration == 2.5 && !f.audio && f.pieces);
        let _ = std::fs::remove_file(&file);
    }
}
