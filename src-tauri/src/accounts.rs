//! The accounts the launcher knows (ported from Accounts.java): offline names and Microsoft accounts with their refresh
//! token, in `accounts.properties`. The running game edits the same file, so it is read fresh for every operation and
//! never written when it could not be read. Refresh tokens never leave this module except into the sign-in code.

use crate::props::Props;
use crate::util::{self, Res};
use md5::{Digest, Md5};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Clone)]
pub struct Account {
    pub kind: String, // "offline" or "msa"
    pub name: String,
    pub uuid: String,
    pub refresh: String,
}

impl Account {
    pub fn microsoft(&self) -> bool {
        self.kind == "msa"
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountView {
    pub kind: String,
    pub name: String,
    pub uuid: String,
    pub selected: bool,
}

struct Store {
    list: Vec<Account>,
    selected: usize,
}

fn file() -> PathBuf {
    util::root().join("accounts.properties")
}

/// Java's UUID.nameUUIDFromBytes("OfflinePlayer:" + name), without dashes.
pub fn offline_uuid(name: &str) -> String {
    let mut h = Md5::digest(format!("OfflinePlayer:{name}").as_bytes()).to_vec();
    h[6] = (h[6] & 0x0f) | 0x30;
    h[8] = (h[8] & 0x3f) | 0x80;
    hex::encode(h)
}

fn read() -> Res<Store> {
    let p = Props::load_strict(&file()).map_err(|e| format!("Could not read the accounts: {e}"))?;
    let count: usize = p.get_or("count", "0").trim().parse().map_err(|_| "The accounts file is damaged".to_string())?;
    let mut list = Vec::with_capacity(count);
    for i in 0..count {
        let name = p.get_or(&format!("{i}.name"), "Player").to_string();
        list.push(Account {
            kind: p.get_or(&format!("{i}.type"), "offline").to_string(),
            uuid: p.get(&format!("{i}.uuid")).map(|s| s.to_string()).unwrap_or_else(|| offline_uuid(&name)),
            refresh: p.get_or(&format!("{i}.refresh"), "").to_string(),
            name,
        });
    }
    let selected: usize = p.get_or("selected", "0").trim().parse().unwrap_or(0);
    let selected = if list.is_empty() { 0 } else { selected.min(list.len() - 1) };
    Ok(Store { list, selected })
}

fn write(store: &Store) -> Res<()> {
    let mut p = Props::default();
    p.set("count", &store.list.len().to_string());
    p.set("selected", &store.selected.to_string());
    for (i, a) in store.list.iter().enumerate() {
        p.set(&format!("{i}.type"), &a.kind);
        p.set(&format!("{i}.name"), &a.name);
        p.set(&format!("{i}.uuid"), &a.uuid);
        p.set(&format!("{i}.refresh"), &a.refresh);
    }
    p.save_private(&file(), "luka accounts (the refresh token is a login: keep this file private)")
        .map_err(|e| format!("Could not save the accounts: {e}"))
}

pub fn list() -> Res<Vec<AccountView>> {
    let s = read()?;
    Ok(s.list
        .iter()
        .enumerate()
        .map(|(i, a)| AccountView { kind: a.kind.clone(), name: a.name.clone(), uuid: a.uuid.clone(), selected: i == s.selected })
        .collect())
}

pub fn selected() -> Res<Option<Account>> {
    let s = read()?;
    Ok(s.list.get(s.selected).cloned())
}

/// Like the Java launcher: a first start with no account gets an offline one named after the PC user.
pub fn ensure_one(default_name: &str) -> Res<()> {
    let s = read()?;
    if s.list.is_empty() {
        let name: String = default_name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(16).collect();
        add_offline(if name.len() >= 3 { &name } else { "Player" })?;
    }
    Ok(())
}

pub fn select(kind: &str, uuid: &str) -> Res<()> {
    let mut s = read()?;
    let i = s.list.iter().position(|a| a.kind == kind && a.uuid == uuid).ok_or("That account is gone")?;
    s.selected = i;
    write(&s)
}

/// The account removed last, kept in memory only so the window can offer Undo (its refresh token never goes to the
/// window). Gone when the launcher closes.
struct Removed {
    account: Account,
    index: usize,
    was_selected: bool,
}

static LAST_REMOVED: Mutex<Option<Removed>> = Mutex::new(None);

/// Removes one account. The active account stays active; if the active one was removed, the first one becomes active
/// (as in the Java launcher).
pub fn remove(kind: &str, uuid: &str) -> Res<()> {
    let mut s = read()?;
    let i = s.list.iter().position(|a| a.kind == kind && a.uuid == uuid).ok_or("That account is gone")?;
    let account = s.list.remove(i);
    let was_selected = i == s.selected;
    s.selected = if was_selected || s.list.is_empty() { 0 } else if i < s.selected { s.selected - 1 } else { s.selected };
    write(&s)?;
    *LAST_REMOVED.lock().unwrap() = Some(Removed { account, index: i, was_selected });
    Ok(())
}

/// Puts the account removed last back where it was (and active again if it was). Nothing happens when it was added
/// again in the meantime.
pub fn undo_remove(kind: &str, uuid: &str) -> Res<()> {
    let mut last = LAST_REMOVED.lock().unwrap();
    let r = match last.take() {
        Some(r) if r.account.kind == kind && r.account.uuid == uuid => r,
        other => {
            *last = other;
            return Err("That account can no longer be restored".into());
        }
    };
    let mut s = read()?;
    if s.list.iter().any(|a| a.kind == kind && a.uuid == uuid) {
        return Ok(());
    }
    let at = r.index.min(s.list.len());
    s.list.insert(at, r.account);
    if r.was_selected {
        s.selected = at;
    } else if s.list.len() > 1 && at <= s.selected {
        s.selected += 1;
    }
    write(&s)
}

/// 3 to 16 letters, numbers or _ (what Minecraft allows); returns the cleaned name.
pub fn clean_offline_name(name: &str) -> Res<String> {
    let clean: String = name.trim().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
    if clean.len() < 3 {
        return Err("Pick a name of 3 to 16 letters, numbers or _".into());
    }
    Ok(clean.chars().take(16).collect())
}

pub fn add_offline(name: &str) -> Res<()> {
    let name = clean_offline_name(name)?;
    let mut s = read()?;
    if let Some(i) = s.list.iter().position(|a| !a.microsoft() && a.name.eq_ignore_ascii_case(&name)) {
        s.selected = i;
    } else {
        s.list.push(Account { kind: "offline".into(), uuid: offline_uuid(&name), name, refresh: String::new() });
        s.selected = s.list.len() - 1;
    }
    write(&s)
}

pub fn add_microsoft(name: &str, uuid: &str, refresh: &str) -> Res<()> {
    let mut s = read()?;
    if let Some(i) = s.list.iter().position(|a| a.microsoft() && a.uuid == uuid) {
        s.list[i].name = name.into();
        s.list[i].refresh = refresh.into();
        s.selected = i;
    } else {
        s.list.push(Account { kind: "msa".into(), name: name.into(), uuid: uuid.into(), refresh: refresh.into() });
        s.selected = s.list.len() - 1;
    }
    write(&s)
}

/// After a silent sign-in at Play: the newest name and refresh token for that account.
pub fn update_microsoft(uuid: &str, name: &str, refresh: &str) -> Res<()> {
    let mut s = read()?;
    if let Some(a) = s.list.iter_mut().find(|a| a.microsoft() && a.uuid == uuid) {
        a.name = name.into();
        a.refresh = refresh.into();
        write(&s)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    /// Remove keeps the active account, Undo puts a removed one back in place (and active again if it was). Runs on a
    /// throw-away folder; skipped if another test already fixed the luka folder elsewhere.
    #[test]
    fn remove_and_undo_keep_order_and_selection() {
        let dir = std::env::temp_dir().join(format!("luka-next-accounts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // set before anything in this test process reads the folder (no other test reads it)
        std::env::set_var("LUKA_HOME", &dir);
        if crate::util::root() != dir.as_path() {
            return;
        }
        for n in ["Alpha", "Bravo", "Charlie"] {
            super::add_offline(n).unwrap();
        }
        let names = || super::list().unwrap().iter().map(|a| (a.name.clone(), a.selected)).collect::<Vec<_>>();
        let id = |n: &str| super::offline_uuid(n);
        // Charlie is active (added last); removing Alpha keeps Charlie active
        super::remove("offline", &id("Alpha")).unwrap();
        assert_eq!(names(), vec![("Bravo".into(), false), ("Charlie".into(), true)]);
        super::undo_remove("offline", &id("Alpha")).unwrap();
        assert_eq!(names(), vec![("Alpha".into(), false), ("Bravo".into(), false), ("Charlie".into(), true)]);
        // removing the active one makes the first active; Undo makes it active again
        super::remove("offline", &id("Charlie")).unwrap();
        assert_eq!(names(), vec![("Alpha".into(), true), ("Bravo".into(), false)]);
        super::undo_remove("offline", &id("Charlie")).unwrap();
        assert_eq!(names(), vec![("Alpha".into(), false), ("Bravo".into(), false), ("Charlie".into(), true)]);
        // only the last removed one can come back, once
        assert!(super::undo_remove("offline", &id("Charlie")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn offline_uuid_matches_java() {
        // UUID.nameUUIDFromBytes("OfflinePlayer:Notch") = b50ad385-829d-3141-a216-7e7d7539ba7f
        assert_eq!(super::offline_uuid("Notch"), "b50ad385829d3141a2167e7d7539ba7f");
    }
}
