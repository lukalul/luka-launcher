//! Release switches and the test switches for scripted runs on a developer's PC (the counterpart of the Java launcher's
//! `GameVersion.OFFER_1_21_11` and `Dev.java`). Players never set the environment variables below; a test update list
//! signed with a test key is only taken from this PC (loopback address), never from the internet.

/// Whether the launcher offers Minecraft 1.21.11 (version picker); on once luka for 1.21.11 is released. Same switch as
/// `GameVersion.OFFER_1_21_11` in the Java launcher: flip both together.
pub const OFFER_1_21_11: bool = false;

fn env_on(name: &str) -> bool {
    std::env::var(name).map(|v| matches!(v.trim(), "1" | "true" | "yes")).unwrap_or(false)
}

/// OFFER_1_21_11, or `LUKA_OFFER_1211=1` for install tests before the release (like `-Dluka.offer1211=true`).
pub fn offer_1211() -> bool {
    OFFER_1_21_11 || env_on("LUKA_OFFER_1211")
}

/// `LUKA_NEXT_SIMULATE=novulkan[,...]`: pretend this PC has no Vulkan driver (tests of the Vulkan-not-supported path).
pub fn simulate(what: &str) -> bool {
    std::env::var("LUKA_NEXT_SIMULATE").map(|v| v.split(',').any(|s| s.trim() == what)).unwrap_or(false)
}

/// True for an http(s) address on this PC (127.0.0.1, localhost, [::1]).
pub fn loopback(address: &str) -> bool {
    let a = address.trim().to_ascii_lowercase();
    let rest = a.strip_prefix("http://").or_else(|| a.strip_prefix("https://")).unwrap_or("");
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = if host.starts_with('[') { host.split(']').next().map(|h| format!("{h}]")).unwrap_or_default() } else { host.split(':').next().unwrap_or("").to_string() };
    matches!(host.as_str(), "127.0.0.1" | "localhost" | "[::1]")
}

/// `LUKA_DEV_MANIFEST_KEY=<base64 Ed25519 public key>`: an extra key a test update list may be signed with, taken only
/// while the list comes from a loopback address (like `-Dluka.devManifestKey`).
pub fn manifest_key(list_address: &str) -> Option<String> {
    if !loopback(list_address) {
        return None;
    }
    std::env::var("LUKA_DEV_MANIFEST_KEY").ok().map(|k| k.trim().to_string()).filter(|k| !k.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_only() {
        assert!(loopback("http://127.0.0.1:8123/update.json"));
        assert!(loopback("http://localhost/update.json"));
        assert!(loopback("http://[::1]:80/x"));
        assert!(!loopback("https://client.luka.wtf/update.json"));
        assert!(!loopback("http://127.0.0.1.example.com/update.json"));
        assert!(!loopback("http://localhost.example.com/"));
        assert!(!loopback("file:///C:/x/update.json"));
    }
}
