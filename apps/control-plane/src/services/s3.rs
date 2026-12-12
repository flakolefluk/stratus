//! Minimal S3 client (SigV4) for attached object-storage buckets.
//!
//! Credentials come from the `<bucket>-env` Secret that the bucket API already
//! manages. Only list/put/delete are needed by the dashboard.

use hmac::{Hmac, KeyInit, Mac};
use k8s_openapi::ByteString;
use kube::api::Api;
use sha2::{Digest, Sha256};

type HmacSha256 = Hmac<Sha256>;

pub struct S3Target {
    http: reqwest::Client,
    scheme: String,
    host: String,
    region: String,
    bucket: String,
    access_key: String,
    secret_key: String,
    path_style: bool,
}

impl S3Target {
    pub async fn connect(namespace: &str, name: &str) -> Result<Self, String> {
        let client = kube::Client::try_default().await.map_err(|error| error.to_string())?;

        Self::connect_with(client, namespace, name).await
    }

    /// Read the bucket credentials with an already-resolved client.
    pub async fn connect_with(client: kube::Client, namespace: &str, name: &str) -> Result<Self, String> {
        let secrets: Api<k8s_openapi::api::core::v1::Secret> = Api::namespaced(client, namespace);
        let secret = secrets
            .get_opt(&format!("{name}-env"))
            .await
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("bucket {name} has no credentials secret"))?;

        let data = secret.data.unwrap_or_default();
        let value = |key: &str| {
            data.get(key)
                .map(|ByteString(bytes)| String::from_utf8_lossy(bytes).to_string())
                .unwrap_or_default()
        };

        let endpoint = value("AWS_ENDPOINT_URL");
        let access_key = value("AWS_ACCESS_KEY_ID");
        let secret_key = value("AWS_SECRET_ACCESS_KEY");
        let bucket = value("AWS_BUCKET");

        if endpoint.is_empty() || access_key.is_empty() || secret_key.is_empty() || bucket.is_empty() {
            return Err(format!("bucket {name} credentials are incomplete"));
        }

        let endpoint = endpoint.trim_end_matches('/');
        let (scheme, host) = endpoint
            .split_once("://")
            .map(|(scheme, host)| (scheme.to_string(), host.to_string()))
            .unwrap_or_else(|| ("https".to_string(), endpoint.to_string()));

        Ok(Self {
            http: reqwest::Client::new(),
            scheme,
            host,
            region: {
                let region = value("AWS_DEFAULT_REGION");
                if region.is_empty() {
                    "us-east-1".to_string()
                } else {
                    region
                }
            },
            bucket,
            access_key,
            secret_key,
            path_style: value("AWS_USE_PATH_STYLE_ENDPOINT") == "true",
        })
    }

    fn host_for(&self) -> String {
        if self.path_style {
            self.host.clone()
        } else {
            format!("{}.{}", self.bucket, self.host)
        }
    }

    fn path_for(&self, key: &str) -> String {
        let mut path = if self.path_style {
            format!("/{}", encode_segment(&self.bucket))
        } else {
            String::new()
        };

        if !key.is_empty() {
            path.push('/');
            path.push_str(&key.split('/').map(encode_segment).collect::<Vec<_>>().join("/"));
        } else if self.path_style {
            // keep `/bucket`
        } else {
            path.push('/');
        }

        if path.is_empty() { "/".to_string() } else { path }
    }

    fn request(
        &self,
        method: &str,
        key: &str,
        query: &[(String, String)],
        body: &[u8],
        content_type: Option<&str>,
    ) -> Result<reqwest::RequestBuilder, String> {
        let amz_date = laravel::now().strftime("%Y%m%dT%H%M%SZ").to_string();
        let date = &amz_date[..8];
        let payload_hash = hex::encode(Sha256::digest(body));
        let path = self.path_for(key);
        let host = self.host_for();

        let mut pairs = query.to_vec();
        pairs.sort();
        let canonical_query = pairs
            .iter()
            .map(|(key, value)| format!("{}={}", encode_segment(key), encode_segment(value)))
            .collect::<Vec<_>>()
            .join("&");

        let canonical_headers = format!("host:{host}\nx-amz-content-sha256:{payload_hash}\nx-amz-date:{amz_date}\n");
        let signed_headers = "host;x-amz-content-sha256;x-amz-date";
        let canonical_request =
            format!("{method}\n{path}\n{canonical_query}\n{canonical_headers}\n{signed_headers}\n{payload_hash}");
        let scope = format!("{date}/{}/s3/aws4_request", self.region);
        let string_to_sign = format!(
            "AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}",
            hex::encode(Sha256::digest(canonical_request.as_bytes()))
        );

        let k_date = hmac(format!("AWS4{}", self.secret_key).as_bytes(), date.as_bytes())?;
        let k_region = hmac(&k_date, self.region.as_bytes())?;
        let k_service = hmac(&k_region, b"s3")?;
        let k_signing = hmac(&k_service, b"aws4_request")?;
        let signature = hex::encode(hmac(&k_signing, string_to_sign.as_bytes())?);

        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed_headers}, Signature={signature}",
            self.access_key
        );

        let mut url = format!("{}://{}{}", self.scheme, host, path);
        if !canonical_query.is_empty() {
            url.push('?');
            url.push_str(&canonical_query);
        }

        let mut request = self
            .http
            .request(
                reqwest::Method::from_bytes(method.as_bytes()).map_err(|error| error.to_string())?,
                url,
            )
            .header("x-amz-date", amz_date)
            .header("x-amz-content-sha256", payload_hash)
            .header("authorization", authorization);

        if let Some(content_type) = content_type {
            request = request.header("content-type", content_type);
        }

        Ok(request.body(body.to_vec()))
    }

    /// Create a presigned GET URL valid for `expires` seconds (max seven days).
    pub fn presign_get(&self, key: &str, expires: u64) -> Result<String, String> {
        let amz_date = laravel::now().strftime("%Y%m%dT%H%M%SZ").to_string();

        self.presign_get_at(key, expires, &amz_date)
    }

    /// Create a presigned PUT URL so a client can upload without credentials.
    pub fn presign_put(&self, key: &str, expires: u64) -> Result<String, String> {
        self.presign_put_typed(key, expires, None)
    }

    /// Presign a PUT that is only valid when sent with `content_type`.
    pub fn presign_put_typed(&self, key: &str, expires: u64, content_type: Option<&str>) -> Result<String, String> {
        let amz_date = laravel::now().strftime("%Y%m%dT%H%M%SZ").to_string();

        self.presign_at("PUT", key, expires, &amz_date, content_type)
    }

    /// Presign a PUT with an explicit signing time, which keeps tests deterministic.
    pub fn presign_put_at(&self, key: &str, expires: u64, amz_date: &str) -> Result<String, String> {
        self.presign_at("PUT", key, expires, amz_date, None)
    }

    /// Presign a typed PUT with an explicit signing time.
    pub fn presign_put_typed_at(
        &self,
        key: &str,
        expires: u64,
        amz_date: &str,
        content_type: Option<&str>,
    ) -> Result<String, String> {
        self.presign_at("PUT", key, expires, amz_date, content_type)
    }

    /// Presign with an explicit signing time, which keeps the signer testable.
    pub fn presign_get_at(&self, key: &str, expires: u64, amz_date: &str) -> Result<String, String> {
        self.presign_at("GET", key, expires, amz_date, None)
    }

    fn presign_at(
        &self,
        method: &str,
        key: &str,
        expires: u64,
        amz_date: &str,
        content_type: Option<&str>,
    ) -> Result<String, String> {
        let expires = expires.clamp(1, 604_800);
        let date = &amz_date[..8];
        let scope = format!("{date}/{}/s3/aws4_request", self.region);
        let path = self.path_for(key.trim_start_matches('/'));
        let host = self.host_for();
        let content_type = content_type.map(normalize_content_type).transpose()?;
        let (canonical_headers, signed_headers) = match content_type.as_deref() {
            Some(content_type) => (
                format!("content-type:{content_type}\nhost:{host}\n"),
                "content-type;host",
            ),
            None => (format!("host:{host}\n"), "host"),
        };

        let mut pairs = [
            ("X-Amz-Algorithm".to_string(), "AWS4-HMAC-SHA256".to_string()),
            ("X-Amz-Credential".to_string(), format!("{}/{}", self.access_key, scope)),
            ("X-Amz-Date".to_string(), amz_date.to_string()),
            ("X-Amz-Expires".to_string(), expires.to_string()),
            ("X-Amz-SignedHeaders".to_string(), signed_headers.to_string()),
        ];
        pairs.sort();
        let canonical_query = pairs
            .iter()
            .map(|(key, value)| format!("{}={}", encode_segment(key), encode_segment(value)))
            .collect::<Vec<_>>()
            .join("&");

        let canonical_request =
            format!("{method}\n{path}\n{canonical_query}\n{canonical_headers}\n{signed_headers}\nUNSIGNED-PAYLOAD");
        let string_to_sign = format!(
            "AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}",
            hex::encode(Sha256::digest(canonical_request.as_bytes()))
        );

        let k_date = hmac(format!("AWS4{}", self.secret_key).as_bytes(), date.as_bytes())?;
        let k_region = hmac(&k_date, self.region.as_bytes())?;
        let k_service = hmac(&k_region, b"s3")?;
        let k_signing = hmac(&k_service, b"aws4_request")?;
        let signature = hex::encode(hmac(&k_signing, string_to_sign.as_bytes())?);

        Ok(format!(
            "{}://{}{}?{}&X-Amz-Signature={signature}",
            self.scheme, host, path, canonical_query
        ))
    }

    /// List up to `limit` objects, continuing from an opaque token.
    pub async fn list(
        &self,
        prefix: &str,
        continuation: Option<&str>,
        limit: u32,
    ) -> Result<(Vec<serde_json::Value>, Option<String>), String> {
        let mut query = vec![
            ("list-type".to_string(), "2".to_string()),
            ("max-keys".to_string(), limit.clamp(1, 1000).to_string()),
        ];
        if !prefix.is_empty() {
            query.push(("prefix".to_string(), prefix.to_string()));
        }
        if let Some(continuation) = continuation.filter(|token| !token.is_empty()) {
            query.push(("continuation-token".to_string(), continuation.to_string()));
        }

        let response = self
            .request("GET", "", &query, b"", None)?
            .send()
            .await
            .map_err(|error| error.to_string())?;

        let status = response.status();
        let text = response.text().await.map_err(|error| error.to_string())?;
        if !status.is_success() {
            return Err(format!("S3 list failed ({status}): {}", truncate(&text)));
        }

        Ok((parse_listing(&text), xml_value(&text, "NextContinuationToken")))
    }

    pub async fn get(&self, key: &str) -> Result<Vec<u8>, String> {
        let response = self
            .request("GET", key, &[], b"", None)?
            .send()
            .await
            .map_err(|error| error.to_string())?;

        let status = response.status();
        if !status.is_success() {
            let text = response.text().await.unwrap_or_default();
            return Err(format!("S3 get failed ({status}): {}", truncate(&text)));
        }

        response
            .bytes()
            .await
            .map(|bytes| bytes.to_vec())
            .map_err(|error| error.to_string())
    }

    pub async fn put(&self, key: &str, body: Vec<u8>, content_type: &str) -> Result<(), String> {
        let response = self
            .request("PUT", key, &[], &body, Some(content_type))?
            .send()
            .await
            .map_err(|error| error.to_string())?;

        let status = response.status();
        if status.is_success() {
            return Ok(());
        }

        let text = response.text().await.unwrap_or_default();
        Err(format!("S3 put failed ({status}): {}", truncate(&text)))
    }

    /// Copy an object; returns its size in bytes.
    pub async fn copy(&self, from: &str, to: &str) -> Result<usize, String> {
        let bytes = self.get(from).await?;
        self.put(to, bytes.clone(), content_type_for(to)).await?;

        Ok(bytes.len())
    }

    pub async fn delete(&self, key: &str) -> Result<(), String> {
        let response = self
            .request("DELETE", key, &[], b"", None)?
            .send()
            .await
            .map_err(|error| error.to_string())?;

        let status = response.status();
        if status.is_success() || status.as_u16() == 404 {
            return Ok(());
        }

        let text = response.text().await.unwrap_or_default();
        Err(format!("S3 delete failed ({status}): {}", truncate(&text)))
    }
}

fn hmac(key: &[u8], data: &[u8]) -> Result<Vec<u8>, String> {
    let mut mac = HmacSha256::new_from_slice(key).map_err(|error| error.to_string())?;
    mac.update(data);
    Ok(mac.finalize().into_bytes().to_vec())
}

/// Trim and collapse whitespace, then require a printable `type/subtype` value.
pub fn normalize_content_type(value: &str) -> Result<String, String> {
    let normalized = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.is_empty() {
        return Err("content type cannot be empty".to_string());
    }
    if !normalized.is_ascii()
        || normalized.len() > 255
        || normalized.chars().any(|character| character.is_ascii_control())
    {
        return Err("content type must be printable ASCII and at most 255 characters".to_string());
    }

    let main = normalized.split(';').next().unwrap_or_default().trim();
    let valid = main.split_once('/').is_some_and(|(kind, subtype)| {
        !kind.is_empty()
            && !subtype.is_empty()
            && kind
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || ".-+".contains(character))
            && subtype
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || ".-+".contains(character))
    });
    if !valid {
        return Err("content type must look like type/subtype".to_string());
    }

    Ok(normalized)
}

fn encode_segment(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(byte as char);
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

fn truncate(value: &str) -> String {
    value.chars().take(300).collect()
}

fn xml_value(block: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = block.find(&open)? + open.len();
    let end = block[start..].find(&close)? + start;
    Some(unescape(&block[start..end]))
}

fn unescape(value: &str) -> String {
    value
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

fn content_type_for(key: &str) -> &'static str {
    match key.rsplit('.').next().unwrap_or_default().to_ascii_lowercase().as_str() {
        "json" => "application/json",
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "csv" => "text/csv; charset=utf-8",
        "txt" | "log" | "md" | "yaml" | "yml" | "toml" | "sql" | "rs" | "ts" | "tsx" => "text/plain; charset=utf-8",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

fn parse_listing(xml: &str) -> Vec<serde_json::Value> {
    let mut rows = Vec::new();

    for block in xml.split("<Contents>").skip(1) {
        let block = block.split("</Contents>").next().unwrap_or_default();
        let Some(key) = xml_value(block, "Key") else {
            continue;
        };
        let size = xml_value(block, "Size")
            .and_then(|size| size.parse::<u64>().ok())
            .unwrap_or(0);
        let modified = xml_value(block, "LastModified");

        rows.push(serde_json::json!({
            "key": key,
            "size": size,
            "last_modified": modified,
        }));

        if rows.len() >= 500 {
            break;
        }
    }

    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_object_segments() {
        assert_eq!(encode_segment("notes/hello world.txt"), "notes%2Fhello%20world.txt");
        assert_eq!(encode_segment("a+b"), "a%2Bb");
    }

    #[test]
    fn detects_content_types_from_keys() {
        assert_eq!(super::content_type_for("notes/hello.json"), "application/json");
        assert_eq!(super::content_type_for("style.css"), "text/css; charset=utf-8");
        assert_eq!(super::content_type_for("photo.JPG"), "image/jpeg");
        assert_eq!(super::content_type_for("blob"), "application/octet-stream");
    }

    #[test]
    fn extracts_a_next_continuation_token() {
        let xml = "<ListBucketResult><NextContinuationToken>abc123</NextContinuationToken></ListBucketResult>";
        assert_eq!(xml_value(xml, "NextContinuationToken").as_deref(), Some("abc123"));
    }

    #[test]
    fn parses_a_list_objects_response() {
        let xml = "<ListBucketResult><Contents><Key>notes/hello.txt</Key><Size>8</Size><LastModified>2026-12-06T16:59:18.392Z</LastModified></Contents></ListBucketResult>";
        let rows = parse_listing(xml);

        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["key"], "notes/hello.txt");
        assert_eq!(rows[0]["size"], 8);
    }

    fn presign_target() -> super::S3Target {
        super::S3Target {
            http: reqwest::Client::new(),
            scheme: "https".to_string(),
            host: "s3.example.com".to_string(),
            region: "us-east-1".to_string(),
            bucket: "data".to_string(),
            access_key: "AKIAEXAMPLE".to_string(),
            secret_key: "secret".to_string(),
            path_style: true,
        }
    }

    #[test]
    fn presigns_object_urls() {
        let url = presign_target()
            .presign_get_at("folder/a.txt", 900, "20261207T120000Z")
            .unwrap();

        assert!(url.starts_with("https://s3.example.com/data/folder/a.txt?"));
        assert!(url.contains("X-Amz-Algorithm=AWS4-HMAC-SHA256"));
        assert!(url.contains("X-Amz-Expires=900"));
        assert!(url.contains("X-Amz-SignedHeaders=host"));
        assert!(url.contains("&X-Amz-Signature="));
        assert!(url.len() > 200);

        let other = presign_target()
            .presign_get_at("folder/b.txt", 900, "20261207T120000Z")
            .unwrap();
        assert_ne!(url, other);
    }

    #[test]
    fn presigns_typed_put_urls() {
        let target = presign_target();
        let typed = target
            .presign_put_typed_at("a.txt", 900, "20261207T120000Z", Some("text/plain"))
            .unwrap();
        let other = target
            .presign_put_typed_at("a.txt", 900, "20261207T120000Z", Some("image/png"))
            .unwrap();
        let untyped = target.presign_put_at("a.txt", 900, "20261207T120000Z").unwrap();

        assert!(typed.contains("X-Amz-SignedHeaders=content-type%3Bhost"));
        assert!(untyped.contains("X-Amz-SignedHeaders=host"));
        assert_ne!(typed, other);
        assert_ne!(typed, untyped);
    }

    #[test]
    fn normalizes_content_types() {
        assert_eq!(
            normalize_content_type("  text/plain;   charset=utf-8 ").unwrap(),
            "text/plain; charset=utf-8"
        );
        assert_eq!(normalize_content_type("image/svg+xml").unwrap(), "image/svg+xml");
        assert!(normalize_content_type("").is_err());
        assert!(normalize_content_type("plain").is_err());
        assert!(normalize_content_type("text/").is_err());
        assert!(normalize_content_type("text/plain\r\nX-Evil: 1").is_err());
        assert!(
            presign_target()
                .presign_put_typed_at("a.txt", 900, "20261207T120000Z", Some("nope"))
                .is_err()
        );
    }

    #[test]
    fn presign_expiry_is_clamped() {
        let url = presign_target()
            .presign_get_at("a.txt", 999_999, "20261207T120000Z")
            .unwrap();
        assert!(url.contains("X-Amz-Expires=604800"));
    }

    #[test]
    fn matches_the_aws_presigned_url_example() {
        let target = super::S3Target {
            http: reqwest::Client::new(),
            scheme: "https".to_string(),
            host: "s3.amazonaws.com".to_string(),
            region: "us-east-1".to_string(),
            bucket: "examplebucket".to_string(),
            access_key: "AKIAIOSFODNN7EXAMPLE".to_string(),
            secret_key: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".to_string(),
            path_style: false,
        };
        let url = target.presign_get_at("test.txt", 86_400, "20130524T000000Z").unwrap();

        assert!(url.starts_with("https://examplebucket.s3.amazonaws.com/test.txt?"));
        assert!(url.contains("X-Amz-Credential=AKIAIOSFODNN7EXAMPLE%2F20130524%2Fus-east-1%2Fs3%2Faws4_request"));
        assert!(url.contains("X-Amz-Date=20130524T000000Z"));
        assert!(
            url.ends_with("X-Amz-Signature=aeeed9bbccd4d02ee5c0109b86d86835f995330da4c265957d157751f604d404"),
            "generated {url}"
        );
    }

    #[test]
    fn presigns_uploads_with_a_put_method() {
        let target = presign_target();
        let put = target.presign_put_at("upload.txt", 300, "20261207T120000Z").unwrap();
        let get = target.presign_get_at("upload.txt", 300, "20261207T120000Z").unwrap();

        assert!(put.contains("X-Amz-Signature="));
        assert_ne!(put, get);
    }
}
