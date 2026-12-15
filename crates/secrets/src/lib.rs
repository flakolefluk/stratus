//! AES-256-GCM sealing for values that leave the database, such as sensitive
//! environment variables in the `Environment` CR.
//!
//! The payload matches the framework's `laravel::crypt` AES-256-GCM format, so
//! a value sealed by the control plane opens with the same key here. The
//! control plane and operator both read `STRATUS_SECRET_KEY` (falling back to
//! `APP_KEY`); previous keys are tried on open so a rotation does not strand
//! live environments.

use std::sync::OnceLock;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde::{Deserialize, Serialize};

/// Distinguishes a sealed value from plaintext.
pub const PREFIX: &str = "enc:v1:";

const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;

#[derive(Debug, Serialize, Deserialize)]
struct Payload {
    iv: String,
    value: String,
    #[serde(default)]
    mac: String,
    #[serde(default)]
    tag: String,
}

/// Seal with the process key. Returns plaintext when no key is configured.
pub fn seal(plaintext: &str) -> String {
    match keys().first() {
        Some(key) => seal_with(key, plaintext),
        None => plaintext.to_string(),
    }
}

/// Open a sealed value, trying the current key then previous keys. Plaintext
/// passes through unchanged; a sealed value with no working key returns `None`.
pub fn open(value: &str) -> Option<String> {
    let Some(payload) = value.strip_prefix(PREFIX) else {
        return Some(value.to_string());
    };
    for key in keys() {
        if let Some(plaintext) = open_with(&key, payload) {
            return Some(plaintext);
        }
    }
    None
}

/// Bring a value up to the current key: plaintext is sealed, a value sealed
/// with a previous key is re-sealed, and a value already sealed with the
/// current key is returned unchanged (re-sealing it would churn every
/// reconcile). `None` means a sealed value that no configured key opens.
pub fn reseal(value: &str) -> Option<String> {
    let Some(payload) = value.strip_prefix(PREFIX) else {
        return Some(seal(value));
    };

    let keys = keys();
    let Some((current, previous)) = keys.split_first() else {
        return Some(value.to_string());
    };

    if open_with(current, payload).is_some() {
        return Some(value.to_string());
    }

    previous
        .iter()
        .find_map(|key| open_with(key, payload))
        .map(|plaintext| seal_with(current, &plaintext))
}

/// Seal with an explicit key, for tests and callers that manage keys.
pub fn seal_with(key: &[u8; 32], plaintext: &str) -> String {
    let cipher = Aes256Gcm::new_from_slice(key).expect("a 32-byte key fits AES-256-GCM");
    let mut nonce = [0u8; NONCE_LEN];
    getrandom::getrandom(&mut nonce).expect("the operating system provides random bytes");

    let mut sealed = cipher
        .encrypt(&Nonce::from(nonce), plaintext.as_bytes())
        .expect("AES-256-GCM encryption cannot fail for a valid key");
    let tag = sealed.split_off(sealed.len() - TAG_LEN);
    let payload = Payload {
        iv: BASE64.encode(nonce),
        value: BASE64.encode(sealed),
        mac: String::new(),
        tag: BASE64.encode(tag),
    };
    let json = serde_json::to_vec(&payload).expect("a payload of strings serializes");
    format!("{PREFIX}{}", BASE64.encode(json))
}

/// Open a payload body (without the prefix) with one key.
pub fn open_with(key: &[u8; 32], payload: &str) -> Option<String> {
    let json = BASE64.decode(payload.trim()).ok()?;
    let payload: Payload = serde_json::from_slice(&json).ok()?;
    if !payload.mac.is_empty() {
        return None;
    }

    let iv = BASE64.decode(&payload.iv).ok()?;
    let ciphertext = BASE64.decode(&payload.value).ok()?;
    let tag = BASE64.decode(&payload.tag).ok()?;
    if iv.len() != NONCE_LEN || tag.len() != TAG_LEN {
        return None;
    }
    let nonce: [u8; NONCE_LEN] = iv.try_into().ok()?;

    let cipher = Aes256Gcm::new_from_slice(key).ok()?;
    let mut sealed = ciphertext;
    sealed.extend_from_slice(&tag);
    let plaintext = cipher.decrypt(&Nonce::from(nonce), sealed.as_slice()).ok()?;
    String::from_utf8(plaintext).ok()
}

/// Key material resolved once at boot. When a `vault:v1:` ciphertext is
/// configured, [`initialize`] unwraps it through Vault Transit and stores the
/// plaintext here so `seal`/`open` stay synchronous.
static RESOLVED: OnceLock<Vec<String>> = OnceLock::new();

/// Resolve every configured key, unwrapping Vault Transit ciphertexts. Call
/// once before serving; without this, only the environment value is used and a
/// `vault:v1:` material fails to parse.
///
/// The context is a Vault server with a transit key: set `STRATUS_KMS_URL` (or
/// `VAULT_ADDR`), `STRATUS_KMS_TOKEN` (or `VAULT_TOKEN`), and
/// `STRATUS_KMS_TRANSIT_KEY` (or `VAULT_TRANSIT_KEY`). The key file or
/// `STRATUS_SECRET_KEY` then holds the ciphertext instead of the key.
pub async fn initialize() -> Result<(), String> {
    let raw = read_materials();
    let mut resolved = Vec::with_capacity(raw.len());
    for material in raw {
        resolved.push(unwrap(&material).await?);
    }
    let _ = RESOLVED.set(resolved);
    Ok(())
}

fn env_first(names: &[&str]) -> Option<String> {
    names
        .iter()
        .find_map(|name| std::env::var(name).ok())
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// Replace a `vault:v1:` ciphertext with the plaintext key material.
async fn unwrap(material: &str) -> Result<String, String> {
    let material = material.trim();
    if !material.starts_with("vault:v1:") {
        return Ok(material.to_string());
    }
    let base = env_first(&["STRATUS_KMS_URL", "VAULT_ADDR"])
        .ok_or("a Vault Transit key is configured but STRATUS_KMS_URL/VAULT_ADDR is missing")?;
    let token = env_first(&["STRATUS_KMS_TOKEN", "VAULT_TOKEN"])
        .ok_or("a Vault Transit key is configured but STRATUS_KMS_TOKEN/VAULT_TOKEN is missing")?;
    let transit = env_first(&[
        "STRATUS_KMS_TRANSIT_KEY",
        "VAULT_TRANSIT_KEY",
        "STRATUS_SECRET_KEY_KMS_KEY",
    ])
    .ok_or("a Vault Transit key is configured but STRATUS_KMS_TRANSIT_KEY is missing")?;

    let endpoint = format!(
        "{}/v1/transit/decrypt/{}",
        base.trim_end_matches('/'),
        transit.trim_matches('/')
    );
    let response = reqwest::Client::new()
        .post(&endpoint)
        .header("X-Vault-Token", token)
        .json(&serde_json::json!({ "ciphertext": material }))
        .send()
        .await
        .map_err(|error| format!("Vault Transit decrypt request failed: {error}"))?;
    if !response.status().is_success() {
        return Err(format!("Vault Transit decrypt returned HTTP {}", response.status()));
    }
    let body: serde_json::Value = response
        .json()
        .await
        .map_err(|error| format!("Vault Transit decrypt response was not JSON: {error}"))?;
    decode_plaintext(&body)
}

/// Turn Vault's `data.plaintext` (base64 of the key material) back into the
/// syntax [`parse_key`] reads.
fn decode_plaintext(body: &serde_json::Value) -> Result<String, String> {
    let plaintext = body
        .pointer("/data/plaintext")
        .and_then(serde_json::Value::as_str)
        .ok_or("Vault Transit decrypt response has no data.plaintext")?;
    let bytes = BASE64
        .decode(plaintext.trim())
        .map_err(|error| format!("Vault Transit plaintext was not base64: {error}"))?;

    Ok(match String::from_utf8(bytes.clone()) {
        Ok(text) if !text.chars().any(char::is_control) && parse_key(text.trim()).is_some() => text.trim().to_string(),
        _ if bytes.len() == 32 => format!("base64:{}", BASE64.encode(&bytes)),
        _ => return Err("Vault Transit plaintext is not a 32-byte key".to_string()),
    })
}

fn keys() -> Vec<[u8; 32]> {
    key_materials()
        .iter()
        .filter_map(|material| parse_key(material))
        .collect()
}

/// Configured key materials in priority order: the current key (mounted file,
/// then `STRATUS_SECRET_KEY`, then `APP_KEY`), retired keys from
/// `STRATUS_SECRET_KEY_PREVIOUS_FILE`/`STRATUS_SECRET_KEY_PREVIOUS`/
/// `APP_PREVIOUS_KEYS`, and finally `APP_KEY` so snapshots sealed before a
/// dedicated key still open. Vault Transit ciphertexts are unwrapped when
/// [`initialize`] has run.
pub fn key_materials() -> Vec<String> {
    if let Some(resolved) = RESOLVED.get() {
        return resolved.clone();
    }
    read_materials()
}

fn read_materials() -> Vec<String> {
    let mut materials: Vec<String> = Vec::new();
    // A mounted file is authoritative so a KMS/CSI sidecar can rotate the key
    // without rewriting the pod environment. `STRATUS_SECRET_KEY_FILE` wins
    // over the env value.
    if let Some(primary) = key_file("STRATUS_SECRET_KEY_FILE") {
        materials.push(primary);
    } else if let Some(primary) = std::env::var("STRATUS_SECRET_KEY")
        .ok()
        .filter(|key| !key.trim().is_empty())
    {
        materials.push(primary);
    } else if let Some(app_key) = std::env::var("APP_KEY").ok().filter(|key| !key.trim().is_empty()) {
        materials.push(app_key);
    }
    if let Some(previous) = key_file("STRATUS_SECRET_KEY_PREVIOUS_FILE") {
        materials.extend(
            previous
                .split([',', '\n'])
                .map(str::trim)
                .filter(|key| !key.is_empty())
                .map(ToString::to_string),
        );
    }
    for variable in ["STRATUS_SECRET_KEY_PREVIOUS", "APP_PREVIOUS_KEYS"] {
        if let Ok(previous) = std::env::var(variable) {
            materials.extend(
                previous
                    .split(',')
                    .map(str::trim)
                    .filter(|key| !key.is_empty())
                    .map(ToString::to_string),
            );
        }
    }
    // A dedicated key may have replaced APP_KEY after values were sealed.
    if let Ok(app_key) = std::env::var("APP_KEY") {
        materials.push(app_key);
    }

    materials
}

/// Read a key (or comma/newline-separated keys) from a file path in `variable`.
fn key_file(variable: &str) -> Option<String> {
    let path = std::env::var(variable).ok()?;
    let path = path.trim();
    if path.is_empty() {
        return None;
    }
    std::fs::read_to_string(path)
        .ok()
        .map(|contents| contents.trim().to_string())
        .filter(|contents| !contents.is_empty())
}

fn parse_key(material: &str) -> Option<[u8; 32]> {
    let material = material.trim();
    let bytes = if let Some(encoded) = material.strip_prefix("base64:") {
        BASE64.decode(encoded).ok()?
    } else if material.len() == 64 && material.chars().all(|c| c.is_ascii_hexdigit()) {
        (0..32)
            .map(|index| u8::from_str_radix(&material[index * 2..index * 2 + 2], 16).ok())
            .collect::<Option<Vec<u8>>>()?
    } else {
        material.as_bytes().to_vec()
    };

    bytes.try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: [u8; 32] = [7; 32];

    #[test]
    fn sealed_values_round_trip() {
        let sealed = seal_with(&KEY, "super-secret");

        assert!(sealed.starts_with(PREFIX));
        assert_eq!(
            open_with(&KEY, sealed.strip_prefix(PREFIX).unwrap()),
            Some("super-secret".to_string())
        );
    }

    #[test]
    fn plaintext_passes_through() {
        assert_eq!(open("ordinary-value"), Some("ordinary-value".to_string()));
    }

    #[test]
    fn wrong_keys_fail_closed() {
        let sealed = seal_with(&KEY, "super-secret");
        let body = sealed.strip_prefix(PREFIX).unwrap();

        assert_eq!(open_with(&[8; 32], body), None);
    }

    #[test]
    fn tampering_fails_closed() {
        let sealed = seal_with(&KEY, "super-secret");
        let body = sealed.strip_prefix(PREFIX).unwrap();
        let mut tampered = body.to_string();
        let last = tampered.pop().unwrap();
        tampered.push(if last == 'A' { 'B' } else { 'A' });

        assert_eq!(open_with(&KEY, &tampered), None);
    }

    #[test]
    fn keys_accept_base64_and_hex() {
        assert_eq!(
            parse_key("base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="),
            Some([0; 32])
        );
        assert_eq!(parse_key(&"0".repeat(64)), Some([0; 32]));
        assert_eq!(parse_key("short"), None);
    }

    #[test]
    fn decodes_vault_plaintext_into_key_material() {
        let body = serde_json::json!({
            "data": { "plaintext": BASE64.encode("base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=") }
        });
        assert_eq!(
            decode_plaintext(&body),
            Ok("base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".to_string())
        );

        let raw = serde_json::json!({ "data": { "plaintext": BASE64.encode([0u8; 32]) } });
        assert_eq!(
            decode_plaintext(&raw),
            Ok("base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".to_string())
        );

        let short = serde_json::json!({ "data": { "plaintext": BASE64.encode("short") } });
        assert!(decode_plaintext(&short).is_err());
        assert!(decode_plaintext(&serde_json::json!({})).is_err());
    }

    #[tokio::test]
    async fn unwrapped_material_passes_through() {
        assert_eq!(unwrap("base64:abc").await, Ok("base64:abc".to_string()));
    }

    #[tokio::test]
    async fn wrapped_material_requires_kms_configuration() {
        unsafe {
            std::env::remove_var("STRATUS_KMS_URL");
            std::env::remove_var("VAULT_ADDR");
        }
        let error = unwrap("vault:v1:abcdef").await.unwrap_err();
        assert!(error.contains("STRATUS_KMS_URL"), "{error}");
    }

    #[test]
    fn reads_keys_from_a_mounted_file() {
        let path = std::env::temp_dir().join("stratus-secrets-key-file-test");
        std::fs::write(&path, " base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=\n").unwrap();

        unsafe {
            std::env::set_var("STRATUS_TEST_KEY_FILE", &path);
        }
        assert_eq!(
            key_file("STRATUS_TEST_KEY_FILE"),
            Some("base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".to_string())
        );

        std::fs::remove_file(&path).unwrap();
        unsafe {
            std::env::remove_var("STRATUS_TEST_KEY_FILE");
        }
        assert_eq!(key_file("STRATUS_TEST_KEY_FILE"), None);
    }

    #[test]
    fn reseal_moves_previous_key_values_forward() {
        unsafe {
            std::env::set_var("STRATUS_SECRET_KEY", format!("base64:{}", BASE64.encode([1u8; 32])));
            std::env::set_var(
                "STRATUS_SECRET_KEY_PREVIOUS",
                format!("base64:{}", BASE64.encode([7u8; 32])),
            );
        }

        let old = seal_with(&[7; 32], "secret");
        let resealed = reseal(&old).expect("the previous key opens the value");
        assert!(resealed.starts_with(PREFIX));
        assert_ne!(resealed, old);
        assert_eq!(open(&resealed), Some("secret".to_string()));

        // A value already on the current key is left exactly as it is.
        assert_eq!(reseal(&resealed), Some(resealed.clone()));

        // Plaintext sensitive values are sealed by the pass.
        let fresh = reseal("plain").expect("plaintext seals");
        assert!(fresh.starts_with(PREFIX));
        assert_eq!(open(&fresh), Some("plain".to_string()));

        // A value no configured key opens is reported, not silently dropped.
        let foreign = seal_with(&[9; 32], "secret");
        assert_eq!(reseal(&foreign), None);
    }
}
