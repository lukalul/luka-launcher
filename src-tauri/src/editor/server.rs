//! Hands the editor's window its videos, pictures and sound curves. A `<video>` needs an address that answers range
//! requests, on Windows and Linux alike, so this is a tiny web server on this PC only (127.0.0.1): it serves nothing but
//! files the editor has opened, by id, under an address with a random part nobody else knows.

use crate::util::Res;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

struct Server {
    base: String,
    token: String,
    files: Mutex<HashMap<String, PathBuf>>,
}

static SERVER: OnceLock<Server> = OnceLock::new();

pub fn start() -> Res<()> {
    let port = if cfg!(debug_assertions) { std::env::var("LUKA_EDITOR_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(0) } else { 0 };
    let listener = TcpListener::bind(("127.0.0.1", port)).map_err(|e| e.to_string())?;
    let token = match std::env::var("LUKA_EDITOR_TOKEN") {
        Ok(t) if cfg!(debug_assertions) => t,
        _ => uuid::Uuid::new_v4().simple().to_string() + &uuid::Uuid::new_v4().simple().to_string(),
    };
    let base = format!("http://127.0.0.1:{}/{token}", listener.local_addr().map_err(|e| e.to_string())?.port());
    let _ = SERVER.set(Server { base, token, files: Mutex::new(HashMap::new()) });
    std::thread::spawn(move || {
        for s in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let _ = serve(s);
            });
        }
    });
    Ok(())
}

/// The address the window uses for this file.
pub fn url(id: &str, path: &Path) -> String {
    let s = SERVER.get().expect("media server");
    s.files.lock().unwrap().insert(id.into(), path.into());
    format!("{}/m/{id}", s.base)
}

fn mime(path: &Path) -> &'static str {
    match path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default().as_str() {
        "mp4" | "m4v" | "mov" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "m4a" | "aac" => "audio/mp4",
        "ogg" | "opus" => "audio/ogg",
        "flac" => "audio/flac",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        _ => "application/octet-stream",
    }
}

fn serve(stream: TcpStream) -> std::io::Result<()> {
    let server = SERVER.get().unwrap();
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(std::time::Duration::from_secs(60)))?;
    let mut out = stream.try_clone()?;
    let mut input = BufReader::new(stream);
    loop {
        let mut first = String::new();
        if (&mut input).take(8192).read_line(&mut first)? == 0 {
            return Ok(());
        }
        let mut words = first.split_whitespace();
        let (method, target) = (words.next().unwrap_or("").to_string(), words.next().unwrap_or("").to_string());
        let mut range = None;
        let mut length = 0usize;
        loop {
            let mut h = String::new();
            if (&mut input).take(16384).read_line(&mut h)? == 0 || h.trim().is_empty() {
                break;
            }
            if let Some((k, v)) = h.split_once(':') {
                match k.trim().to_ascii_lowercase().as_str() {
                    "range" => range = v.trim().strip_prefix("bytes=").map(str::to_string),
                    "content-length" => length = v.trim().parse().unwrap_or(0),
                    _ => {}
                }
            }
        }
        let path = target.split('?').next().unwrap_or("");
        let Some(rest) = path.strip_prefix('/').and_then(|p| p.strip_prefix(server.token.as_str())).and_then(|p| p.strip_prefix('/')) else {
            out.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?;
            return Ok(());
        };
        if method == "OPTIONS" {
            out.write_all(b"HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: *\r\nAccess-Control-Allow-Methods: *\r\n\r\n")?;
            continue;
        }
        #[cfg(debug_assertions)]
        if let Some(cmd) = rest.strip_prefix("call/") {
            // developer builds only: the page can run in an ordinary browser and talk to this program
            let mut body = vec![0u8; length.min(256 << 20)];
            input.read_exact(&mut body)?;
            let args = serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null);
            let answer = match super::call(cmd, args) {
                Ok(v) => serde_json::json!({ "ok": v }),
                Err(e) => serde_json::json!({ "error": e }),
            };
            reply(&mut out, "application/json", answer.to_string().as_bytes())?;
            continue;
        }
        #[cfg(debug_assertions)]
        if let Some(n) = rest.strip_prefix("events/") {
            let answer = super::events_since(n.parse().unwrap_or(0));
            reply(&mut out, "application/json", answer.to_string().as_bytes())?;
            continue;
        }
        let _ = length;
        let file = rest.strip_prefix("m/").and_then(|id| server.files.lock().unwrap().get(id).cloned());
        let Some(mut f) = file.as_ref().and_then(|p| std::fs::File::open(p).ok()) else {
            out.write_all(b"HTTP/1.1 404 Not Found\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: 0\r\n\r\n")?;
            continue;
        };
        let size = f.metadata()?.len();
        let asked = range.is_some();
        let (from, to) = parse_range(range.as_deref(), size);
        if asked && from >= size {
            out.write_all(format!("HTTP/1.1 416 Range Not Satisfiable\r\nAccess-Control-Allow-Origin: *\r\nContent-Range: bytes */{size}\r\nContent-Length: 0\r\n\r\n").as_bytes())?;
            continue;
        }
        let count = if size == 0 { 0 } else { to - from + 1 };
        let mut head = format!(
            "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {count}\r\nAccept-Ranges: bytes\r\nAccess-Control-Allow-Origin: *\r\nCache-Control: no-cache\r\n",
            if asked { "206 Partial Content" } else { "200 OK" }, mime(file.as_ref().unwrap())
        );
        if asked {
            head += &format!("Content-Range: bytes {from}-{to}/{size}\r\n");
        }
        out.write_all((head + "\r\n").as_bytes())?;
        if method != "HEAD" {
            f.seek(SeekFrom::Start(from))?;
            std::io::copy(&mut f.take(count), &mut out)?;
        }
    }
}

#[cfg(debug_assertions)]
fn reply(out: &mut TcpStream, kind: &str, body: &[u8]) -> std::io::Result<()> {
    out.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\n\r\n", body.len()).as_bytes())?;
    out.write_all(body)
}

fn parse_range(r: Option<&str>, size: u64) -> (u64, u64) {
    let last = size.saturating_sub(1);
    let Some((a, b)) = r.and_then(|r| r.split(',').next()).and_then(|r| r.split_once('-')) else { return (0, last) };
    match (a.trim().parse::<u64>(), b.trim().parse::<u64>()) {
        (Ok(a), Ok(b)) => (a, b.min(last).max(a)),
        (Ok(a), Err(_)) => (a, last.max(a)),
        (Err(_), Ok(n)) => (size.saturating_sub(n), last),
        _ => (0, last),
    }
}

#[cfg(test)]
mod tests {
    use super::parse_range;

    #[test]
    fn ranges() {
        assert_eq!(parse_range(None, 100), (0, 99));
        assert_eq!(parse_range(Some("10-19"), 100), (10, 19));
        assert_eq!(parse_range(Some("10-"), 100), (10, 99));
        assert_eq!(parse_range(Some("-5"), 100), (95, 99));
        assert_eq!(parse_range(Some("90-500"), 100), (90, 99));
    }
}
