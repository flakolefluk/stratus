//! Provider presets for external databases and caches.
//!
//! Stratus attaches external servers through a connection URL. The provider
//! presets add provider-specific validation and safe TLS defaults while keeping
//! the stored connection URL and injected env vars unchanged in shape.

pub const DATABASE_PROVIDERS: &[&str] = &[
    "generic",
    "aws-rds",
    "aws-aurora",
    "neon",
    "planetscale",
    "azure-flexible-server",
    "gcp-cloud-sql",
    "digitalocean",
];
pub const CACHE_PROVIDERS: &[&str] = &[
    "generic",
    "aws-elasticache",
    "upstash",
    "azure-redis",
    "gcp-memorystore",
    "digitalocean",
];

/// Canonicalize an external database provider name.
pub fn normalize_database_provider(value: Option<&str>) -> Result<String, String> {
    let value = value.unwrap_or("").trim().to_ascii_lowercase();
    match value.as_str() {
        "" | "generic" => Ok("generic".to_string()),
        "aws-rds" | "rds" => Ok("aws-rds".to_string()),
        "aws-aurora" | "aurora" => Ok("aws-aurora".to_string()),
        "neon" => Ok("neon".to_string()),
        "planetscale" | "planet-scale" => Ok("planetscale".to_string()),
        "azure-flexible-server" | "azure" | "azure-database" => Ok("azure-flexible-server".to_string()),
        "gcp-cloud-sql" | "cloud-sql" | "gcp" => Ok("gcp-cloud-sql".to_string()),
        "digitalocean" | "digital-ocean" | "do" => Ok("digitalocean".to_string()),
        _ => Err("provider must be generic, aws-rds, aws-aurora, neon, planetscale, azure-flexible-server, gcp-cloud-sql, or digitalocean".to_string()),
    }
}

/// Canonicalize an external cache provider name.
pub fn normalize_cache_provider(value: Option<&str>) -> Result<String, String> {
    let value = value.unwrap_or("").trim().to_ascii_lowercase();
    match value.as_str() {
        "" | "generic" => Ok("generic".to_string()),
        "aws-elasticache" | "elasticache" => Ok("aws-elasticache".to_string()),
        "upstash" => Ok("upstash".to_string()),
        "azure-redis" | "azure-cache" | "azure" => Ok("azure-redis".to_string()),
        "gcp-memorystore" | "memorystore" | "gcp" => Ok("gcp-memorystore".to_string()),
        "digitalocean" | "digital-ocean" | "do-redis" => Ok("digitalocean".to_string()),
        _ => Err(
            "provider must be generic, aws-elasticache, upstash, azure-redis, gcp-memorystore, or digitalocean"
                .to_string(),
        ),
    }
}

fn query_param<'a>(url: &'a str, key: &str) -> Option<&'a str> {
    let url = url.split('#').next().unwrap_or(url);
    let (_, query) = url.split_once('?')?;
    query.split('&').find_map(|pair| {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        name.eq_ignore_ascii_case(key).then_some(value)
    })
}

fn with_query_param(url: &str, key: &str, value: &str) -> String {
    let (base, fragment) = match url.split_once('#') {
        Some((base, fragment)) => (base, Some(fragment)),
        None => (url, None),
    };
    let separator = if !base.contains('?') {
        "?"
    } else if base.ends_with('?') || base.ends_with('&') {
        ""
    } else {
        "&"
    };
    let mut normalized = format!("{base}{separator}{key}={value}");
    if let Some(fragment) = fragment {
        normalized.push('#');
        normalized.push_str(fragment);
    }
    normalized
}

fn ensure_postgres_tls(provider: &str, url: &str) -> Result<String, String> {
    match query_param(url, "sslmode").map(str::to_ascii_lowercase) {
        Some(mode) if matches!(mode.as_str(), "require" | "verify-ca" | "verify-full") => Ok(url.to_string()),
        Some(mode) if matches!(mode.as_str(), "disable" | "allow" | "prefer") => Err(format!(
            "{provider} requires TLS: use sslmode=require, verify-ca, or verify-full"
        )),
        Some(_) => Ok(url.to_string()),
        None => Ok(with_query_param(url, "sslmode", "require")),
    }
}

fn ensure_mysql_tls(provider: &str, url: &str) -> Result<String, String> {
    let existing = query_param(url, "ssl-mode").or_else(|| query_param(url, "ssl_mode"));
    match existing.map(str::to_ascii_lowercase) {
        Some(mode) if matches!(mode.as_str(), "required" | "verify_ca" | "verify_identity") => Ok(url.to_string()),
        Some(mode) if matches!(mode.as_str(), "disabled" | "preferred") => {
            Err(format!("{provider} requires TLS: use ssl-mode=REQUIRED or stronger"))
        }
        Some(_) => Ok(url.to_string()),
        None => Ok(with_query_param(url, "ssl-mode", "REQUIRED")),
    }
}

/// Apply provider validation and TLS defaults to an external database URL.
///
/// `engine` is the parsed URL engine (`postgres` or `mysql`).
pub fn apply_database_provider(provider: &str, engine: &str, url: &str) -> Result<String, String> {
    let provider = normalize_database_provider(Some(provider))?;
    match (provider.as_str(), engine) {
        ("neon", "postgres") => ensure_postgres_tls(&provider, url),
        ("neon", _) => Err("neon requires a postgres:// or postgresql:// URL".to_string()),
        ("planetscale", "mysql") => ensure_mysql_tls(&provider, url),
        ("planetscale", _) => Err("planetscale requires a mysql:// URL".to_string()),
        ("aws-rds" | "aws-aurora" | "azure-flexible-server" | "gcp-cloud-sql" | "digitalocean", "postgres") => {
            ensure_postgres_tls(&provider, url)
        }
        ("aws-rds" | "aws-aurora" | "azure-flexible-server" | "gcp-cloud-sql" | "digitalocean", "mysql") => {
            ensure_mysql_tls(&provider, url)
        }
        ("generic", _) => Ok(url.to_string()),
        (_, _) => Err(format!("provider {provider} does not support {engine} URLs")),
    }
}

/// Apply provider validation and TLS defaults to an external cache URL.
///
/// `scheme` is the parsed URL scheme (`redis` or `rediss`).
pub fn apply_cache_provider(provider: &str, scheme: &str, url: &str) -> Result<String, String> {
    let provider = normalize_cache_provider(Some(provider))?;
    match (provider.as_str(), scheme) {
        ("upstash" | "azure-redis", "rediss") => Ok(url.to_string()),
        ("upstash", _) => Err("upstash requires a rediss:// URL with TLS".to_string()),
        ("azure-redis", _) => Err("azure-redis requires a rediss:// URL with TLS".to_string()),
        ("aws-elasticache" | "gcp-memorystore" | "digitalocean" | "generic", "redis" | "rediss") => Ok(url.to_string()),
        (_, _) => Err(format!("provider {provider} requires a redis:// or rediss:// URL")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_database_provider_names() {
        assert_eq!(normalize_database_provider(None).unwrap(), "generic");
        assert_eq!(normalize_database_provider(Some("RDS")).unwrap(), "aws-rds");
        assert_eq!(normalize_database_provider(Some("aurora")).unwrap(), "aws-aurora");
        assert_eq!(normalize_database_provider(Some("Neon")).unwrap(), "neon");
        assert_eq!(
            normalize_database_provider(Some("planet-scale")).unwrap(),
            "planetscale"
        );
        assert_eq!(
            normalize_database_provider(Some("azure")).unwrap(),
            "azure-flexible-server"
        );
        assert_eq!(normalize_database_provider(Some("cloud-sql")).unwrap(), "gcp-cloud-sql");
        assert_eq!(
            normalize_database_provider(Some("digital-ocean")).unwrap(),
            "digitalocean"
        );
        assert!(
            normalize_database_provider(Some("oracle"))
                .unwrap_err()
                .contains("provider must be")
        );
    }

    #[test]
    fn normalizes_cache_provider_names() {
        assert_eq!(normalize_cache_provider(None).unwrap(), "generic");
        assert_eq!(
            normalize_cache_provider(Some("elasticache")).unwrap(),
            "aws-elasticache"
        );
        assert_eq!(normalize_cache_provider(Some("Upstash")).unwrap(), "upstash");
        assert_eq!(normalize_cache_provider(Some("azure")).unwrap(), "azure-redis");
        assert_eq!(
            normalize_cache_provider(Some("memorystore")).unwrap(),
            "gcp-memorystore"
        );
        assert_eq!(normalize_cache_provider(Some("digital-ocean")).unwrap(), "digitalocean");
        assert!(normalize_cache_provider(Some("oracle-cache")).is_err());
    }

    #[test]
    fn provider_defaults_add_tls_to_database_urls() {
        assert_eq!(
            apply_database_provider("neon", "postgres", "postgres://u:p@ep-x.neon.tech/app").unwrap(),
            "postgres://u:p@ep-x.neon.tech/app?sslmode=require"
        );
        assert_eq!(
            apply_database_provider(
                "aws-rds",
                "mysql",
                "mysql://u:p@rds.example.com/app?ssl-mode=VERIFY_IDENTITY"
            )
            .unwrap(),
            "mysql://u:p@rds.example.com/app?ssl-mode=VERIFY_IDENTITY"
        );
        assert_eq!(
            apply_database_provider(
                "aws-aurora",
                "postgres",
                "postgres://u:p@aurora.example.com/app?application_name=api"
            )
            .unwrap(),
            "postgres://u:p@aurora.example.com/app?application_name=api&sslmode=require"
        );
        assert_eq!(
            apply_database_provider("planetscale", "mysql", "mysql://u:p@aws.connect.psdb.cloud/app").unwrap(),
            "mysql://u:p@aws.connect.psdb.cloud/app?ssl-mode=REQUIRED"
        );
        assert_eq!(
            apply_database_provider("azure", "postgres", "postgres://u:p@db.postgres.database.azure.com/app").unwrap(),
            "postgres://u:p@db.postgres.database.azure.com/app?sslmode=require"
        );
        assert_eq!(
            apply_database_provider("gcp-cloud-sql", "mysql", "mysql://u:p@10.0.0.7/app").unwrap(),
            "mysql://u:p@10.0.0.7/app?ssl-mode=REQUIRED"
        );
        assert_eq!(
            apply_database_provider("digitalocean", "postgres", "postgres://u:p@db.ondigitalocean.com/app").unwrap(),
            "postgres://u:p@db.ondigitalocean.com/app?sslmode=require"
        );
    }

    #[test]
    fn provider_rejects_plaintext_and_mismatched_database_urls() {
        assert!(
            apply_database_provider("neon", "postgres", "postgres://u:p@ep-x.neon.tech/app?sslmode=disable")
                .unwrap_err()
                .contains("requires TLS")
        );
        assert!(
            apply_database_provider("planetscale", "mysql", "mysql://u:p@psdb.cloud/app?ssl-mode=DISABLED")
                .unwrap_err()
                .contains("requires TLS")
        );
        assert!(
            apply_database_provider("neon", "mysql", "mysql://u:p@db/app")
                .unwrap_err()
                .contains("postgres")
        );
        assert!(
            apply_database_provider("planetscale", "postgres", "postgres://u:p@db/app")
                .unwrap_err()
                .contains("mysql")
        );
        assert_eq!(
            apply_database_provider("generic", "postgres", "postgres://u:p@db/app").unwrap(),
            "postgres://u:p@db/app"
        );
    }

    #[test]
    fn provider_defaults_validate_cache_tls() {
        assert_eq!(
            apply_cache_provider("aws-elasticache", "redis", "redis://cache.example.com:6379/0").unwrap(),
            "redis://cache.example.com:6379/0"
        );
        assert_eq!(
            apply_cache_provider("upstash", "rediss", "rediss://:pw@cache.upstash.io:6379/0").unwrap(),
            "rediss://:pw@cache.upstash.io:6379/0"
        );
        assert!(
            apply_cache_provider("upstash", "redis", "redis://:pw@cache.upstash.io:6379/0")
                .unwrap_err()
                .contains("rediss://")
        );
        assert_eq!(
            apply_cache_provider(
                "azure-redis",
                "rediss",
                "rediss://:pw@cache.redis.cache.windows.net:6380/0"
            )
            .unwrap(),
            "rediss://:pw@cache.redis.cache.windows.net:6380/0"
        );
        assert!(
            apply_cache_provider(
                "azure-redis",
                "redis",
                "redis://:pw@cache.redis.cache.windows.net:6379/0"
            )
            .unwrap_err()
            .contains("rediss://")
        );
        assert_eq!(
            apply_cache_provider("gcp-memorystore", "redis", "redis://10.0.0.3:6379").unwrap(),
            "redis://10.0.0.3:6379"
        );
        assert_eq!(
            apply_cache_provider("digitalocean", "rediss", "rediss://:pw@db.ondigitalocean.com:25061/0").unwrap(),
            "rediss://:pw@db.ondigitalocean.com:25061/0"
        );
    }
}
