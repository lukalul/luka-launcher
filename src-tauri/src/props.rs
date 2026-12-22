//! Java `.properties` files, read and written the way `java.util.Properties` does, so the Java launcher, the game
//! (cbui edits accounts.properties) and this launcher can share `launcher.properties` and `accounts.properties`.
//! Unknown keys are kept as they are; only the keys this launcher sets change.

use std::path::Path;

#[derive(Default, Clone)]
pub struct Props {
    entries: Vec<(String, String)>,
}

impl Props {
    pub fn load(path: &Path) -> Props {
        match std::fs::read(path) {
            Ok(bytes) => Props::parse(&decode(&bytes)),
            Err(_) => Props::default(),
        }
    }

    /// Like `load`, but an unreadable or damaged file is an error (accounts: never overwrite what we could not read).
    pub fn load_strict(path: &Path) -> std::io::Result<Props> {
        match std::fs::read(path) {
            Ok(bytes) => Ok(Props::parse(&decode(&bytes))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Props::default()),
            Err(e) => Err(e),
        }
    }

    pub fn parse(text: &str) -> Props {
        let mut out = Props::default();
        let mut logical = String::new();
        let mut continuing = false;
        let text = text.replace("\r\n", "\n");
        for raw in text.split(['\n', '\r']) {
            let line = raw.trim_start();
            if !continuing && (line.is_empty() || line.starts_with('#') || line.starts_with('!')) {
                continue;
            }
            // an odd number of trailing backslashes continues the line
            let trailing = line.chars().rev().take_while(|c| *c == '\\').count();
            if trailing % 2 == 1 {
                logical.push_str(&line[..line.len() - 1]);
                continuing = true;
                continue;
            }
            logical.push_str(line);
            continuing = false;
            let (k, v) = split_entry(&logical);
            out.set(&k, &v);
            logical.clear();
        }
        if !logical.is_empty() {
            let (k, v) = split_entry(&logical);
            out.set(&k, &v);
        }
        out
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    pub fn get_or<'a>(&'a self, key: &str, fallback: &'a str) -> &'a str {
        self.get(key).unwrap_or(fallback)
    }

    pub fn set(&mut self, key: &str, value: &str) {
        if let Some(e) = self.entries.iter_mut().find(|(k, _)| k == key) {
            e.1 = value.to_string();
        } else {
            self.entries.push((key.to_string(), value.to_string()));
        }
    }

    /// The text `Properties.store` would write (ASCII only, everything else as \uXXXX, which both of Java's readers take).
    pub fn to_text(&self, comment: &str) -> String {
        let mut s = String::new();
        s.push('#');
        s.push_str(comment);
        s.push('\n');
        s.push('#');
        s.push_str(&chrono::Local::now().format("%a %b %d %H:%M:%S %Y").to_string());
        s.push('\n');
        for (k, v) in &self.entries {
            s.push_str(&escape(k, true));
            s.push('=');
            s.push_str(&escape(v, false));
            s.push('\n');
        }
        s
    }

    /// Written to a temporary file first and moved into place, so a reader never sees half a file.
    pub fn save(&self, path: &Path, comment: &str) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("properties.tmp");
        std::fs::write(&tmp, self.to_text(comment))?;
        crate::util::rename_retry(&tmp, path)
    }

    /// `save` for a file with a sign-in in it: on Linux only this user can read it, from its first byte on. The new
    /// file takes the old one's place, so one that others could read is private afterwards.
    pub fn save_private(&self, path: &Path, comment: &str) -> std::io::Result<()> {
        #[cfg(unix)]
        {
            use std::io::Write;
            use std::os::unix::fs::OpenOptionsExt;
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let tmp = path.with_extension("properties.tmp");
            // one left over from a stopped start would keep its own rights
            let _ = std::fs::remove_file(&tmp);
            let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
            f.write_all(self.to_text(comment).as_bytes())?;
            drop(f);
            crate::util::rename_retry(&tmp, path)
        }
        #[cfg(not(unix))]
        self.save(path, comment)
    }
}

fn decode(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => bytes.iter().map(|b| *b as char).collect(), // ISO-8859-1, what Properties.store(OutputStream) writes
    }
}

fn split_entry(line: &str) -> (String, String) {
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    let mut key_end = chars.len();
    let mut value_start = chars.len();
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' {
            i += 2;
            continue;
        }
        if c == '=' || c == ':' || c == ' ' || c == '\t' || c == '\x0c' {
            key_end = i;
            let mut j = i;
            while j < chars.len() && (chars[j] == ' ' || chars[j] == '\t' || chars[j] == '\x0c') {
                j += 1;
            }
            if c != '=' && c != ':' && j < chars.len() && (chars[j] == '=' || chars[j] == ':') {
                j += 1;
            } else if c == '=' || c == ':' {
                j = i + 1;
            }
            while j < chars.len() && (chars[j] == ' ' || chars[j] == '\t' || chars[j] == '\x0c') {
                j += 1;
            }
            value_start = j;
            break;
        }
        i += 1;
    }
    let key: String = chars[..key_end.min(chars.len())].iter().collect();
    let value: String = if value_start < chars.len() { chars[value_start..].iter().collect() } else { String::new() };
    (unescape(&key), unescape(&value))
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('f') => out.push('\x0c'),
            Some('u') => {
                let hex: String = (0..4).filter_map(|_| it.next()).collect();
                if let Some(ch) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    out.push(ch);
                }
            }
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

fn escape(s: &str, key: bool) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for (i, c) in s.chars().enumerate() {
        match c {
            ' ' if key || i == 0 => out.push_str("\\ "),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\x0c' => out.push_str("\\f"),
            '=' | ':' | '#' | '!' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || (c as u32) > 0x7e => {
                let mut buf = [0u16; 2];
                for unit in c.encode_utf16(&mut buf) {
                    out.push_str(&format!("\\u{:04X}", unit));
                }
            }
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut p = Props::default();
        p.set("javaArgs", "-Dx=\"a b\" C:\\path");
        p.set("name", "Zoë");
        let back = Props::parse(&p.to_text("test"));
        assert_eq!(back.get("javaArgs"), Some("-Dx=\"a b\" C:\\path"));
        assert_eq!(back.get("name"), Some("Zoë"));
    }

    #[cfg(unix)]
    #[test]
    fn a_private_file_is_only_for_its_user() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("luka-private-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("made-up.properties");
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let mut p = Props::default();
        p.set("0.refresh", "not-a-token");
        p.save_private(&file, "test").unwrap();
        assert_eq!(mode(&file), 0o600);
        // an older file and a left-over temporary one, readable for everyone
        for f in [&file, &dir.join("made-up.properties.tmp")] {
            std::fs::write(f, "0.refresh=old\n").unwrap();
            std::fs::set_permissions(f, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
        p.save_private(&file, "test").unwrap();
        assert_eq!(mode(&file), 0o600);
        assert_eq!(Props::load(&file).get("0.refresh"), Some("not-a-token"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn java_forms() {
        let p = Props::parse("#c\na = 1\nb:2\nc 3\nd=C\\:\\\\x\\u00e9\nlong=one\\\n   two\n");
        assert_eq!(p.get("a"), Some("1"));
        assert_eq!(p.get("b"), Some("2"));
        assert_eq!(p.get("c"), Some("3"));
        assert_eq!(p.get("d"), Some("C:\\xé"));
        assert_eq!(p.get("long"), Some("onetwo"));
    }
}
