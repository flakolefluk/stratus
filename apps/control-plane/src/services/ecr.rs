//! AWS ECR registry tokens.
//!
//! ECR's docker login is a temporary password that expires after 12 hours.
//! The control plane fetches one with `GetAuthorizationToken` (SigV4, service
//! `ecr`), writes it into the environment's dockerconfigjson Secret, and the
//! scheduled refresh rewrites it before it expires. A static dockerconfigjson
//! works until the token expires; this keeps private ECR images pullable
//! without an operator re-running `docker login`.

use std::collections::BTreeMap;

use base64::Engine as _;
use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};

type HmacSha256 = Hmac<Sha256>;

/// One temporary registry login for an ECR repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    /// Always `AWS`; ECR embeds the real password after it.
    pub username: String,
    pub password: String,
    /// Unix seconds at which AWS will stop accepting the token.
    pub expires_at: i64,
}

/// Where to send the ECR API call. The default is the regional public
/// endpoint; `STRATUS_ECR_ENDPOINT` points it at a stub for tests.
fn endpoint(region: &str) -> String {
    std::env::var("STRATUS_ECR_ENDPOINT")
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| format!("https://api.ecr.{region}.amazonaws.com"))
}

fn egress() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent("stratus-control-plane")
        .build()
        .unwrap_or_default()
}

/// Ask ECR for a fresh docker login.
pub async fn fetch_token(
    region: &str,
    access_key_id: &str,
    secret_access_key: &str,
    session_token: Option<&str>,
) -> Result<Token, String> {
    if region.trim().is_empty() {
        return Err("region is required".to_string());
    }
    if access_key_id.trim().is_empty() || secret_access_key.trim().is_empty() {
        return Err("ECR access key id and secret access key are required".to_string());
    }

    let target = endpoint(region);
    let url: reqwest::Url = target.parse().map_err(|_| format!("invalid ECR endpoint `{target}`"))?;
    let host = match (url.host_str(), url.port()) {
        (Some(host), Some(port)) => format!("{host}:{port}"),
        (Some(host), None) => host.to_string(),
        _ => return Err(format!("invalid ECR endpoint `{target}`")),
    };
    let path = if url.path().is_empty() {
        "/".to_string()
    } else {
        url.path().to_string()
    };
    let body = "{}";

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let amz_date = format_timestamp(now);
    let date = &amz_date[..8];

    let mut headers = BTreeMap::from([
        ("content-type".to_string(), "application/x-amz-json-1.1".to_string()),
        ("host".to_string(), host),
        (
            "x-amz-target".to_string(),
            "AmazonEC2ContainerRegistry_V20150921.GetAuthorizationToken".to_string(),
        ),
        ("x-amz-date".to_string(), amz_date.clone()),
        (
            "x-amz-content-sha256".to_string(),
            hex::encode(Sha256::digest(body.as_bytes())),
        ),
    ]);
    if let Some(session) = session_token.map(str::trim).filter(|value| !value.is_empty()) {
        headers.insert("x-amz-security-token".to_string(), session.to_string());
    }

    let signed_headers = headers.keys().cloned().collect::<Vec<_>>().join(";");
    let canonical_headers = headers
        .iter()
        .map(|(name, value)| format!("{name}:{}\n", value.trim()))
        .collect::<String>();
    let canonical_request = format!(
        "POST\n{path}\n\n{canonical_headers}\n{signed_headers}\n{}",
        hex::encode(Sha256::digest(body.as_bytes()))
    );
    let scope = format!("{date}/{}/ecr/aws4_request", region.trim());
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}",
        hex::encode(Sha256::digest(canonical_request.as_bytes()))
    );
    let signature = sign(secret_access_key, date, region.trim(), &string_to_sign)?;
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/{scope}, SignedHeaders={signed_headers}, Signature={signature}"
    );

    let mut request = egress().post(target).body(body);
    for (name, value) in &headers {
        request = request.header(name.as_str(), value.as_str());
    }
    let response = request
        .header("authorization", authorization)
        .send()
        .await
        .map_err(|error| format!("could not reach ECR: {error}"))?;

    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("ECR returned {status}: {}", error_message(&text)));
    }

    parse_token(&text)
}

fn sign(secret: &str, date: &str, region: &str, string_to_sign: &str) -> Result<String, String> {
    let mut key = hmac(format!("AWS4{secret}").as_bytes(), date.as_bytes())?;
    key = hmac(&key, region.as_bytes())?;
    key = hmac(&key, b"ecr")?;
    key = hmac(&key, b"aws4_request")?;
    Ok(hex::encode(hmac(&key, string_to_sign.as_bytes())?))
}

fn hmac(key: &[u8], data: &[u8]) -> Result<Vec<u8>, String> {
    let mut mac = HmacSha256::new_from_slice(key).map_err(|error| error.to_string())?;
    mac.update(data);
    Ok(mac.finalize().into_bytes().to_vec())
}

/// `20261211T182000Z`, the SigV4 timestamp format.
fn format_timestamp(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64;
    let rest = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}{month:02}{day:02}T{:02}{:02}{:02}Z",
        rest / 3600,
        (rest % 3600) / 60,
        rest % 60
    )
}

/// Howard Hinnant's days-to-civil conversion; avoids a chrono dependency here.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_index + 2) / 5 + 1) as u32;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// Read `authorizationData[0]` out of an ECR response.
fn parse_token(body: &str) -> Result<Token, String> {
    let value: serde_json::Value =
        serde_json::from_str(body).map_err(|_| format!("ECR returned invalid JSON: {}", truncate(body)))?;
    let entry = value
        .get("authorizationData")
        .and_then(serde_json::Value::as_array)
        .and_then(|entries| entries.first())
        .ok_or_else(|| format!("ECR returned no authorization data: {}", truncate(body)))?;

    let encoded = entry
        .get("authorizationToken")
        .and_then(serde_json::Value::as_str)
        .ok_or("ECR returned no authorization token")?;
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|_| "ECR authorization token is not valid base64".to_string())?;
    let decoded = String::from_utf8(decoded).map_err(|_| "ECR authorization token is not UTF-8".to_string())?;
    let (username, password) = decoded
        .split_once(':')
        .ok_or("ECR authorization token has no username:password separator")?;

    let expires_at = entry
        .get("expiresAt")
        .and_then(|value| value.as_f64())
        .map(|value| value as i64)
        .or_else(|| entry.get("expiresAt").and_then(serde_json::Value::as_i64))
        .ok_or("ECR returned no expiry")?;

    Ok(Token {
        username: username.to_string(),
        password: password.to_string(),
        expires_at,
    })
}

fn error_message(body: &str) -> String {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|value| {
            value
                .get("message")
                .or_else(|| value.get("Message"))
                .and_then(serde_json::Value::as_str)
                .map(ToString::to_string)
        })
        .unwrap_or_else(|| truncate(body))
}

fn truncate(body: &str) -> String {
    let trimmed = body.trim();
    if trimmed.chars().count() <= 200 {
        trimmed.to_string()
    } else {
        format!("{}…", trimmed.chars().take(200).collect::<String>())
    }
}

/// Unix seconds now.
pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_the_authorization_token_and_expiry() {
        let encoded = base64::engine::general_purpose::STANDARD.encode("AWS:s3cr3t");
        let body = format!(
            r#"{{"authorizationData":[{{"authorizationToken":"{encoded}","expiresAt":1797014400.0,"proxyEndpoint":"https://123.dkr.ecr.us-east-1.amazonaws.com"}}]}}"#
        );

        let token = parse_token(&body).expect("token");

        assert_eq!(token.username, "AWS");
        assert_eq!(token.password, "s3cr3t");
        assert_eq!(token.expires_at, 1_797_014_400);
    }

    #[test]
    fn rejects_an_empty_or_malformed_response() {
        assert!(parse_token("{}").is_err());
        assert!(parse_token("not json").is_err());
        assert!(parse_token(r#"{"authorizationData":[]}"#).is_err());
        assert!(parse_token(r#"{"authorizationData":[{"authorizationToken":"not-base64"}]}"#).is_err());
    }

    #[test]
    fn formats_the_sigv4_timestamp() {
        assert_eq!(format_timestamp(1_787_973_600), "20260829T032000Z");
        assert_eq!(format_timestamp(1_797_014_400), "20261211T184000Z");
    }

    #[test]
    fn signs_with_a_stable_derived_key() {
        // Same key material and inputs must sign identically; the hex signature
        // is 64 characters and the scope uses the region.
        let first = sign("secret", "20261211", "us-east-1", "AWS4-HMAC-SHA256\n…").expect("signature");
        let second = sign("secret", "20261211", "us-east-1", "AWS4-HMAC-SHA256\n…").expect("signature");
        assert_eq!(first, second);
        assert_eq!(first.len(), 64);
        assert_ne!(
            first,
            sign("secret", "20261211", "eu-west-1", "AWS4-HMAC-SHA256\n…").expect("signature")
        );
    }
}
