//! luka's API (api.luka.wtf) for the launcher: idek and the branches, each with its access check and signed-in calls. Sign-in is the
//! game's own (cbui `LukaNet`): the API hands out a one-time server id, and the launcher proves the account with
//! Mojang's player certificate (a signature over that id made with the certificate's key) and the account's
//! Mojang-signed textures property. The Minecraft access token goes to Mojang only, never to luka's API.
//! `LUKA_API=http://127.0.0.1:PORT` points tests at a local copy (loopback addresses only); there an offline test
//! account signs in through the API's local test bypass (ALLOW_UNVERIFIED, which the API takes on localhost only).

use crate::util::{self, Res};
use base64::Engine;
use serde_json::{json, Value};

pub fn base() -> String {
    match std::env::var("LUKA_API") {
        Ok(a) if crate::dev::loopback(&a) => a.trim().trim_end_matches('/').to_string(),
        _ => crate::report::API.to_string(),
    }
}

pub fn local() -> bool {
    crate::dev::loopback(&base())
}

/// A JSON call to luka's API: (status, body). Network failures are errors; HTTP errors come back as their status.
pub fn call(method: &str, path: &str, token: Option<&str>, body: Option<&Value>) -> Res<(u16, Value)> {
    let url = format!("{}{path}", base());
    let mut r = if method == "POST" { util::client().post(&url) } else { util::client().get(&url) };
    r = r.header("Accept", "application/json").timeout(std::time::Duration::from_secs(10));
    if let Some(t) = token {
        r = r.header("Authorization", format!("Bearer {t}"));
    }
    if let Some(b) = body {
        r = r.json(b);
    }
    let res = r.send().map_err(|_| "Could not reach luka's server".to_string())?;
    let status = res.status().as_u16();
    let v: Value = res.json().unwrap_or(Value::Null);
    Ok((status, v))
}

/// The API's own words for a refused call.
pub fn error_of(v: &Value, status: u16) -> String {
    v["error"].as_str().map(str::to_string).unwrap_or_else(|| format!("luka's server answered {status}"))
}

/// Signs in to luka's API; returns the session token. Microsoft accounts only (an offline name cannot be proven),
/// except against a local test copy.
pub fn sign_in(id: &crate::game::Identity) -> Res<String> {
    let microsoft = id.user_type == "msa";
    if !microsoft && !local() {
        return Err("This needs a Microsoft account".into());
    }
    let dashed = dashed(&id.uuid);
    let (s, start) = call("POST", "/v1/session/start", None, Some(&json!({ "uuid": dashed, "name": id.name })))?;
    if s != 200 {
        return Err(error_of(&start, s));
    }
    let server_id = start["serverId"].as_str().unwrap_or_default().to_string();
    let mut body = json!({ "uuid": dashed, "name": id.name, "version": format!("launcher {}", env!("CARGO_PKG_VERSION")) });
    if microsoft {
        body["serverId"] = server_id.clone().into();
        body["proof"] = proof(&id.access_token, &id.uuid, &server_id)?;
    } // local test copy with an offline account: no server id, the API's test bypass
    let (s, v) = call("POST", "/v1/session", None, Some(&body))?;
    if s != 200 {
        return Err(error_of(&v, s));
    }
    v["token"].as_str().map(str::to_string).ok_or_else(|| "luka's server gave no session".to_string())
}

pub fn dashed(uuid: &str) -> String {
    let h: String = uuid.chars().filter(|c| *c != '-').collect::<String>().to_lowercase();
    if h.len() != 32 {
        return uuid.to_string();
    }
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

fn pem_body(text: &str) -> String {
    text.lines().filter(|l| !l.starts_with("-----")).collect::<String>().split_whitespace().collect()
}

/// The proof luka's API checks with Mojang's published keys (same fields as the game sends).
fn proof(access_token: &str, uuid: &str, server_id: &str) -> Res<Value> {
    use rsa::pkcs1v15::SigningKey;
    use rsa::pkcs8::DecodePrivateKey;
    use rsa::signature::{SignatureEncoding, Signer};
    let b64 = base64::engine::general_purpose::STANDARD;
    let cert: Value = util::client()
        .post("https://api.minecraftservices.com/player/certificates")
        .header("Authorization", format!("Bearer {access_token}"))
        .header("Accept", "application/json")
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .and_then(|r| r.error_for_status())
        .and_then(|r| r.json())
        .map_err(|e| format!("Minecraft did not hand out the account's certificate ({})", e.status().map(|s| s.as_u16().to_string()).unwrap_or_else(|| "no answer".into())))?;
    let private = b64.decode(pem_body(cert["keyPair"]["privateKey"].as_str().unwrap_or_default())).map_err(|_| "Bad certificate from Minecraft")?;
    let key = rsa::RsaPrivateKey::from_pkcs8_der(&private)
        .or_else(|_| <rsa::RsaPrivateKey as rsa::pkcs1::DecodeRsaPrivateKey>::from_pkcs1_der(&private))
        .map_err(|_| "Bad certificate key from Minecraft")?;
    let signature = SigningKey::<sha2::Sha256>::new(key).sign(server_id.as_bytes()).to_vec();
    let expires = chrono::DateTime::parse_from_rfc3339(cert["expiresAt"].as_str().unwrap_or_default())
        .map_err(|_| "Bad certificate date from Minecraft")?
        .timestamp_millis();
    let undashed: String = uuid.chars().filter(|c| *c != '-').collect();
    let profile: Value = util::client()
        .get(format!("https://sessionserver.mojang.com/session/minecraft/profile/{undashed}?unsigned=false"))
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .and_then(|r| r.error_for_status())
        .and_then(|r| r.json())
        .map_err(|_| "Minecraft's profile service did not answer")?;
    let textures = util::arr(&profile["properties"])
        .into_iter()
        .find(|p| p["name"] == "textures" && p["signature"].is_string())
        .ok_or("The account's profile has no signed textures")?;
    Ok(json!({
        "publicKey": pem_body(cert["keyPair"]["publicKey"].as_str().unwrap_or_default()),
        "expiresAt": expires,
        "keySignature": cert["publicKeySignatureV2"],
        "challengeSignature": b64.encode(signature),
        "textures": { "value": textures["value"], "signature": textures["signature"] },
    }))
}

#[cfg(test)]
mod tests {
    #[test]
    fn dashes_and_pem() {
        assert_eq!(super::dashed("21CE71BB52C6399280FEB94AE2D51C4E"), "21ce71bb-52c6-3992-80fe-b94ae2d51c4e");
        assert_eq!(super::pem_body("-----BEGIN RSA PUBLIC KEY-----\nAB C\nD=\n-----END RSA PUBLIC KEY-----\n"), "ABCD=");
    }
}
