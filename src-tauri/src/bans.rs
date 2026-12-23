//! Banned accounts and installs. luka's API lists them as hashes (GET /v1/bans); the comparison happens here, so the
//! launcher sends neither the accounts nor the install id. Looked at when the launcher starts, when the accounts change and
//! at Play. `bans.json` keeps the hashes of the accounts used on this install, so an account that was taken off still
//! counts. Once a ban was found, the install stays refused with every other account too, until that ban is off the list;
//! a copy of what was found lies beside the program, for a new luka folder. Without a connection the last list counts.

use crate::util::{self, Res};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const FILE: &str = "bans.json";
const MESSAGE: &str = "You are banned from Luka Client.";

fn hash(id: &str) -> String {
    Sha256::digest(format!("luka-ban:{id}").as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

/// The bans that hold on this install: the ones found before and the ones on its accounts, as long as they are listed.
fn matching(list: &[String], before: &[String], mine: &[String]) -> Vec<String> {
    list.iter().filter(|h| before.contains(h) || mine.contains(h)).cloned().collect()
}

fn read(file: &Path) -> Value {
    std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null)
}

/// Adds what `from` has and `to` has not.
fn join(to: &mut Vec<String>, from: Vec<String>) {
    for h in from {
        if !to.contains(&h) {
            to.push(h);
        }
    }
}

fn beside_program() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.join(FILE))
}

fn fetch() -> Option<Vec<String>> {
    let url = format!("{}/v1/bans", crate::lukaapi::base());
    let res = util::client().get(url).timeout(std::time::Duration::from_secs(4)).send().ok()?;
    if res.status().as_u16() != 200 {
        return None;
    }
    let v: Value = res.json().ok()?;
    v["bans"].is_array().then(|| strings(&v["bans"]))
}

/// Compares and saves; the bans that hold. `copy` is the file beside the program, there only while a ban holds.
fn look(root: &Path, copy: Option<&Path>, fetched: Option<Vec<String>>, ids: &[String]) -> Vec<String> {
    let file = root.join(FILE);
    let (saved, kept) = (read(&file), copy.map(read).unwrap_or(Value::Null));
    let list = fetched.unwrap_or_else(|| {
        let mut last = strings(&saved["list"]);
        join(&mut last, strings(&kept["found"]));
        last
    });
    let mut accounts = strings(&saved["accounts"]);
    join(&mut accounts, ids.iter().map(|i| hash(i)).collect());
    let mut before = strings(&saved["found"]);
    join(&mut before, strings(&kept["found"]));
    let found = matching(&list, &before, &accounts);
    let _ = std::fs::write(&file, json!({ "list": list, "accounts": accounts, "found": found }).to_string());
    if let Some(copy) = copy {
        if !found.is_empty() {
            let _ = std::fs::write(copy, json!({ "found": found }).to_string());
        } else if copy.exists() {
            let _ = std::fs::remove_file(copy);
        }
    }
    found
}

pub fn check(root: &Path) -> Res<()> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut ids = vec![crate::game::install_id(root)];
    ids.extend(crate::accounts::list()?.iter().map(|a| crate::lukaapi::dashed(&a.uuid)));
    let found = look(root, beside_program().as_deref(), fetch(), &ids);
    if found.is_empty() { Ok(()) } else { Err(MESSAGE.into()) }
}

/// The same in the background: at the start and when the accounts changed. Play says what came out.
pub fn note() {
    std::thread::spawn(|| {
        let _ = check(util::root());
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_hash_as_the_api() {
        // sha256("luka-ban:00000000-0000-0000-0000-000000000000")
        assert_eq!(hash("00000000-0000-0000-0000-000000000000"), "73a5a21ec4ef7d581330e4d743fde7f70ee4bdb1a873a1c372105731f4f46eca");
    }

    #[test]
    fn a_ban_stays_with_the_pc_until_it_is_removed() {
        let dir = std::env::temp_dir().join(format!("luka-bans-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (one, two, copy) = (dir.join("one"), dir.join("two"), dir.join("copy.json"));
        std::fs::create_dir_all(&one).unwrap();
        std::fs::create_dir_all(&two).unwrap();
        let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let banned = |root: &Path, list: Option<&[&str]>, mine: &[&str]| {
            !look(root, Some(&copy), list.map(|l| l.iter().map(|i| hash(i)).collect()), &ids(mine)).is_empty()
        };
        assert!(!banned(&one, Some(&[]), &["install", "a", "b"]));
        assert!(!banned(&one, Some(&["x"]), &["install", "b"]));
        assert!(!copy.exists());
        assert!(banned(&one, Some(&["a"]), &["install", "b"])); // the account was taken off before it was banned
        assert!(banned(&one, Some(&["a"]), &["install", "c"])); // a new account on the same install
        assert!(banned(&one, None, &["install", "c"])); // no connection
        assert!(banned(&two, None, &["other", "c"])); // a new luka folder, no connection
        assert!(banned(&two, Some(&["a"]), &["other", "c"])); // a new luka folder
        assert!(!banned(&two, Some(&["x"]), &["other", "c"])); // unbanned
        assert!(!copy.exists());
        assert!(!banned(&one, Some(&["x"]), &["install", "a"]));
        assert!(banned(&one, Some(&["install"]), &["install", "c"])); // the install itself
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// One `check` with `LUKA_HOME=<scratch folder>` and `LUKA_API=<local copy>`; skipped without LUKA_TEST_BANS=ok|banned.
    #[test]
    fn against_a_local_api() {
        let Ok(want) = std::env::var("LUKA_TEST_BANS") else { return };
        assert_eq!(if check(util::root()).is_ok() { "ok" } else { "banned" }, want);
    }
}
