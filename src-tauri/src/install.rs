//! Downloads and keeps the game in step with the update list (ported from Installer.java and GameRunner.ensureAssets).
//! Same folder layout as the Java launcher, so both launchers share one install:
//!
//! ```text
//! <root>/runtime/                Java 25 (pinned by the list's javaByOs/java entry)
//! <root>/assets/                 Mojang's asset index and objects (shared by every version)
//! <home>/libs/  natives/         Minecraft, Fabric/Ornithe/Legacy Fabric libraries; LWJGL 2 natives (old versions)
//! <home>/game/mods/              luka's mods and dependencies (SHA-512 checked), plus whatever the player added
//! <home>/renderers/<name>/       the chosen renderer's set, handed to Fabric with -Dfabric.addMods
//! <home>/classpath.txt jvmargs.txt installed.json managed-mods.txt
//! ```
//! `<home>` is the luka folder itself for 1.8.9 and `<root>/<version>` for the others.

use crate::manifest;
use crate::util::{self, arr, s, Algo, Res};
use crate::versions::GameVersion;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

pub type Progress<'a> = &'a (dyn Fn(&str, f64) + Sync);

const MOJANG_MANIFEST: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const REPOS: &[&str] = &[
    "https://libraries.minecraft.net/",
    "https://maven.fabricmc.net/",
    "https://maven.ornithemc.net/releases/",
    "https://maven.legacyfabric.net/releases/",
    "https://maven.legacyfabric.net/",
    "https://repo1.maven.org/maven2/",
];
/// luka's own copy of the few Ornithe files the game needs (the mappings and the log4j patch), tried right after
/// Ornithe's server: when that server is down, new installs and repairs still finish.
const ORNITHE_MIRROR: &str = "https://client.luka.wtf/maven/";
const FABRIC_META: &str = "https://meta.fabricmc.net/v2/";
const FABRIC_MAVEN: &str = "https://maven.fabricmc.net/";
const ENCRYPTED: &str = ".jar.enc";
const RETIRED_MOD_PREFIXES: &[&str] = &["modmenu-"];
const LEFTOVER_PASS: &str = "2026-11-13";

fn natives_classifier() -> &'static str {
    if cfg!(windows) { "natives-windows" } else { "natives-linux" }
}

/// LWJGL 2's and jinput's native libraries for this system (both old versions).
fn natives() -> Vec<String> {
    let c = natives_classifier();
    vec![
        format!("org/lwjgl/lwjgl/lwjgl-platform/2.9.4+legacyfabric.15/lwjgl-platform-2.9.4+legacyfabric.15-{c}.jar"),
        format!("net/java/jinput/jinput-platform/2.0.5/jinput-platform-2.0.5-{c}.jar"),
    ]
}

pub fn game_dir(home: &Path) -> PathBuf {
    home.join("game")
}

// ---------------------------------------------------------------- parallel work

fn parallel<T: Sync>(items: &[T], threads: usize, work: impl Fn(&T) -> Res<()> + Sync, done: impl Fn(usize, usize) + Sync) -> Res<()> {
    let next = AtomicUsize::new(0);
    let count = AtomicUsize::new(0);
    let errors: Mutex<Vec<String>> = Mutex::new(vec![]);
    let total = items.len();
    std::thread::scope(|scope| {
        for _ in 0..threads.min(total).max(1) {
            scope.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::SeqCst);
                if i >= total {
                    break;
                }
                if let Err(e) = work(&items[i]) {
                    errors.lock().unwrap().push(e);
                }
                done(count.fetch_add(1, Ordering::SeqCst) + 1, total);
            });
        }
    });
    let errors = errors.into_inner().unwrap();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(format!("{} download(s) failed: {}", errors.len(), errors[0]))
    }
}

// ---------------------------------------------------------------- Java runtime

fn java_major(exe: &Path) -> i32 {
    if !exe.is_file() {
        return -1;
    }
    let Ok(out) = util::quiet_command(&exe.to_string_lossy()).arg("-version").output() else { return -1 };
    let text = format!("{}{}", String::from_utf8_lossy(&out.stderr), String::from_utf8_lossy(&out.stdout));
    parse_java_major(&text)
}

fn parse_java_major(text: &str) -> i32 {
    let Some(at) = text.find(" version \"") else { return -1 };
    let rest = &text[at + 10..];
    let version: String = rest.chars().take_while(|c| *c != '"').collect();
    let parts: Vec<&str> = version.split(['.', '-', '+', '_']).collect();
    let first = if parts.first() == Some(&"1") { parts.get(1) } else { parts.first() };
    first.and_then(|p| p.parse().ok()).unwrap_or(-1)
}

/// The installed Java 25+ in `<root>/runtime`, or None.
pub fn find_usable_runtime(root: &Path) -> Option<PathBuf> {
    let runtime = root.join("runtime/bin");
    let javaw = runtime.join(util::javaw_name());
    if javaw.is_file() && java_major(&runtime.join(util::java_cli_name())) >= 25 { Some(javaw) } else { None }
}

/// The Java build for this system named by the list: "javaByOs", else the Windows-only "java" key.
fn java_entry(manifest: &Value) -> Value {
    let mine = &manifest["javaByOs"][util::platform_id()];
    if mine.is_object() {
        return mine.clone();
    }
    if cfg!(windows) { manifest["java"].clone() } else { Value::Null }
}

fn extract_runtime_zip(archive: &Path, target: &Path) -> Res<()> {
    let f = fs::File::open(archive).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(f).map_err(|e| e.to_string())?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
        let Some(name) = entry.enclosed_name() else { return Err(format!("Unsafe path in Java archive: {}", entry.name())) };
        let mut parts = name.components();
        parts.next(); // the archive's single top-level folder
        let rel: PathBuf = parts.collect();
        if rel.as_os_str().is_empty() {
            continue;
        }
        let out = target.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(p) = out.parent() {
            fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        let mut file = fs::File::create(&out).map_err(|e| e.to_string())?;
        std::io::copy(&mut entry, &mut file).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(unix)]
pub(crate) fn extract_runtime_tar_gz(archive: &Path, target: &Path) -> Res<()> {
    let f = fs::File::open(archive).map_err(|e| e.to_string())?;
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(f));
    for entry in tar.entries().map_err(|e| e.to_string())? {
        let mut entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path().map_err(|e| e.to_string())?.into_owned();
        let mut parts = path.components();
        parts.next();
        let rel: PathBuf = parts.collect();
        if rel.as_os_str().is_empty() || rel.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
            continue;
        }
        let out = target.join(rel);
        if let Some(p) = out.parent() {
            fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        entry.unpack(&out).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(not(unix))]
pub(crate) fn extract_runtime_tar_gz(_archive: &Path, _target: &Path) -> Res<()> {
    Err("tar.gz runtimes are for Linux".into())
}

fn install_runtime(root: &Path, p: Progress, link: &str, sha256: &str, size: u64, name: &str) -> Res<PathBuf> {
    let name = util::safe_name(name)?;
    let archive = root.join(format!("{name}.download"));
    let label = "Downloading Java 25 (first run only)";
    p(label, 0.0);
    let result = (|| {
        util::download(link, &archive, sha256, Algo::Sha256, false, &mut |done, total| {
            let total = if size > 0 { size } else { total };
            if total > 0 {
                p(label, (done as f64 / total as f64).min(1.0));
            }
        })?;
        if size > 0 && fs::metadata(&archive).map(|m| m.len()).unwrap_or(0) != size {
            return Err("Java download size mismatch".to_string());
        }
        p("Unpacking Java", 1.0);
        let staging = root.join("runtime.installing");
        util::delete_tree(&staging);
        if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
            extract_runtime_tar_gz(&archive, &staging)?;
        } else {
            extract_runtime_zip(&archive, &staging)?;
        }
        if !staging.join("bin").join(util::javaw_name()).is_file() || java_major(&staging.join("bin").join(util::java_cli_name())) < 25 {
            return Err("Downloaded Java runtime is incomplete or is not Java 25+".to_string());
        }
        let runtime = root.join("runtime");
        let backup = root.join("runtime.old");
        util::delete_tree(&backup);
        if runtime.exists() {
            util::rename_retry(&runtime, &backup).map_err(|e| format!("Could not replace Java (is the game still running?): {e}"))?;
        }
        if let Err(e) = util::rename_retry(&staging, &runtime) {
            if backup.exists() && !runtime.exists() {
                let _ = fs::rename(&backup, &runtime);
            }
            return Err(format!("Could not put the new Java in place: {e}"));
        }
        util::delete_tree(&backup);
        find_usable_runtime(root).ok_or_else(|| "Installed Java failed its version check".to_string())
    })();
    let _ = fs::remove_file(&archive);
    result
}

fn install_adoptium(root: &Path, p: Progress) -> Res<PathBuf> {
    let os = if cfg!(windows) { "windows" } else { "linux" };
    let url = format!("https://api.adoptium.net/v3/assets/latest/25/hotspot?architecture=x64&image_type=jre&os={os}&vendor=eclipse");
    let list = util::get_json(&url)?;
    let pack = &arr(&list).first().ok_or("Adoptium returned no Temurin 25 JRE")?["binary"]["package"];
    let (link, sum, name) = (s(&pack["link"]), s(&pack["checksum"]), s(&pack["name"]));
    if link.is_empty() || sum.is_empty() || name.is_empty() {
        return Err("Adoptium's answer is missing the JRE link, checksum or name".into());
    }
    install_runtime(root, p, &link, &sum, pack["size"].as_u64().unwrap_or(0), &name)
}

fn install_corretto(root: &Path, p: Progress) -> Res<PathBuf> {
    let (os, ext) = if cfg!(windows) { ("windows", "zip") } else { ("linux", "tar.gz") };
    let file = format!("amazon-corretto-25-x64-{os}-jdk.{ext}");
    let sum = util::get_text(&format!("https://corretto.aws/downloads/latest_sha256/{file}"))?.trim().to_string();
    if sum.len() != 64 || !sum.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("Corretto returned no usable checksum".into());
    }
    install_runtime(root, p, &format!("https://corretto.aws/downloads/latest/{file}"), &sum, 0, &format!("corretto-25.{ext}"))
}

/// No Java from the list: the newest Temurin 25, else Corretto 25 (Adoptium's files live on GitHub).
fn install_fallback(root: &Path, p: Progress) -> Res<PathBuf> {
    install_adoptium(root, p).or_else(|first| {
        util::log(&format!("Temurin 25 from Adoptium failed: {first}"));
        install_corretto(root, p).map_err(|second| {
            util::log(&format!("Corretto 25 failed: {second}"));
            first
        })
    })
}

/// luka runs on one exact Java build named in the signed list; anything else is replaced (a failed download keeps a
/// working Java). With no Java at all: the list's build, else the newest Temurin 25, else Corretto 25.
fn sync_java(root: &Path, manifest: &Value, p: Progress) -> Res<PathBuf> {
    let java = java_entry(manifest);
    let (version, implementor, link, sum, file) =
        (s(&java["version"]), s(&java["implementor"]), s(&java["url"]), s(&java["sha256"]), s(&java["file"]));
    let current = find_usable_runtime(root);
    if version.is_empty() || implementor.is_empty() || link.is_empty() || sum.is_empty() || file.is_empty() {
        return match current {
            Some(j) => Ok(j),
            None => install_fallback(root, p),
        };
    }
    if let (Some(j), Ok(release)) = (&current, fs::read_to_string(root.join("runtime/release"))) {
        let lines: Vec<&str> = release.lines().collect();
        if lines.contains(&format!("JAVA_RUNTIME_VERSION=\"{version}\"").as_str()) && lines.contains(&format!("IMPLEMENTOR=\"{implementor}\"").as_str()) {
            return Ok(j.clone());
        }
    }
    p(if current.is_some() { "Updating Java" } else { "Downloading Java 25 (first run only)" }, 0.0);
    match install_runtime(root, p, &link, &sum, java["size"].as_u64().unwrap_or(0), &file) {
        Ok(j) => Ok(j),
        Err(e) => {
            util::log(&format!("Java {version} from the update list failed: {e}"));
            match current {
                Some(j) => Ok(j),
                None => install_fallback(root, p).map_err(|_| e),
            }
        }
    }
}

// ---------------------------------------------------------------- Minecraft and libraries

struct Job {
    url: String,
    file: PathBuf,
    sha1: String,
    maven: Option<String>,
}

fn applies(rules: &Value) -> bool {
    let rules = arr(rules);
    if rules.is_empty() {
        return true;
    }
    let mut allowed = false;
    for rule in rules {
        let os = &rule["os"];
        let name = s(&os["name"]);
        let arch = s(&os["arch"]);
        let version = s(&os["version"]);
        let actual = std::env::consts::ARCH;
        let arch_ok = arch.is_empty() || (arch == "x86" && actual == "x86") || (arch == "x86_64" && actual == "x86_64") || (arch == "arm64" && actual == "aarch64");
        let features_ok = rule["features"].as_object().map(|f| !f.values().any(|v| v.as_bool() == Some(true))).unwrap_or(true);
        let matches = (name.is_empty() || name == util::rule_name()) && arch_ok && version.is_empty() && features_ok;
        if matches {
            allowed = s(&rule["action"]) == "allow";
        }
    }
    allowed
}

fn repos_for(path: &str) -> Vec<&'static str> {
    let best = if path.starts_with("net/fabricmc/") {
        "https://maven.fabricmc.net/"
    } else if path.starts_with("net/ornithemc/") {
        "https://maven.ornithemc.net/releases/"
    } else if path.contains("legacyfabric") {
        "https://maven.legacyfabric.net/releases/"
    } else if path.starts_with("com/mojang/") || path.starts_with("net/java/") || path.starts_with("tv/twitch/") {
        "https://libraries.minecraft.net/"
    } else {
        "https://repo1.maven.org/maven2/"
    };
    let mut order = vec![best];
    if path.starts_with("net/ornithemc/") {
        order.push(ORNITHE_MIRROR);
    }
    order.extend(REPOS.iter().copied().filter(|r| *r != best));
    order
}

fn fetch_job(j: &Job, repair: bool) -> Res<()> {
    if let Some(path) = &j.maven {
        let mut last = String::new();
        for repo in repos_for(path) {
            let url = format!("{repo}{path}");
            let sha = util::get_text_opt(&format!("{url}.sha1"), true).ok().flatten().unwrap_or_default();
            let expected = sha.split_whitespace().next().unwrap_or("").to_string();
            if j.file.is_file() && (!repair || expected.is_empty() || util::hash_matches(&j.file, &expected, Algo::Sha1)) && util::valid_jar(&j.file) {
                return Ok(());
            }
            match util::download(&url, &j.file, &expected, Algo::Sha1, true, &mut |_, _| {}) {
                Ok(()) => return Ok(()),
                Err(e) => last = e,
            }
        }
        return Err(format!("No repository had {path} ({last})"));
    }
    if j.file.is_file() && (!repair || j.sha1.is_empty() || util::hash_matches(&j.file, &j.sha1, Algo::Sha1)) {
        return Ok(());
    }
    util::download(&j.url, &j.file, &j.sha1, Algo::Sha1, true, &mut |_, _| {})
}

fn run_jobs(jobs: &[Job], repair: bool, p: Progress, from: f64, to: f64, label: &str) -> Res<()> {
    parallel(jobs, 6, |j| fetch_job(j, repair), |n, total| p(&format!("{label} {n}/{total}"), from + (to - from) * n as f64 / total.max(1) as f64))
}

fn version_json(id: &str) -> Res<Value> {
    let list = util::get_json(MOJANG_MANIFEST)?;
    for v in arr(&list["versions"]) {
        if s(&v["id"]) == id {
            return util::get_json(&s(&v["url"]));
        }
    }
    Err(format!("Minecraft {id} is absent from Mojang's version manifest"))
}

fn install_asset_index(root: &Path, version: &Value, repair: bool) -> Res<()> {
    let index = &version["assetIndex"];
    let id = s(&index["id"]);
    let target = root.join(format!("assets/indexes/{id}.json"));
    let sha1 = s(&index["sha1"]);
    if !target.is_file() || (repair && !sha1.is_empty() && !util::hash_matches(&target, &sha1, Algo::Sha1)) {
        util::download(&s(&index["url"]), &target, &sha1, Algo::Sha1, false, &mut |_, _| {})?;
    }
    Ok(())
}

fn relative(base: &Path, file: &Path) -> String {
    file.strip_prefix(base).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_default()
}

/// Installs (or repairs) a version and its mods. Repair hashes every file it has a hash for.
pub fn install(root: &Path, v: &GameVersion, manifest: &Value, renderer: &str, repair: bool, p: Progress) -> Res<()> {
    if v.modern {
        return install_modern(root, v, manifest, renderer, repair, p);
    }
    let home = v.home(root);
    fs::create_dir_all(&home).map_err(|e| e.to_string())?;
    sync_java(root, manifest, p)?;
    manifest::section(manifest, v)?; // say "not out yet" before downloading a plain game
    let cp_file = home.join("classpath.txt");
    if !cp_file.is_file() {
        util::write_atomic(&cp_file, v.classpath.unwrap_or("").as_bytes())?;
    }
    let jvm_file = home.join("jvmargs.txt");
    if !jvm_file.exists() {
        util::write_atomic(&jvm_file, v.jvmargs.unwrap_or("").as_bytes())?;
    }
    p(&format!("{} Minecraft {} and mods{}", if repair { "Repairing" } else { "Installing" }, v.id, if repair { "" } else { " (first run only)" }), 0.01);
    let version = version_json(v.id)?;
    let libs = home.join("libs");
    let mut jobs = vec![];
    let client = &version["downloads"]["client"];
    jobs.push(Job { url: s(&client["url"]), file: libs.join(v.client_path()), sha1: s(&client["sha1"]), maven: None });
    let wanted: HashSet<String> = util::lines(&cp_file).into_iter().collect();
    for lib in arr(&version["libraries"]) {
        if !applies(&lib["rules"]) {
            continue;
        }
        let a = &lib["downloads"]["artifact"];
        let (path, url) = (s(&a["path"]), s(&a["url"]));
        if !path.is_empty() && !url.is_empty() && wanted.contains(&path) {
            jobs.push(Job { url, file: libs.join(util::safe_path(&path)?), sha1: s(&a["sha1"]), maven: None });
        }
    }
    let have: HashSet<String> = jobs.iter().map(|j| relative(&libs, &j.file)).collect();
    for entry in util::lines(&cp_file) {
        if !have.contains(&entry) {
            jobs.push(Job { url: String::new(), file: libs.join(util::safe_path(&entry)?), sha1: String::new(), maven: Some(entry) });
        }
    }
    run_jobs(&jobs, repair, p, 0.03, 0.62, "Downloading libraries")?;
    let native_jobs: Vec<Job> = natives()
        .into_iter()
        .map(|path| Job { url: String::new(), file: home.join("natives").join(path.rsplit('/').next().unwrap_or("")), sha1: String::new(), maven: Some(path) })
        .collect();
    run_jobs(&native_jobs, repair, p, 0.62, 0.69, "Downloading native libraries")?;
    install_asset_index(root, &version, repair)?;
    sync_mods(root, v, manifest, renderer, repair, p)?;
    let stamp = format!(
        "{{\n  \"minecraft\": \"{}\",\n  \"launcher\": \"next-{}\",\n  \"installedAt\": \"{}\"\n}}\n",
        v.id,
        env!("CARGO_PKG_VERSION"),
        chrono::Local::now().format("%Y-%m-%dT%H:%M:%S%:z")
    );
    util::write_atomic(&home.join("installed.json"), stamp.as_bytes())?;
    p(if repair { "Repair complete" } else { "Installation complete" }, 1.0);
    Ok(())
}

pub fn is_installed(root: &Path, v: &GameVersion) -> bool {
    if find_usable_runtime(root).is_none() {
        return false;
    }
    let home = v.home(root);
    if v.modern {
        return is_installed_modern(root, v);
    }
    if !util::valid_jar(&home.join("libs").join(v.client_path())) {
        return false;
    }
    let cp = util::lines(&home.join("classpath.txt"));
    if cp.is_empty() {
        return false;
    }
    for entry in &cp {
        let lib = home.join("libs").join(entry);
        let ok = if entry.ends_with(ENCRYPTED) { lib.is_file() } else { util::valid_jar(&lib) };
        if !ok {
            return false;
        }
    }
    for path in natives() {
        if !util::valid_jar(&home.join("natives").join(path.rsplit('/').next().unwrap_or(""))) {
            return false;
        }
    }
    home.join("jvmargs.txt").is_file()
        && root.join(format!("assets/indexes/{}.json", v.asset_index.unwrap_or(""))).is_file()
        && home.join("installed.json").is_file()
}

/// Deletes retired mod jars (the Fabric mod-list screen) from the game folder.
pub fn retire_mods(root: &Path, v: &GameVersion) -> usize {
    let mut removed = 0;
    if let Ok(rd) = fs::read_dir(game_dir(&v.home(root)).join("mods")) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if mod_file(&name) && RETIRED_MOD_PREFIXES.iter().any(|p| name.starts_with(p)) && fs::remove_file(e.path()).is_ok() {
                removed += 1;
            }
        }
    }
    removed
}

// ---------------------------------------------------------------- luka's mods

struct ModFile {
    file: String,
    url: String,
    mirror: String,
    sha512: String,
    target: PathBuf,
}

impl ModFile {
    fn new(entry: &Value, dir: &Path) -> Res<ModFile> {
        let file = util::safe_name(&s(&entry["file"]))?;
        let (url, sha512) = (s(&entry["url"]), s(&entry["sha512"]));
        if url.is_empty() || sha512.is_empty() {
            return Err("Invalid download entry (file, url and sha512 are required)".into());
        }
        Ok(ModFile { target: dir.join(&file), file, url, mirror: s(&entry["mirror"]), sha512 })
    }
}

fn mod_file(name: &str) -> bool {
    let l = name.to_lowercase();
    l.ends_with(".jar") || l.ends_with(ENCRYPTED)
}

fn twin(name: &str) -> String {
    if name.to_lowercase().ends_with(ENCRYPTED) { name[..name.len() - 4].to_string() } else { format!("{name}.enc") }
}

fn fetch_mod(m: &ModFile) -> Res<()> {
    let jar = !m.file.to_lowercase().ends_with(ENCRYPTED);
    if m.url == crate::branches::FILE_URL {
        return crate::branches::fetch(&m.sha512, &m.target, jar);
    }
    match util::download(&m.url, &m.target, &m.sha512, Algo::Sha512, jar, &mut |_, _| {}) {
        Ok(()) => Ok(()),
        Err(e) if m.mirror.is_empty() => Err(e),
        Err(_) => util::download(&m.mirror, &m.target, &m.sha512, Algo::Sha512, jar, &mut |_, _| {}),
    }
}

/// Whether this jar is one of the mods the player switched off.
fn switched_off(file: &str, off: &[&str]) -> bool {
    let file = file.to_lowercase();
    off.iter().any(|name| file.starts_with(name))
}

/// Brings luka's mods, dependencies and the chosen renderer's set to what the list says (every Play).
pub fn sync_mods(root: &Path, v: &GameVersion, manifest: &Value, renderer: &str, repair: bool, p: Progress) -> Res<()> {
    sync_java(root, manifest, p)?;
    let set = manifest::section(manifest, v)?;
    let home = v.home(root);
    let mods = game_dir(&home).join("mods");
    let renderer_dir = home.join("renderers").join(renderer);
    let off = crate::settings::Settings::load().mods_off();
    let mut wanted = vec![];
    for e in arr(&set["mods"]).iter().chain(arr(&set["dependencies"])) {
        let m = ModFile::new(e, &mods)?;
        // not wanted: a jar that is there goes with the retired ones below
        if !switched_off(&m.file, &off) {
            wanted.push(m);
        }
    }
    for e in arr(&set["renderers"][renderer]) {
        wanted.push(ModFile::new(e, &renderer_dir)?);
    }
    fs::create_dir_all(&mods).map_err(|e| e.to_string())?;
    fs::create_dir_all(&renderer_dir).map_err(|e| e.to_string())?;
    remove_retired(&home, &mods, &renderer_dir, &wanted)?;
    remove_leftovers(&home, &mods, &wanted);
    remove_twins(&wanted);
    // a renderer jar left in the shared mods folder would load on both paths
    if let Some(groups) = set["renderers"].as_object() {
        for list in groups.values() {
            for e in arr(list) {
                if let Ok(name) = util::safe_name(&s(&e["file"])) {
                    let _ = fs::remove_file(mods.join(&name));
                    let _ = fs::remove_file(mods.join(twin(&name)));
                }
            }
        }
    }
    let _ = repair; // mods are always hash-checked
    parallel(
        &wanted,
        8,
        |m| if util::hash_matches(&m.target, &m.sha512, Algo::Sha512) { Ok(()) } else { fetch_mod(m) },
        |n, total| p(&format!("Checking mods {n}/{total}"), 0.70 + 0.26 * n as f64 / total.max(1) as f64),
    )?;
    #[cfg(feature = "testjars")]
    test_jars(v.id, &wanted)?;
    install_defaults(&home, set)?;
    if v.modern {
        write_renderer_args(&home, set)?;
        write_first_run_options_modern(&home)?;
    } else {
        write_first_run_options(&home)?;
    }
    Ok(())
}

/// Only in test builds (`--features testjars`): a jar in `test-jars/<version>/` beside the launcher replaces the
/// released one of the same name. The next Play in an ordinary launcher puts the released one back.
#[cfg(feature = "testjars")]
fn test_jars(version: &str, wanted: &[ModFile]) -> Res<()> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.with_file_name("test-jars").join(version);
    for m in wanted {
        let jar = dir.join(&m.file);
        if jar.is_file() {
            fs::copy(&jar, &m.target).map_err(|e| format!("{}: {e}", m.file))?;
            util::log(&format!("test jar: {version} {}", m.file));
        }
    }
    Ok(())
}

fn remove_twins(wanted: &[ModFile]) {
    let names: HashSet<String> = wanted.iter().map(|m| m.target.to_string_lossy().to_lowercase()).collect();
    for m in wanted {
        let other = m.target.with_file_name(twin(&m.file));
        if !names.contains(&other.to_string_lossy().to_lowercase()) {
            let _ = fs::remove_file(other);
        }
    }
}

/// What an earlier release installed and this one no longer lists goes; the player's own mods stay.
fn remove_retired(home: &Path, mods: &Path, renderer_dir: &Path, wanted: &[ModFile]) -> Res<()> {
    let names: HashSet<&str> = wanted.iter().map(|m| m.file.as_str()).collect();
    let mut managed = String::new();
    for m in wanted {
        if m.target.parent() == Some(mods) {
            managed.push_str(&m.file);
            managed.push('\n');
        }
    }
    let list = home.join("managed-mods.txt");
    for old in util::lines(&list) {
        if !names.contains(old.as_str()) {
            if let Ok(n) = util::safe_name(&old) {
                let _ = fs::remove_file(mods.join(n));
            }
        }
    }
    util::write_atomic(&list, managed.as_bytes())?;
    if let Ok(rd) = fs::read_dir(renderer_dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if mod_file(&n) && !names.contains(n.as_str()) {
                let _ = fs::remove_file(e.path());
            }
        }
    }
    Ok(())
}

fn remove_leftovers(home: &Path, mods: &Path, wanted: &[ModFile]) {
    let luka_jar = fancy_regex::Regex::new(
        r"(?i)^((cbui|envoy|hcfopt|subframe|nowplaying|motionblur|fastpacks|fullbright|bakeplus|customsky|customcolors|schematics)-ornithe-[^/\\]*|astatine-[^/\\]*)\.jar(\.enc)?$",
    )
    .unwrap();
    let keep: HashSet<String> = wanted.iter().map(|m| m.file.to_lowercase()).collect();
    if let Ok(rd) = fs::read_dir(mods) {
        for e in rd.flatten() {
            if !e.path().is_file() {
                continue;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            let lower = name.to_lowercase();
            let partial = lower.ends_with(".part") || lower.ends_with(".download");
            let old = luka_jar.is_match(&name).unwrap_or(false) && !keep.contains(&lower);
            if partial || old {
                let _ = fs::remove_file(e.path());
            }
        }
    }
    let marker = home.join("leftovers-cleaned.txt");
    if util::lines(&marker).first().map(|l| l.trim() == LEFTOVER_PASS).unwrap_or(false) {
        return;
    }
    let processed = game_dir(home).join(".fabric/processedMods");
    if processed.is_dir() && fs::remove_dir_all(&processed).is_err() {
        return; // in use (the game runs): next Play
    }
    let _ = util::write_atomic(&marker, format!("{LEFTOVER_PASS}\n").as_bytes());
}

/// The default settings zip fills in only what the player does not already have (once).
fn install_defaults(home: &Path, set: &Value) -> Res<()> {
    let (url, sha) = (s(&set["defaults"]["url"]), s(&set["defaults"]["sha512"]));
    let config = game_dir(home).join("config");
    if url.is_empty() || config.join(".luka-defaults").is_file() {
        return Ok(());
    }
    let zip_path = home.join("defaults.zip.download");
    util::download(&url, &zip_path, &sha, Algo::Sha512, true, &mut |_, _| {})?;
    let result = (|| {
        let mut zip = zip::ZipArchive::new(fs::File::open(&zip_path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
            let Some(rel) = entry.enclosed_name() else { return Err(format!("Unsafe path in defaults: {}", entry.name())) };
            let out = config.join(rel);
            if entry.is_dir() {
                fs::create_dir_all(&out).map_err(|e| e.to_string())?;
                continue;
            }
            if out.exists() {
                continue;
            }
            if let Some(p) = out.parent() {
                fs::create_dir_all(p).map_err(|e| e.to_string())?;
            }
            let mut f = fs::File::create(&out).map_err(|e| e.to_string())?;
            std::io::copy(&mut entry, &mut f).map_err(|e| e.to_string())?;
        }
        fs::create_dir_all(&config).map_err(|e| e.to_string())?;
        fs::write(config.join(".luka-defaults"), b"").map_err(|e| e.to_string())
    })();
    let _ = fs::remove_file(&zip_path);
    result
}

fn nl() -> &'static str {
    if cfg!(windows) { "\r\n" } else { "\n" }
}

/// Vanilla starts a new player at 120 FPS with VSync on; luka should not. Never touches an existing options file.
fn write_first_run_options(home: &Path) -> Res<()> {
    let options = game_dir(home).join("options.txt");
    if options.exists() {
        return Ok(());
    }
    util::write_atomic(&options, ["maxFps:260", "enableVsync:false", ""].join(nl()).as_bytes())
}

fn write_first_run_options_modern(home: &Path) -> Res<()> {
    let options = game_dir(home).join("options.txt");
    if options.exists() {
        return Ok(());
    }
    let mut lines = vec![];
    let world = launch_properties(home).get_or("worldVersion", "").to_string();
    if !world.is_empty() {
        lines.push(format!("version:{world}"));
    }
    for l in ["maxFps:260", "enableVsync:false", "onboardAccessibility:false", "tutorialStep:none", ""] {
        lines.push(l.into());
    }
    util::write_atomic(&options, lines.join(nl()).as_bytes())
}

fn write_renderer_args(home: &Path, set: &Value) -> Res<()> {
    for r in ["normal", "vulkan"] {
        let mut out = String::new();
        for a in arr(&set["gameArgs"][r]) {
            if let Some(t) = a.as_str().map(str::trim).filter(|t| !t.is_empty()) {
                out.push_str(t);
                out.push('\n');
            }
        }
        util::write_atomic(&home.join(format!("gameargs-{r}.txt")), out.as_bytes())?;
    }
    Ok(())
}

// ---------------------------------------------------------------- assets

/// Mojang's sounds and language files for an asset index (shared by every version).
pub fn ensure_assets(root: &Path, index_id: &str, index_url: &str, p: Progress) -> Res<()> {
    let assets = root.join("assets");
    let index = assets.join(format!("indexes/{index_id}.json"));
    if !index.is_file() {
        p("Downloading asset index", 0.03);
        util::download(index_url, &index, "", Algo::Sha1, false, &mut |_, _| {})?;
    }
    let json: Value = serde_json::from_str(&fs::read_to_string(&index).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let mut missing: Vec<String> = vec![];
    if let Some(objects) = json["objects"].as_object() {
        let mut seen = HashSet::new();
        for o in objects.values() {
            let h = s(&o["hash"]);
            if h.len() == 40 && h.chars().all(|c| c.is_ascii_hexdigit()) && seen.insert(h.clone()) && !assets.join(format!("objects/{}/{h}", &h[..2])).is_file() {
                missing.push(h);
            }
        }
    }
    if missing.is_empty() {
        return Ok(());
    }
    util::log(&format!("Downloading {} missing assets", missing.len()));
    parallel(
        &missing,
        16,
        |h| {
            let pre = &h[..2];
            let target = assets.join(format!("objects/{pre}/{h}"));
            util::download(&format!("https://resources.download.minecraft.net/{pre}/{h}"), &target, h, Algo::Sha1, false, &mut |_, _| {})
        },
        |n, total| {
            if n % 20 == 0 || n == total {
                p(&format!("Downloading assets {n}/{total}"), 0.05 + 0.8 * n as f64 / total as f64)
            }
        },
    )
}

// ---------------------------------------------------------------- modern versions (1.21.11)

pub fn launch_properties(home: &Path) -> crate::props::Props {
    crate::props::Props::load(&home.join("launch.properties"))
}

fn arguments(list: &Value) -> Vec<String> {
    let mut out = vec![];
    for item in arr(list) {
        if let Some(t) = item.as_str() {
            out.push(t.to_string());
            continue;
        }
        if !applies(&item["rules"]) {
            continue;
        }
        match &item["value"] {
            Value::String(t) => out.push(t.clone()),
            other => out.extend(arr(other).iter().filter_map(|v| v.as_str().map(String::from))),
        }
    }
    out
}

fn library_key(name: &str, path: &str) -> String {
    let parts: Vec<&str> = name.split(':').collect();
    if parts.len() < 3 {
        return path.to_string();
    }
    format!("{}:{}{}", parts[0], parts[1], if parts.len() > 3 { format!(":{}", parts[3]) } else { String::new() })
}

fn maven_path(name: &str) -> Res<String> {
    let parts: Vec<&str> = name.split(':').collect();
    if !(3..=4).contains(&parts.len()) {
        return Err(format!("Unusable library name: {name}"));
    }
    let file = format!("{}-{}{}.jar", parts[1], parts[2], if parts.len() == 4 { format!("-{}", parts[3]) } else { String::new() });
    util::safe_path(&format!("{}/{}/{}/{}", parts[0].replace('.', "/"), parts[1], parts[2], file))
}

fn world_version(client_jar: &Path) -> String {
    let Ok(f) = fs::File::open(client_jar) else { return String::new() };
    let Ok(mut zip) = zip::ZipArchive::new(f) else { return String::new() };
    let Ok(mut entry) = zip.by_name("version.json") else { return String::new() };
    let mut text = String::new();
    if std::io::Read::read_to_string(&mut entry, &mut text).is_err() {
        return String::new();
    }
    serde_json::from_str::<Value>(&text).ok().and_then(|v| v["world_version"].as_i64()).filter(|w| *w > 0).map(|w| w.to_string()).unwrap_or_default()
}

fn install_modern(root: &Path, v: &GameVersion, manifest: &Value, renderer: &str, repair: bool, p: Progress) -> Res<()> {
    let home = v.home(root);
    fs::create_dir_all(&home).map_err(|e| e.to_string())?;
    let java = sync_java(root, manifest, p)?;
    let set = manifest::section(manifest, v)?;
    p(&format!("{} Minecraft {} and mods", if repair { "Repairing" } else { "Installing" }, v.id), 0.01);
    let mut loader = s(&set["fabricLoader"]);
    if loader.is_empty() {
        loader = v.fabric_loader.unwrap_or("").to_string();
    }
    if loader.is_empty() || !loader.chars().all(|c| c.is_ascii_alphanumeric() || ".+_-".contains(c)) {
        return Err(format!("Unusable Fabric Loader version: {loader}"));
    }
    let version = version_json(v.id)?;
    let java_needed = version["javaVersion"]["majorVersion"].as_i64().unwrap_or(0) as i32;
    let java_cli = java.with_file_name(util::java_cli_name());
    if java_needed > 0 && java_major(&java_cli) < java_needed {
        return Err(format!("Minecraft {} needs Java {java_needed}", v.id));
    }
    let fabric = util::get_json(&format!("{FABRIC_META}versions/loader/{}/{loader}/profile/json", v.id))?;
    if s(&fabric["inheritsFrom"]) != v.id {
        return Err(format!("Fabric's loader profile is not for Minecraft {}", v.id));
    }
    let libs = home.join("libs");
    let mut order: Vec<String> = vec![];
    let mut libraries: HashMap<String, Job> = HashMap::new();
    for lib in arr(&version["libraries"]) {
        if !applies(&lib["rules"]) {
            continue;
        }
        let a = &lib["downloads"]["artifact"];
        let (path, url) = (s(&a["path"]), s(&a["url"]));
        if path.is_empty() || url.is_empty() {
            continue;
        }
        let key = library_key(&s(&lib["name"]), &path);
        if libraries.insert(key.clone(), Job { url, file: libs.join(util::safe_path(&path)?), sha1: s(&a["sha1"]), maven: None }).is_none() {
            order.push(key);
        }
    }
    for lib in arr(&fabric["libraries"]) {
        let name = s(&lib["name"]);
        let path = maven_path(&name)?;
        let mut base = s(&lib["url"]);
        if base.is_empty() {
            base = FABRIC_MAVEN.into();
        }
        if !base.ends_with('/') {
            base.push('/');
        }
        let mut sha1 = s(&lib["sha1"]);
        if sha1.is_empty() {
            sha1 = util::get_text_opt(&format!("{base}{path}.sha1"), true).ok().flatten().unwrap_or_default().split_whitespace().next().unwrap_or("").to_string();
        }
        let key = library_key(&name, &path);
        order.retain(|k| *k != key); // Fabric's copy of a library Mojang also lists is the one used
        order.push(key.clone());
        libraries.insert(key, Job { url: format!("{base}{path}"), file: libs.join(&path), sha1, maven: None });
    }
    let client = &version["downloads"]["client"];
    if s(&client["url"]).is_empty() {
        return Err(format!("Mojang's version json for {} has no client download", v.id));
    }
    let client_jar = libs.join(v.client_path());
    let mut jobs: Vec<Job> = order.iter().filter_map(|k| libraries.remove(k)).collect();
    let mut cp = String::from("# made by the launcher from Mojang's and Fabric's metadata; rewritten on every install\n");
    for j in &jobs {
        cp.push_str(&relative(&libs, &j.file));
        cp.push('\n');
    }
    cp.push_str(&v.client_path());
    cp.push('\n');
    jobs.push(Job { url: s(&client["url"]), file: client_jar.clone(), sha1: s(&client["sha1"]), maven: None });
    run_jobs(&jobs, repair, p, 0.03, 0.62, "Downloading libraries")?;
    util::write_atomic(&home.join("classpath.txt"), cp.as_bytes())?;

    let mut jvm = String::from("# made by the launcher from Mojang's and Fabric's metadata; rewritten on every install\n");
    let mut flags = arguments(&version["arguments"]["jvm"]);
    flags.extend(arguments(&fabric["arguments"]["jvm"]));
    let mut i = 0;
    while i < flags.len() {
        let f = &flags[i];
        if f == "-cp" || f == "-classpath" {
            i += 2;
            continue;
        }
        if !f.contains("${classpath}") {
            jvm.push_str(f);
            jvm.push('\n');
        }
        i += 1;
    }
    util::write_atomic(&home.join("jvmargs.txt"), jvm.as_bytes())?;
    let game: String = arguments(&fabric["arguments"]["game"]).iter().map(|a| format!("{a}\n")).collect();
    util::write_atomic(&home.join("gameargs.txt"), game.as_bytes())?;

    let main_class = match &fabric["mainClass"] {
        Value::String(t) => t.clone(),
        other => s(&other["client"]),
    };
    if main_class.is_empty() {
        return Err("Fabric's loader profile names no main class".into());
    }
    let index = &version["assetIndex"];
    if s(&index["id"]).is_empty() {
        return Err(format!("Mojang's version json for {} has no asset index", v.id));
    }
    let mut launch = crate::props::Props::default();
    launch.set("minecraft", v.id);
    launch.set("fabricLoader", &loader);
    launch.set("mainClass", &main_class);
    launch.set("assetIndex", &s(&index["id"]));
    launch.set("assetIndexUrl", &s(&index["url"]));
    let vt = s(&version["type"]);
    launch.set("versionType", if vt.is_empty() { "release" } else { &vt });
    launch.set("worldVersion", &world_version(&client_jar));
    if java_needed > 0 {
        launch.set("javaMajor", &java_needed.to_string());
    }
    launch.save(&home.join("launch.properties"), &format!("luka launcher: how Minecraft {} starts (made at install)", v.id)).map_err(|e| e.to_string())?;
    install_asset_index(root, &version, repair)?;
    sync_mods(root, v, manifest, renderer, repair, p)?;
    let stamp = format!(
        "{{\n  \"minecraft\": \"{}\",\n  \"fabricLoader\": \"{loader}\",\n  \"launcher\": \"next-{}\",\n  \"installedAt\": \"{}\"\n}}\n",
        v.id,
        env!("CARGO_PKG_VERSION"),
        chrono::Local::now().format("%Y-%m-%dT%H:%M:%S%:z")
    );
    util::write_atomic(&home.join("installed.json"), stamp.as_bytes())?;
    p(if repair { "Repair complete" } else { "Installation complete" }, 1.0);
    Ok(())
}

fn is_installed_modern(root: &Path, v: &GameVersion) -> bool {
    let home = v.home(root);
    if !util::valid_jar(&home.join("libs").join(v.client_path())) {
        return false;
    }
    let cp = util::lines(&home.join("classpath.txt"));
    if cp.is_empty() || !cp.iter().all(|e| util::valid_jar(&home.join("libs").join(e))) {
        return false;
    }
    let launch = launch_properties(&home);
    let index = launch.get_or("assetIndex", "");
    !index.is_empty()
        && !launch.get_or("mainClass", "").is_empty()
        && home.join("jvmargs.txt").is_file()
        && root.join(format!("assets/indexes/{index}.json")).is_file()
        && home.join("installed.json").is_file()
}

#[cfg(test)]
mod tests {
    #[test]
    fn ornithe_files_have_a_second_source() {
        let order = super::repos_for("net/ornithemc/log4j-patch/1.0.0/log4j-patch-1.0.0.jar");
        assert_eq!(order[0], "https://maven.ornithemc.net/releases/");
        assert_eq!(order[1], super::ORNITHE_MIRROR);
        assert!(!super::repos_for("org/ow2/asm/asm/9.6/asm-9.6.jar").contains(&super::ORNITHE_MIRROR));
    }

    use super::*;

    #[test]
    fn java_version_text() {
        assert_eq!(parse_java_major("openjdk version \"25.0.1\" 2025-10-21"), 25);
        assert_eq!(parse_java_major("java version \"1.8.0_401\""), 8);
        assert_eq!(parse_java_major("nothing"), -1);
    }

    #[test]
    fn a_mod_switched_off_goes_and_stays_away() {
        let d = std::env::temp_dir().join(format!("luka-modsoff-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let (mods, renderer) = (d.join("game/mods"), d.join("renderers/normal"));
        fs::create_dir_all(&mods).unwrap();
        fs::create_dir_all(&renderer).unwrap();
        let put = |n: &str| fs::write(mods.join(n), "x").unwrap();
        let files = |v: &str, off: &[&str]| -> Vec<ModFile> {
            ["cbui", "subframe", "nowplaying"].iter().map(|n| format!("{n}-ornithe-{v}.jar")).filter(|f| !switched_off(f, off))
                .map(|f| ModFile { target: mods.join(&f), file: f, url: "u".into(), mirror: String::new(), sha512: "h".into() }).collect()
        };
        // one Play: what is not listed goes, then the missing ones are fetched
        let play = |v: &str, off: &[&str]| -> Vec<String> {
            let wanted = files(v, off);
            remove_retired(&d, &mods, &renderer, &wanted).unwrap();
            remove_leftovers(&d, &mods, &wanted);
            wanted.iter().for_each(|m| put(&m.file));
            let mut now: Vec<String> = fs::read_dir(&mods).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
            now.sort();
            now
        };
        put("someones-own.jar");
        put("nowplaying-ornithe-0.9.jar"); // from an older version, not in the list of installed files
        assert_eq!(play("1.0", &[]), ["cbui-ornithe-1.0.jar", "nowplaying-ornithe-1.0.jar", "someones-own.jar", "subframe-ornithe-1.0.jar"]);
        assert_eq!(play("1.0", &["nowplaying-"]), ["cbui-ornithe-1.0.jar", "someones-own.jar", "subframe-ornithe-1.0.jar"]);
        // an update
        assert_eq!(play("1.1", &["nowplaying-"]), ["cbui-ornithe-1.1.jar", "someones-own.jar", "subframe-ornithe-1.1.jar"]);
        assert_eq!(play("1.1", &["nowplaying-", "subframe-"]), ["cbui-ornithe-1.1.jar", "someones-own.jar"]);
        // on again
        assert_eq!(play("1.1", &[]).len(), 4);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn maven_names() {
        assert_eq!(maven_path("net.fabricmc:fabric-loader:0.20.1").unwrap(), "net/fabricmc/fabric-loader/0.20.1/fabric-loader-0.20.1.jar");
        assert_eq!(library_key("org.lwjgl:lwjgl:3.3.3:natives-windows", "x"), "org.lwjgl:lwjgl:natives-windows");
        assert_eq!(twin("a.jar"), "a.jar.enc");
        assert_eq!(twin("a.jar.enc"), "a.jar");
    }
}
