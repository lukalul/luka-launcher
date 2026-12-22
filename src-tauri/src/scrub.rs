//! Takes sign-in secrets out of log text (ported from LogScrub.java, same patterns), and personal details out of
//! anything Send Logs sends (LogReport.personal). Used on the launcher log, on game output before it reaches the window,
//! on the game's own log files before and after each start, and on every file of a log report.

use fancy_regex::{Captures, Regex};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::OnceLock;

const HIDDEN: &str = "<hidden by luka>";

struct Patterns {
    session_line: Regex,
    token_triple: Regex,
    arg: Regex,
    key_value: Regex,
    bearer: Regex,
    jwt: Regex,
    xbl: Regex,
    user_dir: Regex,
    email: Regex,
    ipv4: Regex,
    ipv6: Regex,
}

fn p() -> &'static Patterns {
    static P: OnceLock<Patterns> = OnceLock::new();
    P.get_or_init(|| Patterns {
        session_line: Regex::new(r"\(Session ID is [^)\r\n]*\)").unwrap(),
        token_triple: Regex::new(r"token:[^:\s)]{2,}:[0-9a-fA-F-]{32,36}").unwrap(),
        arg: Regex::new(r"(--(?:accessToken|session|clientId|xuid)[ =])(?!<hidden)(\S+)").unwrap(),
        key_value: Regex::new(concat!(
            r#"(?i)("?(?:access_?token|refresh_?token|id_?token|session_?id|client_?token|auth_?token|xbl_?token|xsts_?token"#,
            r#"|minecraft_?token|authorization|password|passwd|secret|api_?key)"?\s*[:=]\s*"?)(?!<hidden)(?:Bearer\s+)?"#,
            r#"(?!<hidden)([^\s"',;}&]{6,})"#
        ))
        .unwrap(),
        bearer: Regex::new(r"(?i)(Bearer\s+)[A-Za-z0-9._~+/=-]{12,}").unwrap(),
        jwt: Regex::new(r"eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}").unwrap(),
        xbl: Regex::new(r#"XBL3\.0 x=[^;\s]+;(?!<hidden)[^\s"']+"#).unwrap(),
        user_dir: Regex::new(r#"(?i)([A-Z]:(?:\\|/)+(?:Users|Documents and Settings)(?:\\|/)+|/home/|/Users/)(?!<)([^\\/:*?"<>|\r\n]+)"#).unwrap(),
        email: Regex::new(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}").unwrap(),
        ipv4: Regex::new(r"(?<![\d.])(?:(?:25[0-5]|2[0-4]\d|1?\d?\d)\.){3}(?:25[0-5]|2[0-4]\d|1?\d?\d)(?![\d.])").unwrap(),
        ipv6: Regex::new(r"(?i)(?<![0-9a-f:])(?:[0-9a-f]{1,4}:){7}[0-9a-f]{1,4}(?![0-9a-f:])").unwrap(),
    })
}

/// `replace_all` that never panics: fancy-regex gives up on very long texts (backtrack limit, 2026-12-03: a 75 KB
/// launcher.log stopped the launcher at start). Then the text is done line by line, and a line that still cannot be
/// checked is hidden as a whole rather than kept with a possible secret in it.
fn replace(re: &Regex, text: &str, with: &str) -> String {
    replace_with(re, text, |caps, out| caps.expand(with, out))
}

fn replace_with(re: &Regex, text: &str, rep: impl Fn(&Captures, &mut String) + Copy) -> String {
    let run = |t: &str| -> Result<String, fancy_regex::Error> {
        re.try_replacen(t, 0, move |c: &Captures| {
            let mut out = String::new();
            rep(c, &mut out);
            out
        })
        .map(|done| done.into_owned())
    };
    if let Ok(done) = run(text) {
        return done;
    }
    let mut out = String::with_capacity(text.len());
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        match run(line) {
            Ok(done) => out.push_str(&done),
            Err(_) => out.push_str(HIDDEN),
        }
    }
    out
}

/// `text` with every sign-in secret replaced; unchanged when there is none.
///
/// Launch time: the game's old logs are scrubbed before every start, and
/// one 1.7 MB .log.gz (tens of MB unpacked) kept Java from starting for ~35 s, as fancy-regex's lookahead patterns ran
/// over the whole text. A long text is now done line by line, and only lines holding a word one of the patterns needs
/// go through them; the others cannot hold a secret.
pub fn clean(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    if text.len() <= 16 * 1024 {
        return clean_all(text);
    }
    let mut out = String::with_capacity(text.len());
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        if may_hold_secret(line) {
            out.push_str(&clean_all(line));
        } else {
            out.push_str(line);
        }
    }
    out
}

/// A word (any case) at least one pattern of `clean_all` needs in its match: "(Session ID is", "token:", the
/// --accessToken/--session/--clientId/--xuid arguments, the key=value names (…token, session_id, authorization,
/// password/passwd, secret, api_key), Bearer, a JWT's "eyJ" and "XBL3.0".
fn may_hold_secret(line: &str) -> bool {
    let l = line.to_ascii_lowercase();
    ["token", "session", "authorization", "passw", "secret", "api", "bearer", "--clientid", "--xuid", "eyj", "xbl3.0"]
        .iter()
        .any(|w| l.contains(w))
}

fn clean_all(text: &str) -> String {
    let p = p();
    let s = replace(&p.session_line, text, &format!("(Session ID {HIDDEN})"));
    let s = replace(&p.token_triple, &s, HIDDEN);
    let s = replace(&p.arg, &s, &format!("${{1}}{HIDDEN}"));
    let s = replace(&p.key_value, &s, &format!("${{1}}{HIDDEN}"));
    let s = replace(&p.bearer, &s, &format!("${{1}}{HIDDEN}"));
    let s = replace(&p.xbl, &s, &format!("XBL3.0 {HIDDEN}"));
    replace(&p.jwt, &s, HIDDEN)
}

/// Personal details out of a text about to be sent: the user name in folder paths (and the account and computer
/// name anywhere), e-mail addresses and IP addresses (loopback kept). The Minecraft name stays.
pub fn personal(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let p = p();
    let mut s = text.to_string();
    if let Some(home) = home_dir() {
        if home.len() > 3 {
            s = s.replace(&home, "<home>").replace(&home.replace('\\', "/"), "<home>").replace(&home.replace('\\', "\\\\"), "<home>");
        }
    }
    s = replace(&p.user_dir, &s, "${1}<user>");
    for name in [std::env::var("USERNAME").ok(), std::env::var("USER").ok(), std::env::var("COMPUTERNAME").ok()].into_iter().flatten() {
        if name.len() >= 3 {
            let re = Regex::new(&format!(r"(?i)(?<![A-Za-z0-9]){}(?![A-Za-z0-9])", fancy_regex::escape(&name))).unwrap();
            s = replace(&re, &s, "<user>");
        }
    }
    s = replace(&p.email, &s, "<email>");
    s = replace_with(&p.ipv4, &s, |c: &Captures, out: &mut String| {
        let ip = c.get(0).map(|m| m.as_str()).unwrap_or("");
        out.push_str(if ip.starts_with("127.") || ip == "0.0.0.0" { ip } else { "<ip>" });
    });
    replace(&p.ipv6, &s, "<ip>")
}

fn home_dir() -> Option<String> {
    std::env::var("USERPROFILE").ok().or_else(|| std::env::var("HOME").ok())
}

/// Game chat (what players wrote) stays private: those lines become one marker.
pub fn without_chat(log: &str) -> String {
    let mut out = String::with_capacity(log.len());
    let mut removed = 0;
    let parts: Vec<&str> = log.split('\n').collect();
    for (i, line) in parts.iter().enumerate() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.contains("[CHAT]") {
            removed += 1;
            continue;
        }
        out.push_str(line);
        if i + 1 < parts.len() {
            out.push('\n');
        }
    }
    if removed > 0 {
        out.push_str(&format!("\n[luka: {removed} lines of game chat left out]\n"));
    }
    out
}

pub fn gunzip(bytes: &[u8]) -> std::io::Result<String> {
    let mut s = String::new();
    let mut raw = Vec::new();
    flate2::read::GzDecoder::new(bytes).read_to_end(&mut raw)?;
    s.push_str(&String::from_utf8_lossy(&raw));
    Ok(s)
}

/// What can be read of a damaged .gz (cut off, wrong checksum), at most `max` bytes unpacked; None when nothing can.
pub fn gunzip_readable(bytes: &[u8], max: u64) -> Option<String> {
    let mut raw = Vec::new();
    // on an error the bytes unpacked before it stay in `raw`
    let _ = flate2::read::GzDecoder::new(bytes).take(max).read_to_end(&mut raw);
    (!raw.is_empty()).then(|| String::from_utf8_lossy(&raw).into_owned())
}

pub fn gzip(text: &str) -> std::io::Result<Vec<u8>> {
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    e.write_all(text.as_bytes())?;
    e.finish()
}

/// Rewrites a log file on disk (plain or .gz) when it holds a secret. True when it changed.
pub fn scrub_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else { return false };
    if !meta.is_file() || meta.len() > 64 * 1024 * 1024 {
        return false;
    }
    let Ok(raw) = std::fs::read(path) else { return false };
    let gz = path.to_string_lossy().ends_with(".gz");
    let text = if gz {
        match gunzip(&raw) {
            Ok(t) => t,
            Err(_) => return false,
        }
    } else {
        String::from_utf8_lossy(&raw).into_owned()
    };
    let cleaned = clean(&text);
    if cleaned == text {
        return false;
    }
    let out = if gz {
        match gzip(&cleaned) {
            Ok(b) => b,
            Err(_) => return false,
        }
    } else {
        cleaned.into_bytes()
    };
    let tmp = std::path::PathBuf::from(format!("{}.luka-tmp", path.display()));
    std::fs::write(&tmp, out).is_ok() && std::fs::rename(&tmp, path).is_ok()
}

/// Every log a game folder holds: logs/ (plain and .gz), crash-reports/, Java crash files.
pub fn scrub_game_folder(game: &Path) -> usize {
    let mut changed = 0;
    let each = |dir: &Path, suffixes: &[&str], changed: &mut usize| {
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if suffixes.iter().any(|s| name.ends_with(s)) && scrub_file(&e.path()) {
                    *changed += 1;
                }
            }
        }
    };
    each(&game.join("logs"), &[".log", ".log.gz"], &mut changed);
    each(&game.join("crash-reports"), &[".txt"], &mut changed);
    if let Ok(rd) = std::fs::read_dir(game) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if n.starts_with("hs_err_pid") && n.ends_with(".log") && scrub_file(&e.path()) {
                changed += 1;
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_secrets() {
        let line = "--username Bob --accessToken eyJabcdefghij.klmnopqrstu.vwxyz012345 --uuid x";
        let c = clean(line);
        assert!(!c.contains("eyJabcdefghij"), "{c}");
        assert!(c.contains("--accessToken <hidden by luka>"));
        assert!(clean("(Session ID is token:abc:0123456789abcdef0123456789abcdef)").contains("<hidden by luka>"));
        assert!(clean("\"refresh_token\": \"M.C123_BAY.abcdef\"").contains(HIDDEN));
        assert_eq!(clean("nothing here"), "nothing here");
    }

    #[test]
    fn long_text_never_panics() {
        // the launcher.log that stopped the launcher at start had long command lines with many "-D...=" options
        let line = format!("Command: java {} --accessToken abcdef123456 --username x\n", "-Dsome.option=value ".repeat(400));
        let text = line.repeat(40);
        let out = clean(&text);
        assert!(!out.contains("abcdef123456"));
        let _ = personal(&text);
    }

    /// Times scrub_game_folder on a copy of a real game folder: LUKA_SCRUB_DIR=<game folder copy>, run with --ignored.
    #[test]
    #[ignore]
    fn timing() {
        let Ok(dir) = std::env::var("LUKA_SCRUB_DIR") else { return };
        for e in std::fs::read_dir(Path::new(&dir).join("logs")).unwrap().flatten() {
            let raw = std::fs::read(e.path()).unwrap();
            let name = e.file_name().to_string_lossy().into_owned();
            let text = if name.ends_with(".gz") { gunzip(&raw).unwrap() } else { String::from_utf8_lossy(&raw).into_owned() };
            let t = std::time::Instant::now();
            let old = clean_all(&text);
            let old_ms = t.elapsed().as_millis();
            let t = std::time::Instant::now();
            let new = clean(&text);
            let new_ms = t.elapsed().as_millis();
            println!("{:>7} ms old {:>6} ms new  {} ({} KB unpacked) same={}", old_ms, new_ms, name, text.len() / 1024, old == new);
        }
    }

    #[test]
    fn hides_personal() {
        let t = personal(r"C:\Users\Someone\AppData mail a.b@example.com from 192.168.1.20 and 127.0.0.1");
        assert!(t.contains(r"C:\Users\<user>"), "{t}");
        assert!(t.contains("<email>") && t.contains("<ip>") && t.contains("127.0.0.1"));
        let chat = without_chat("a\n[CHAT] hi\nb\n");
        assert!(!chat.contains("hi") && chat.contains("1 lines of game chat"));
    }
}
