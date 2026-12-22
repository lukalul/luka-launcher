//! Microsoft sign-in for Minecraft (ported from MicrosoftAuth.java): the device-code flow (the player enters a short
//! code at microsoft.com/link), then Xbox Live, XSTS and the Minecraft services. The app id is `msClientId` from
//! launcher.properties (default: the client id open-source launchers use, which only works through login.live.com).
//! Tokens are never logged; the log gets step names and Microsoft's error codes only.

use crate::util::{self, Res};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const TENANT: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/";
const SCOPE: &str = "XboxLive.signin offline_access";
const LIVE: &str = "https://login.live.com/";
const LIVE_SCOPE: &str = "service::user.auth.xboxlive.com::MBI_SSL";
/// How long the device-code poll keeps waiting through invalid_grant answers (see `sign_in`).
const INVALID_GRANT_LIMIT: Duration = Duration::from_secs(180);
/// Where Microsoft's sign-in page sends the launcher's window when it is done (see `Auth::authorize_url`).
pub const DESKTOP_REDIRECT: &str = "https://login.live.com/oauth20_desktop.srf";

fn form_escape(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn form_unescape(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                match std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()).ok_or(()) {
                    Ok(v) => {
                        out.push(v);
                        i += 2;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub struct Session {
    pub name: String,
    pub uuid: String,
    pub access_token: String,
    pub refresh_token: String,
}

pub struct Auth {
    client_id: String,
    live: bool,
}

/// `post_form_raw` with its errors in plain words.
fn post_form(url: &str, form: &[(&str, &str)]) -> Res<Value> {
    post_form_raw(url, form).map_err(|e| {
        util::log(&format!("sign-in Microsoft FAILED: {e}"));
        if no_answer(&e) { try_later("Microsoft's sign-in service", &e) } else { e }
    })
}

fn post_form_raw(url: &str, form: &[(&str, &str)]) -> Res<Value> {
    let mut last = String::new();
    for attempt in 0..3u64 {
        match util::client().post(url).header("Accept", "application/json").timeout(Duration::from_secs(30)).form(form).send() {
            Ok(r) => {
                let code = r.status().as_u16();
                let text = r.text().unwrap_or_default();
                let body: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
                // pending/slow_down answers come with 400 and are part of the flow
                if code >= 400 && body["error"].as_str().is_none() {
                    return Err(format!("HTTP {code} from {url}"));
                }
                return Ok(body);
            }
            Err(e) => last = e.to_string(),
        }
        std::thread::sleep(Duration::from_millis(700 * (attempt + 1)));
    }
    Err(last)
}

fn post_json(url: &str, body: &Value) -> Res<Value> {
    let mut req = util::client().post(url).header("Accept", "application/json").timeout(Duration::from_secs(30)).json(body);
    if url.contains("xboxlive.com") {
        req = req.header("x-xbl-contract-version", "1");
    }
    let r = req.send().map_err(|e| e.to_string())?;
    let code = r.status().as_u16();
    let text = r.text().unwrap_or_default();
    if code >= 400 {
        return Err(format!("HTTP {code}: {}", crate::scrub::clean(&text)));
    }
    serde_json::from_str(&text).map_err(|_| format!("Unreadable answer from {url}"))
}

fn get_bearer(url: &str, token: &str) -> Res<Value> {
    let r = util::client().get(url).bearer_auth(token).header("Accept", "application/json").timeout(Duration::from_secs(30)).send().map_err(|e| e.to_string())?;
    let code = r.status().as_u16();
    let text = r.text().unwrap_or_default();
    if code >= 400 {
        return Err(format!("HTTP {code}: {}", crate::scrub::clean(&text)));
    }
    serde_json::from_str(&text).map_err(|_| format!("Unreadable answer from {url}"))
}

const PROFILE_STEP: &str = "Minecraft profile";

/// Xbox's error codes, in plain words (Prism's wording).
fn xerr_message(body: &str) -> Option<String> {
    let at = body.find("\"XErr\"")?;
    let digits: String = body[at + 6..].chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit()).collect();
    let code: i64 = digits.parse().ok()?;
    Some(match code - 2148916000 {
        233 => format!("This Microsoft account has no Xbox profile. Buy Minecraft Java Edition on minecraft.net first (Xbox error {code})."),
        235 => format!("Xbox Live is not available in this account's country (Xbox error {code})."),
        238 => format!("This is an underage account that is not in a Microsoft family yet (Xbox error {code})."),
        236 => format!("Proof of age is required on this Microsoft account (Xbox error {code})."),
        237 => format!("This account has reached its playtime limit (Xbox error {code})."),
        227 => format!("Xbox banned this account (Xbox error {code})."),
        229 => format!("A guardian has to allow online play on this account (Xbox error {code})."),
        234 => format!("The Xbox terms of service have not been accepted on this account (Xbox error {code})."),
        _ => format!("Xbox refused the sign-in (Xbox error {code})."),
    })
}

/// Whether a failed call says nothing about the account: no answer, an unreadable one, or the service busy or down.
fn no_answer(error: &str) -> bool {
    match error.strip_prefix("HTTP ") {
        Some(rest) => {
            let code: u16 = rest.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap_or(0);
            code >= 500 || code == 408 || code == 429
        }
        None => true,
    }
}

fn try_later(service: &str, error: &str) -> String {
    let why = if error.starts_with("HTTP ") { error.chars().take(8).collect() } else { "no answer".to_string() };
    format!("{service} is not working right now ({why}). This is not a problem with your account: try again in a few minutes.")
}

/// Why the profile could not be read. Only "not found" means the account has no Minecraft.
fn profile_error(error: &str) -> String {
    if no_answer(error) {
        try_later("Minecraft's sign-in service", error)
    } else if error.starts_with("HTTP 404") {
        NOT_OWNED.into()
    } else {
        format!("Minecraft did not give this account's profile ({}). Sign in again under Accounts.", error.chars().take(8).collect::<String>())
    }
}

const NOT_OWNED: &str = "This account does not own Minecraft Java Edition";

/// OAuth error codes that mean Microsoft's side is down, not that the login was refused.
fn microsoft_busy(answer: &Value) -> bool {
    matches!(answer["error"].as_str(), Some("temporarily_unavailable" | "server_error"))
}

fn step<T>(name: &str, call: impl FnOnce() -> Res<T>) -> Res<T> {
    match call() {
        Ok(v) => {
            util::log(&format!("sign-in {name}: ok"));
            Ok(v)
        }
        Err(e) => {
            util::log(&format!("sign-in {name} FAILED: {e}"));
            Err(step_error(name, &e))
        }
    }
}

/// A failed step in plain words.
fn step_error(name: &str, e: &str) -> String {
    if let Some(x) = xerr_message(e) {
        return x;
    }
    if name == PROFILE_STEP {
        return profile_error(e);
    }
    if no_answer(e) {
        return try_later(if name.starts_with("Xbox") { "Xbox Live" } else { "Minecraft's sign-in service" }, e);
    }
    if name.starts_with("Minecraft sign-in") && (e.contains("INVALID_REGISTRATION") || e.contains("HTTP 403")) {
        return format!(
            "Minecraft refused this app ID: Mojang has to approve an Azure app before it can sign in to Minecraft \
             (request it at aka.ms/mce-reviewappid). {e}"
        );
    }
    format!("{name} failed: {e}")
}

impl Auth {
    pub fn new(client_id: String, live: bool) -> Auth {
        Auth { client_id, live }
    }

    fn token_url(&self) -> String {
        if self.live { format!("{LIVE}oauth20_token.srf") } else { format!("{TENANT}token") }
    }

    fn scope(&self) -> &'static str {
        if self.live { LIVE_SCOPE } else { SCOPE }
    }

    /// Shows the code through `prompt(code, url)` and waits until it was entered (or `cancelled`).
    pub fn sign_in(&self, prompt: impl Fn(&str, &str), status: &dyn Fn(&str), cancelled: &AtomicBool) -> Res<Session> {
        if self.client_id.trim().is_empty() {
            return Err("Microsoft sign-in is not set up in this launcher. You can still play with a name.".into());
        }
        let start_url = if self.live { format!("{LIVE}oauth20_connect.srf") } else { format!("{TENANT}devicecode") };
        let mut form = vec![("client_id", self.client_id.as_str()), ("scope", self.scope())];
        if self.live {
            form.push(("response_type", "device_code"));
        }
        let start = post_form(&start_url, &form)?;
        let (Some(device), Some(user_code)) = (start["device_code"].as_str(), start["user_code"].as_str()) else {
            return Err(format!("Microsoft did not give a sign-in code ({})", util::s(&start["error"])));
        };
        let url = start["verification_uri"].as_str().unwrap_or("https://www.microsoft.com/link");
        let interval = start["interval"].as_u64().unwrap_or(5).max(2);
        let expires = start["expires_in"].as_u64().unwrap_or(900);
        util::log("sign-in: device code issued, waiting for the player to enter it");
        prompt(user_code, url);
        let deadline = Instant::now() + Duration::from_secs(expires);
        let token_url = self.token_url();
        // On Windows and Linux, "Sign-in failed: invalid_grant" came right after pressing Yes on Microsoft's
        // page: while a new player is still on the "Let this app access your info?" page, login.live.com answers the poll
        // with invalid_grant ("user interaction is required ... grant the client application access") instead of
        // authorization_pending. Accounts that allowed the app before never see that page, so it worked for them. The poll
        // now keeps waiting through it; only an invalid_grant that lasts INVALID_GRANT_LIMIT is a real refusal.
        let mut refused_since: Option<Instant> = None;
        while Instant::now() < deadline {
            for _ in 0..interval * 10 {
                if cancelled.load(Ordering::SeqCst) {
                    return Err("Sign-in cancelled".into());
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            let answer = post_form(&token_url, &[
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ("client_id", self.client_id.as_str()),
                ("device_code", device),
            ])?;
            if let Some(access) = answer["access_token"].as_str() {
                return self.finish(access, answer["refresh_token"].as_str().unwrap_or(""), status);
            }
            let error = util::s(&answer["error"]);
            if error == "invalid_grant" {
                let since = *refused_since.get_or_insert_with(|| {
                    util::log("sign-in token poll: invalid_grant (the player is still on Microsoft's page), waiting");
                    status("Finish on Microsoft's page: press Yes to let luka sign in");
                    Instant::now()
                });
                if since.elapsed() < INVALID_GRANT_LIMIT {
                    continue;
                }
                util::log("sign-in token poll: invalid_grant did not clear");
                return Err("Microsoft did not let luka sign in. Open account.microsoft.com in your browser, finish any \
                            security check it asks for, then sign in again."
                    .into());
            }
            refused_since = None;
            if !error.is_empty() && error != "authorization_pending" && error != "slow_down" {
                util::log(&format!("sign-in token poll error: {error}"));
                return Err(match error.as_str() {
                    "expired_token" => "The code expired. Start the sign-in again.".into(),
                    "authorization_declined" => "The sign-in was declined on Microsoft's page.".into(),
                    _ => format!("Sign-in failed: {error}"),
                });
            }
        }
        Err("The code expired. Start the sign-in again.".into())
    }

    /// True when `sign_in_window` can be used (only the login.live.com app has the desktop redirect page).
    pub fn has_window_flow(&self) -> bool {
        self.live && !self.client_id.trim().is_empty()
    }

    /// Microsoft's own sign-in page for the launcher's window (signing in through microsoft.com/link could say
    /// "signed in" and still change nothing). The code page at microsoft.com/link
    /// says "signed in" without ever showing the "Let this app access your info?" page, so an account that never allowed
    /// this app keeps getting invalid_grant ("user interaction is required ... grant the client application access").
    /// This page asks for that permission like the official launcher's sign-in window does, then sends the window to
    /// `DESKTOP_REDIRECT` with `?code=` (or `?error=`).
    pub fn authorize_url(&self) -> String {
        let scope = std::env::var("LUKA_MS_TEST_SCOPE").unwrap_or_else(|_| self.scope().to_string());
        format!(
            "{LIVE}oauth20_authorize.srf?client_id={}&response_type=code&scope={}&redirect_uri={}&prompt=select_account",
            form_escape(&self.client_id),
            form_escape(&scope),
            form_escape(DESKTOP_REDIRECT)
        )
    }

    /// Finishes the window sign-in with the address the window was sent to (`DESKTOP_REDIRECT?code=...`).
    pub fn sign_in_redirect(&self, redirect: &str, status: &dyn Fn(&str)) -> Res<Session> {
        let query = redirect.split_once('?').map(|(_, q)| q.split('#').next().unwrap_or("")).unwrap_or("");
        let param = |name: &str| {
            query.split('&').find_map(|pair| {
                let (k, v) = pair.split_once('=')?;
                (k == name).then(|| form_unescape(v))
            })
        };
        if let Some(code) = param("code").filter(|c| !c.is_empty()) {
            status("Signing in to Microsoft");
            let answer = post_form(&self.token_url(), &[
                ("client_id", self.client_id.as_str()),
                ("code", code.as_str()),
                ("grant_type", "authorization_code"),
                ("redirect_uri", DESKTOP_REDIRECT),
                ("scope", self.scope()),
            ])?;
            let Some(access) = answer["access_token"].as_str() else {
                util::log(&format!("sign-in window: code exchange refused ({})", util::s(&answer["error"])));
                return Err(format!("Microsoft refused the sign-in ({}). Try again.", util::s(&answer["error"])));
            };
            return self.finish(access, answer["refresh_token"].as_str().unwrap_or(""), status);
        }
        let error = param("error").unwrap_or_default();
        util::log(&format!("sign-in window: Microsoft answered {error}"));
        Err(match error.as_str() {
            "access_denied" => "You pressed No on Microsoft's page, so luka can't sign in. Try again and press Yes.".into(),
            "" => "Microsoft's page closed without signing in. Try again.".into(),
            _ => format!("Microsoft could not sign you in ({error}): {}", param("error_description").unwrap_or_default()),
        })
    }

    /// Signs in again silently with a stored refresh token.
    pub fn refresh(&self, refresh: &str, status: &dyn Fn(&str)) -> Res<Session> {
        let answer = post_form(&self.token_url(), &[
            ("client_id", self.client_id.as_str()),
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh),
            ("scope", self.scope()),
        ])?;
        let Some(access) = answer["access_token"].as_str() else {
            util::log(&format!("sign-in with the saved login: {}", util::s(&answer["error"])));
            if microsoft_busy(&answer) {
                return Err(try_later("Microsoft's sign-in service", ""));
            }
            return Err("Microsoft refused the saved login. Sign in again under Accounts.".into());
        };
        let next = answer["refresh_token"].as_str().filter(|t| !t.is_empty()).unwrap_or(refresh);
        self.finish(access, next, status)
    }

    fn finish(&self, ms_access: &str, refresh: &str, status: &dyn Fn(&str)) -> Res<Session> {
        status("Signing in to Xbox Live");
        let ticket = format!("{}{ms_access}", if self.live { "t=" } else { "d=" });
        let xbl = step("Xbox Live", || {
            post_json(
                "https://user.auth.xboxlive.com/user/authenticate",
                &json!({"Properties": {"AuthMethod": "RPS", "SiteName": "user.auth.xboxlive.com", "RpsTicket": ticket},
                        "RelyingParty": "http://auth.xboxlive.com", "TokenType": "JWT"}),
            )
        })?;
        let xbl_token = util::s(&xbl["Token"]);
        let uhs = util::s(&xbl["DisplayClaims"]["xui"][0]["uhs"]);
        status("Getting the Minecraft ticket");
        let xsts = step("Xbox security token", || {
            post_json(
                "https://xsts.auth.xboxlive.com/xsts/authorize",
                &json!({"Properties": {"SandboxId": "RETAIL", "UserTokens": [xbl_token]},
                        "RelyingParty": "rp://api.minecraftservices.com/", "TokenType": "JWT"}),
            )
        })?;
        let xsts_token = util::s(&xsts["Token"]);
        if xsts_token.is_empty() {
            return Err("Xbox did not give a security token".into());
        }
        status("Signing in to Minecraft");
        let xtoken = format!("XBL3.0 x={uhs};{xsts_token}");
        let login = step("Minecraft sign-in", || {
            post_json("https://api.minecraftservices.com/launcher/login", &json!({"xtoken": xtoken, "platform": "PC_LAUNCHER"}))
        })
        .or_else(|_| {
            step("Minecraft sign-in (login_with_xbox)", || {
                post_json("https://api.minecraftservices.com/authentication/login_with_xbox", &json!({"identityToken": xtoken}))
            })
        })?;
        let mc = util::s(&login["access_token"]);
        if mc.is_empty() {
            return Err("Minecraft sign-in failed".into());
        }
        let profile = step(PROFILE_STEP, || get_bearer("https://api.minecraftservices.com/minecraft/profile", &mc))?;
        let (uuid, name) = (util::s(&profile["id"]), util::s(&profile["name"]));
        if uuid.is_empty() || name.is_empty() {
            return Err(NOT_OWNED.into());
        }
        util::log(&format!("Signed in as {name}"));
        Ok(Session { name, uuid, access_token: mc, refresh_token: refresh.to_string() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn only_not_found_means_no_minecraft() {
        assert_eq!(profile_error("HTTP 404: {\"error\":\"NOT_FOUND\"}"), NOT_OWNED);
        for e in ["error sending request for url (https://api.minecraftservices.com/)", "HTTP 500: ", "HTTP 503: <html>", "HTTP 429: ", "Unreadable answer from x"] {
            let text = profile_error(e);
            assert!(!text.contains("own Minecraft") && text.contains("try again in a few minutes"), "{e}: {text}");
        }
        assert!(profile_error("HTTP 401: ").contains("Sign in again"));
        assert!(profile_error("HTTP 503: x").contains("(HTTP 503)"));
    }

    #[test]
    fn outages_are_named_and_refusals_kept() {
        assert!(step_error("Xbox Live", "operation timed out").starts_with("Xbox Live is not working right now (no answer)"));
        assert!(step_error("Xbox security token", "HTTP 502: ").starts_with("Xbox Live is not working right now (HTTP 502)"));
        assert!(step_error("Minecraft sign-in", "HTTP 503: ").starts_with("Minecraft's sign-in service is not working"));
        assert!(step_error("Xbox security token", "HTTP 401: {\"XErr\":2148916238}").contains("underage"));
        assert!(step_error("Minecraft sign-in", "HTTP 403: ").contains("refused this app ID"));
        assert!(step_error("Xbox Live", "HTTP 400: ").starts_with("Xbox Live failed: HTTP 400"));
        assert!(microsoft_busy(&json!({"error": "temporarily_unavailable"})) && !microsoft_busy(&json!({"error": "invalid_grant"})));
    }
}
