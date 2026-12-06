//! API token generation and hashing.

use rand::Rng;
use sha2::{Digest, Sha256};

pub fn generate() -> (String, String) {
    let random: String = rand::rng()
        .sample_iter(&rand::distr::Alphanumeric)
        .take(40)
        .map(char::from)
        .collect();
    let token = format!("stratus_{random}");
    let hash = hash(&token);

    (token, hash)
}

pub fn hash(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

/// Normalize requested scopes to the supported set. Defaults to read + write.
pub fn normalize_scopes(requested: &[String]) -> Result<String, String> {
    if requested.is_empty() {
        return Ok("read,write".to_string());
    }

    let mut scopes = requested
        .iter()
        .map(|scope| scope.trim().to_ascii_lowercase())
        .collect::<Vec<_>>();

    if let Some(unknown) = scopes.iter().find(|scope| !matches!(scope.as_str(), "read" | "write")) {
        return Err(format!("unknown scope `{unknown}`; expected read or write"));
    }

    scopes.sort();
    scopes.dedup();

    Ok(scopes.join(","))
}

pub fn has_scope(scopes: &str, required: &str) -> bool {
    scopes.split(',').any(|scope| scope == required)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_scopes() {
        assert_eq!(normalize_scopes(&[]).unwrap(), "read,write");
        assert_eq!(
            normalize_scopes(&["write".to_string(), "read".to_string(), "write".to_string()]).unwrap(),
            "read,write"
        );
        assert!(normalize_scopes(&["admin".to_string()]).is_err());
    }

    #[test]
    fn checks_scopes() {
        assert!(has_scope("read,write", "read"));
        assert!(has_scope("read,write", "write"));
        assert!(!has_scope("read", "write"));
    }
}
