//! Branches: test versions of luka that only chosen accounts can have. luka's API is the lock: it sends a branch's list
//! and its files only to an account on the branch's access list, signed in with the Mojang proof (lukaapi.rs). What is
//! kept here (`<luka>/branches/access.json`, per account) only decides whether the window shows the choice.
//! A branch's list is signed with the release key like the public one and names its branch. It replaces the public
//! list's mods, libraries and renderers for the Minecraft versions it has; everything else stays as in the public list.
//! At each Play the access is asked again, so an account that lost it goes back to the normal version.

use crate::lukaapi;
use crate::settings::Settings;
use crate::util::{self, Algo, Res};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The address of a branch's own file in its list: it is fetched from the API with the session below.
pub const FILE_URL: &str = "branch:";
/// The API refuses this account (`list`).
pub const NO_ACCESS: &str = "no access to this branch";

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Branch {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub version: String,
}

/// The branch of this Play and the account's session with the API (memory only).
static SESSION: Mutex<Option<(String, String)>> = Mutex::new(None);

fn dir() -> PathBuf {
    util::root().join("branches")
}

fn read_access() -> Value {
    std::fs::read_to_string(dir().join("access.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).filter(Value::is_object).unwrap_or_else(|| json!({}))
}

fn remember(uuid: &str, answer: Value) {
    remember_key(&lukaapi::dashed(uuid), answer);
}

fn remember_key(key: &str, answer: Value) {
    let mut all = read_access();
    all[key] = answer;
    let _ = std::fs::create_dir_all(dir());
    let _ = util::write_atomic(&dir().join("access.json"), all.to_string().as_bytes());
}

fn list_of(answer: &Value) -> Vec<Branch> {
    util::arr(&answer["branches"]).iter().filter_map(|b| serde_json::from_value(b.clone()).ok()).filter(|b: &Branch| safe_id(&b.id)).collect()
}

fn safe_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 32 && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// The chosen account, when it can sign in to the API (an offline name cannot, except against a local test copy).
fn account() -> Option<String> {
    crate::accounts::selected().ok().flatten().filter(|a| a.microsoft() || lukaapi::local()).map(|a| a.uuid.clone())
}

/// Where this account's list is kept in access.json: its uuid for a Microsoft account, "public" for an offline one
/// (offline accounts read the branches the API shows to everyone, no sign-in).
fn cache_key() -> Option<String> {
    let chosen = crate::accounts::selected().ok().flatten()?;
    if chosen.microsoft() || lukaapi::local() {
        Some(lukaapi::dashed(&chosen.uuid))
    } else {
        Some("public".into())
    }
}

/// The branches the chosen account has, as the API last said (no network).
pub fn offered() -> Vec<Branch> {
    cache_key().map(|key| list_of(&read_access()[key])).unwrap_or_default()
}

/// The branch the next Play uses, or None for the normal version.
pub fn chosen() -> Option<Branch> {
    let id = Settings::load().get("branch", "");
    offered().into_iter().find(|b| b.id == id.trim())
}

pub fn choose(id: &str) -> Res<()> {
    if !id.is_empty() && !offered().iter().any(|b| b.id == id) {
        return Err("This account does not have that branch".into());
    }
    Settings::set("branch", id)
}

/// Asks the API whether the chosen account's branches changed, and only then signs in to read them. An offline account
/// reads the public branches, which need no sign-in.
pub fn refresh() -> Res<()> {
    if account().is_none() {
        let Some(key) = cache_key() else { return Ok(()) };
        let (status, answer) = lukaapi::call("GET", "/v1/branches/public", None, None)?;
        if status != 200 {
            return Err(lukaapi::error_of(&answer, status));
        }
        if answer["rev"] == read_access()[&key]["rev"] {
            return Ok(());
        }
        remember_key(&key, answer);
        return Ok(());
    }
    let Some(uuid) = account() else { return Ok(()) };
    let (status, answer) = lukaapi::call("GET", &format!("/v1/branches/access?uuid={}", lukaapi::dashed(&uuid)), None, None)?;
    if status != 200 {
        return Err(lukaapi::error_of(&answer, status));
    }
    let known = &read_access()[lukaapi::dashed(&uuid)];
    if answer["rev"].is_null() {
        if !known.is_null() {
            remember(&uuid, Value::Null);
        }
        return Ok(());
    }
    if answer["rev"] == known["rev"] {
        return Ok(());
    }
    let id = crate::identity(&Settings::load(), &|_| {})?;
    let token = lukaapi::sign_in(&id)?;
    let (status, answer) = lukaapi::call("GET", "/v1/branches", Some(&token), None)?;
    if status != 200 {
        return Err(lukaapi::error_of(&answer, status));
    }
    remember(&id.uuid, answer);
    Ok(())
}

/// The account lost the branch: it disappears from the choice, and the normal version is chosen.
pub fn refused(uuid: &str, id: &str) {
    for key in [lukaapi::dashed(uuid), "public".into()] {
        let mut answer = read_access()[&key].clone();
        if let Some(all) = answer["branches"].as_array_mut() {
            let before = all.len();
            all.retain(|b| b["id"] != id);
            if all.len() != before {
                answer["rev"] = "".into(); // asked again at the next refresh
                remember_key(&key, answer);
            }
        }
    }
    let _ = Settings::set("branch", "");
}

/// The branch's list for a signed-in account, checked; its files can be fetched from here on.
pub fn list(id: &str, token: &str) -> Res<Value> {
    if !safe_id(id) {
        return Err(NO_ACCESS.into());
    }
    // no session (a public branch, an offline account): the API answers public branches without one
    let auth = if token.is_empty() { None } else { Some(token) };
    let (status, answer) = lukaapi::call("GET", &format!("/v1/branches/list?branch={id}"), auth, None)?;
    if status == 403 {
        return Err(NO_ACCESS.into());
    }
    if status != 200 {
        return Err(lukaapi::error_of(&answer, status));
    }
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    let list = crate::manifest::open_branch(&answer.to_string(), id, &dir().join(format!("{id}.json")))?;
    *SESSION.lock().unwrap() = Some((id.to_string(), token.to_string()));
    Ok(list)
}

/// The public list with the branch's files in it.
pub fn merged(mut public: Value, branch: &Value) -> Value {
    for key in ["mods", "dependencies", "renderers"] {
        if !branch[key].is_null() {
            public[key] = branch[key].clone();
        }
    }
    for (version, set) in branch["versions"].as_object().into_iter().flatten() {
        public["versions"][version] = set.clone();
    }
    public
}

/// One of the branch's own files.
pub fn fetch(sha512: &str, target: &Path, jar: bool) -> Res<()> {
    let (id, token) = SESSION.lock().unwrap().clone().ok_or("Not signed in to luka")?;
    let url = format!("{}/v1/branches/file?branch={id}&sha512={sha512}", lukaapi::base());
    let auth = if token.is_empty() { None } else { Some(token.as_str()) };
    util::download_as(&url, auth, target, sha512, Algo::Sha512, jar, &mut |_, _| {})
        .map_err(|e| format!("Could not download {} from the branch: {}", util::file_name(target), e.replace(&url, "luka's server")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_branch_replaces_only_the_versions_it_has() {
        let public = json!({ "sequence": 9, "mods": ["a"], "dependencies": ["d"], "renderers": { "normal": ["n"] }, "java": "j",
            "versions": { "1.7.10": { "mods": ["b"] }, "1.21.11": { "mods": ["c"] } } });
        let old = merged(public.clone(), &json!({ "branch": "x", "sequence": 3, "versions": { "1.7.10": { "mods": ["B"] } } }));
        assert_eq!(old["mods"], json!(["a"]));
        assert_eq!(old["versions"], json!({ "1.7.10": { "mods": ["B"] }, "1.21.11": { "mods": ["c"] } }));
        let main = merged(public, &json!({ "branch": "x", "mods": ["A"], "dependencies": [], "renderers": { "normal": [] } }));
        assert_eq!((&main["mods"], &main["dependencies"], &main["java"], &main["sequence"]), (&json!(["A"]), &json!([]), &json!("j"), &json!(9)));
        assert_eq!(main["versions"]["1.7.10"]["mods"], json!(["b"]));
    }

    #[test]
    fn only_plain_ids() {
        assert!(safe_id("beta-2"));
        for bad in ["", "../x", "A", "a b", "a&b=c", &"a".repeat(33)] {
            assert!(!safe_id(bad), "{bad}");
        }
        assert_eq!(list_of(&json!({ "branches": [{ "id": "a", "name": "A" }, { "id": "../x", "name": "B" }, 3] })).len(), 1);
    }
}
