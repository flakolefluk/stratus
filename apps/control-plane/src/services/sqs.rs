//! SQS queue backends.
//!
//! A queue can sample its backlog from Redis (the default) or from an external
//! SQS queue. Depth comes from `GetQueueAttributes`
//! (`ApproximateNumberOfMessages` + `ApproximateNumberOfMessagesNotVisible`),
//! signed with SigV4 (service `sqs`). Credentials live in the `<queue>-sqs`
//! Secret; `STRATUS_SQS_ENDPOINT` or the queue's `sqsEndpoint` point the call
//! at a compatible server (LocalStack, a test stub).

use std::collections::BTreeMap;

use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};

type HmacSha256 = Hmac<Sha256>;

/// One SQS queue the control plane may sample.
#[derive(Debug, Clone)]
pub struct SqsTarget {
    pub endpoint: String,
    pub region: String,
    pub queue_url: String,
    pub access_key_id: String,
    pub secret_access_key: String,
}

/// Queue depth: visible messages plus in-flight ones.
pub async fn depth(target: &SqsTarget) -> Result<usize, String> {
    let body = "Action=GetQueueAttributes&Version=2012-11-05\
&AttributeName.1=ApproximateNumberOfMessages&AttributeName.2=ApproximateNumberOfMessagesNotVisible";

    let endpoint = target.endpoint.trim_end_matches('/').to_string();
    let path = queue_path(&target.queue_url)?;
    let url = format!("{endpoint}{path}");
    let parsed = reqwest::Url::parse(&url).map_err(|_| format!("invalid SQS endpoint `{endpoint}`"))?;
    let host = match (parsed.host_str(), parsed.port()) {
        (Some(host), Some(port)) => format!("{host}:{port}"),
        (Some(host), None) => host.to_string(),
        _ => return Err(format!("invalid SQS endpoint `{endpoint}`")),
    };

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let amz_date = format_timestamp(now);
    let date = &amz_date[..8];

    let payload_hash = hex::encode(Sha256::digest(body.as_bytes()));
    let headers = BTreeMap::from([
        (
            "content-type".to_string(),
            "application/x-www-form-urlencoded".to_string(),
        ),
        ("host".to_string(), host),
        ("x-amz-date".to_string(), amz_date.clone()),
        ("x-amz-content-sha256".to_string(), payload_hash.clone()),
    ]);

    let signed_headers = headers.keys().cloned().collect::<Vec<_>>().join(";");
    let canonical_headers = headers
        .iter()
        .map(|(name, value)| format!("{name}:{}\n", value.trim()))
        .collect::<String>();
    let canonical_request = format!("POST\n{path}\n\n{canonical_headers}\n{signed_headers}\n{payload_hash}");
    let scope = format!("{date}/{}/sqs/aws4_request", target.region.trim());
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}",
        hex::encode(Sha256::digest(canonical_request.as_bytes()))
    );
    let signature = sign(&target.secret_access_key, date, target.region.trim(), &string_to_sign)?;
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed_headers}, Signature={signature}",
        target.access_key_id
    );

    let client = reqwest::Client::builder()
        .user_agent("stratus-control-plane")
        .build()
        .unwrap_or_default();
    let mut request = client.post(&url).body(body.to_string());
    for (name, value) in &headers {
        request = request.header(name.as_str(), value.as_str());
    }

    let response = request
        .header("authorization", authorization)
        .send()
        .await
        .map_err(|error| format!("could not reach SQS: {error}"))?;

    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("SQS returned {status}: {}", error_message(&text)));
    }

    let visible = attribute(&text, "ApproximateNumberOfMessages").unwrap_or(0);
    let in_flight = attribute(&text, "ApproximateNumberOfMessagesNotVisible").unwrap_or(0);

    Ok(visible + in_flight)
}

/// The path part of a queue URL (`/account/name`).
fn queue_path(queue_url: &str) -> Result<String, String> {
    let parsed = reqwest::Url::parse(queue_url).map_err(|_| format!("invalid SQS queue URL `{queue_url}`"))?;
    let path = parsed.path();
    if path.is_empty() || path == "/" {
        return Err(format!("SQS queue URL `{queue_url}` has no queue path"));
    }
    Ok(path.to_string())
}

fn sign(secret: &str, date: &str, region: &str, string_to_sign: &str) -> Result<String, String> {
    let mut key = hmac(format!("AWS4{secret}").as_bytes(), date.as_bytes())?;
    key = hmac(&key, region.as_bytes())?;
    key = hmac(&key, b"sqs")?;
    key = hmac(&key, b"aws4_request")?;
    Ok(hex::encode(hmac(&key, string_to_sign.as_bytes())?))
}

fn hmac(key: &[u8], data: &[u8]) -> Result<Vec<u8>, String> {
    let mut mac = HmacSha256::new_from_slice(key).map_err(|error| error.to_string())?;
    mac.update(data);
    Ok(mac.finalize().into_bytes().to_vec())
}

/// Pull `<Name>key</Name><Value>n</Value>` out of the SQS XML response.
fn attribute(xml: &str, name: &str) -> Option<usize> {
    let marker = format!("<Name>{name}</Name>");
    let start = xml.find(&marker)? + marker.len();
    let rest = &xml[start..];
    let value_start = rest.find("<Value>")? + "<Value>".len();
    let value_end = rest[value_start..].find("</Value>")? + value_start;

    rest[value_start..value_end].trim().parse().ok()
}

fn error_message(body: &str) -> String {
    let message = body
        .find("<Message>")
        .map(|start| &body[start + "<Message>".len()..])
        .and_then(|rest| rest.find("</Message>").map(|end| &rest[..end]))
        .map(str::trim)
        .filter(|message| !message.is_empty());

    match message {
        Some(message) => message.to_string(),
        None => body.chars().take(200).collect(),
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_depth_from_the_attribute_xml() {
        let xml = r#"<?xml version="1.0"?>
<GetQueueAttributesResponse>
  <GetQueueAttributesResult>
    <Attribute><Name>ApproximateNumberOfMessages</Name><Value>7</Value></Attribute>
    <Attribute><Name>ApproximateNumberOfMessagesNotVisible</Name><Value>3</Value></Attribute>
  </GetQueueAttributesResult>
</GetQueueAttributesResponse>"#;

        assert_eq!(attribute(xml, "ApproximateNumberOfMessages"), Some(7));
        assert_eq!(attribute(xml, "ApproximateNumberOfMessagesNotVisible"), Some(3));
        assert_eq!(attribute(xml, "Missing"), None);
    }

    #[test]
    fn extracts_the_queue_path_from_a_url() {
        assert_eq!(
            queue_path("https://sqs.us-east-1.amazonaws.com/123456789012/probe").expect("path"),
            "/123456789012/probe"
        );
        assert!(queue_path("https://sqs.us-east-1.amazonaws.com").is_err());
    }

    #[test]
    fn surfaces_the_sqs_error_message() {
        let body = "<ErrorResponse><Error><Type>Sender</Type><Code>AccessDenied</Code><Message>denied by stub</Message></Error></ErrorResponse>";
        assert_eq!(error_message(body), "denied by stub");
        assert_eq!(error_message("plain text"), "plain text");
    }

    #[test]
    fn signs_and_formats_deterministically() {
        let first = sign("secret", "20261211", "us-east-1", "AWS4-HMAC-SHA256\n…").expect("signature");
        assert_eq!(first.len(), 64);
        assert_eq!(
            first,
            sign("secret", "20261211", "us-east-1", "AWS4-HMAC-SHA256\n…").expect("signature")
        );
        assert_ne!(
            first,
            sign("secret", "20261211", "eu-west-1", "AWS4-HMAC-SHA256\n…").expect("signature")
        );
        assert_eq!(format_timestamp(1_797_014_400), "20261211T184000Z");
    }
}
