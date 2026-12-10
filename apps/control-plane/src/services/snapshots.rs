//! Encryption at rest for deployment config snapshots.
//!
//! A release snapshot carries the environment's variables, so it can contain
//! sensitive values even though the API and dashboard mask them. New snapshots
//! are sealed with `STRATUS_SECRET_KEY` (falling back to `APP_KEY`). Rows
//! written before this module existed are plaintext JSON and still load, so old
//! releases stay comparable and rollback-able.
//!
//! `STRATUS_SECRET_KEY_PREVIOUS` (or `APP_PREVIOUS_KEYS`) takes a
//! comma-separated list of retired keys; decryption tries the current key
//! first, then each previous one, then `APP_KEY` so enabling a dedicated key
//! keeps snapshots written with the old application key readable.

use laravel::crypt::{Cipher, Encrypter};
use serde_json::Value;

/// Marks a sealed snapshot so plaintext snapshots remain distinguishable.
pub const PREFIX: &str = "enc:v1:";

fn key_material() -> Option<String> {
    std::env::var("STRATUS_SECRET_KEY")
        .ok()
        .filter(|key| !key.trim().is_empty())
        .or_else(|| std::env::var("APP_KEY").ok().filter(|key| !key.trim().is_empty()))
}

fn encrypter_for(key: &str) -> Option<Encrypter> {
    Encrypter::new(key.trim(), Cipher::Aes256Gcm).ok()
}

fn encrypters() -> Vec<Encrypter> {
    let mut keys: Vec<String> = key_material().into_iter().collect();
    for variable in ["STRATUS_SECRET_KEY_PREVIOUS", "APP_PREVIOUS_KEYS"] {
        if let Ok(previous) = std::env::var(variable) {
            keys.extend(
                previous
                    .split(',')
                    .map(str::trim)
                    .filter(|key| !key.is_empty())
                    .map(ToString::to_string),
            );
        }
    }
    // A dedicated key may have replaced APP_KEY after snapshots were written.
    if let Ok(app_key) = std::env::var("APP_KEY") {
        keys.push(app_key);
    }
    keys.into_iter().filter_map(|key| encrypter_for(&key)).collect()
}

fn seal_with(encrypter: &Encrypter, plaintext: &str) -> String {
    match encrypter.encrypt_string(plaintext) {
        Ok(payload) => format!("{PREFIX}{payload}"),
        Err(error) => {
            tracing::warn!(%error, "could not encrypt deployment snapshot");
            plaintext.to_string()
        }
    }
}

fn open_with(encrypters: &[Encrypter], value: &str) -> Option<String> {
    let Some(payload) = value.strip_prefix(PREFIX) else {
        return Some(value.to_string());
    };
    for encrypter in encrypters {
        if let Ok(plaintext) = encrypter.decrypt_string(payload) {
            return Some(plaintext);
        }
    }
    tracing::warn!("could not decrypt deployment snapshot");
    None
}

/// Seal a snapshot, or leave it as-is when no key is configured.
pub fn seal(plaintext: &str) -> String {
    match encrypters().first() {
        Some(encrypter) => seal_with(encrypter, plaintext),
        None => plaintext.to_string(),
    }
}

/// Open a sealed snapshot. Plaintext snapshots pass through unchanged.
pub fn open(value: &str) -> Option<String> {
    open_with(&encrypters(), value)
}

fn open_json_with(encrypters: &[Encrypter], value: &str) -> Option<Value> {
    serde_json::from_str(&open_with(encrypters, value)?).ok()
}

/// Open a snapshot as JSON.
pub fn open_json(value: &str) -> Option<Value> {
    open_json_with(&encrypters(), value)
}

/// Bring a snapshot up to the current key without touching snapshots that
/// already decrypt with it. Plaintext snapshots are sealed. `None` means a
/// sealed snapshot no configured key opens.
pub fn reseal(value: &str) -> Option<String> {
    reseal_with(&encrypters(), value)
}

fn reseal_with(encrypters: &[Encrypter], value: &str) -> Option<String> {
    let Some(payload) = value.strip_prefix(PREFIX) else {
        return Some(
            encrypters
                .first()
                .map_or_else(|| value.to_string(), |key| seal_with(key, value)),
        );
    };

    let Some((current, previous)) = encrypters.split_first() else {
        return Some(value.to_string());
    };

    if current.decrypt_string(payload).is_ok() {
        return Some(value.to_string());
    }

    previous
        .iter()
        .find_map(|encrypter| encrypter.decrypt_string(payload).ok())
        .map(|plaintext| seal_with(current, &plaintext))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> Encrypter {
        Encrypter::new(Encrypter::generate_key(Cipher::Aes256Gcm), Cipher::Aes256Gcm).expect("test key")
    }

    #[test]
    fn sealed_values_round_trip() {
        let encrypter = key();
        let payload = seal_with(&encrypter, r#"{"env":{"APP_KEY":"secret"}}"#);

        assert!(payload.starts_with(PREFIX));
        assert_eq!(
            open_with(&[encrypter], &payload).as_deref(),
            Some(r#"{"env":{"APP_KEY":"secret"}}"#)
        );
    }

    #[test]
    fn plaintext_snapshots_still_load() {
        assert_eq!(open_with(&[], r#"{"env":{}}"#).as_deref(), Some(r#"{"env":{}}"#));
    }

    #[test]
    fn previous_keys_decrypt_older_snapshots() {
        let old = key();
        let current = key();
        let payload = seal_with(&old, "secret");

        assert_eq!(open_with(&[old, current], &payload).as_deref(), Some("secret"));
    }

    #[test]
    fn reseal_moves_older_snapshots_to_the_current_key() {
        let old = key();
        let current = key();
        let payload = seal_with(&old, "secret");

        let resealed = reseal_with(&[current.clone(), old], &payload).expect("the old key opens it");
        assert!(resealed.starts_with(PREFIX));
        assert_ne!(resealed, payload);
        assert_eq!(open_with(&[current.clone()], &resealed).as_deref(), Some("secret"));

        assert_eq!(reseal_with(&[current.clone()], &resealed), Some(resealed.clone()));

        let plain = reseal_with(&[current.clone()], "plain").expect("plaintext seals");
        assert!(plain.starts_with(PREFIX));
        assert_eq!(open_with(&[current.clone()], &plain).as_deref(), Some("plain"));

        assert_eq!(reseal_with(&[], "plain"), Some("plain".to_string()));

        let foreign = seal_with(&key(), "secret");
        assert_eq!(reseal_with(&[current], &foreign), None);
    }

    #[test]
    fn tampering_fails_closed() {
        let encrypter = key();
        let payload = seal_with(&encrypter, "secret");
        let mut tampered = payload.clone();
        let last = tampered.pop().expect("payload is not empty");
        tampered.push(if last == 'A' { 'B' } else { 'A' });

        assert_eq!(open_with(&[encrypter], &tampered), None);
    }

    #[test]
    fn encrypted_json_opens_as_a_value() {
        let encrypter = key();
        let payload = seal_with(&encrypter, r#"{"env":{"COUNT":"2"}}"#);
        let value = open_json_with(&[encrypter], &payload).expect("json");

        assert_eq!(value["env"]["COUNT"], "2");
    }
}
