//! Managed-resource connection variables.
//!
//! Stratus always injects `DATABASE_URL` / `REDIS_URL`. Laravel PHP also reads
//! Laravel's native `DB_*` and `REDIS_*` names, so the resource env layer emits
//! both. These helpers are pure so the operator, the control plane, and preview
//! database branches derive the same aliases.

use std::collections::BTreeMap;

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let Ok(byte) = u8::from_str_radix(&value[index + 1..index + 3], 16)
        {
            decoded.push(byte);
            index += 3;
            continue;
        }
        decoded.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

struct ParsedUrl {
    scheme: String,
    username: Option<String>,
    password: Option<String>,
    host: String,
    port: Option<u16>,
    path: String,
}

fn parse_url(url: &str) -> Option<ParsedUrl> {
    let url = url.trim();
    let (scheme, rest) = url.split_once("://")?;
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    if authority.is_empty() {
        return None;
    }

    let (userinfo, hostport) = match authority.rsplit_once('@') {
        Some((userinfo, hostport)) => (Some(userinfo), hostport),
        None => (None, authority),
    };
    let (username, password) = match userinfo {
        Some(userinfo) => match userinfo.split_once(':') {
            Some((username, password)) => (
                (!username.is_empty()).then(|| percent_decode(username)),
                Some(percent_decode(password)),
            ),
            None => ((!userinfo.is_empty()).then(|| percent_decode(userinfo)), None),
        },
        None => (None, None),
    };

    let (host, port) = if let Some(rest) = hostport.strip_prefix('[') {
        let (host, after) = rest.split_once(']')?;
        let port = after.strip_prefix(':').and_then(|port| port.parse::<u16>().ok());
        (host.to_string(), port)
    } else {
        match hostport.rsplit_once(':') {
            Some((host, port)) if port.chars().all(|character| character.is_ascii_digit()) && !port.is_empty() => {
                (host.to_string(), port.parse::<u16>().ok())
            }
            _ => (hostport.to_string(), None),
        }
    };
    if host.is_empty() {
        return None;
    }

    Some(ParsedUrl {
        scheme: scheme.to_ascii_lowercase(),
        username,
        password,
        host,
        port,
        path: path.to_string(),
    })
}

/// Laravel `DB_*` aliases derived from a `DATABASE_URL`.
///
/// Postgres maps to `pgsql` (Laravel's connection name) and MySQL/MariaDB to
/// `mysql`. `DATABASE_URL` is left to the caller so it can be kept alongside.
pub fn database_env_aliases(url: &str) -> BTreeMap<String, String> {
    let Some(parsed) = parse_url(url) else {
        return BTreeMap::new();
    };
    let (connection, default_port) = match parsed.scheme.as_str() {
        "postgres" | "postgresql" => ("pgsql", 5432),
        "mysql" | "mariadb" => ("mysql", 3306),
        _ => return BTreeMap::new(),
    };

    let database = parsed
        .path
        .trim_start_matches('/')
        .split('/')
        .next()
        .unwrap_or_default();
    let mut aliases = BTreeMap::from([
        ("DB_CONNECTION".to_string(), connection.to_string()),
        ("DB_HOST".to_string(), parsed.host),
        ("DB_PORT".to_string(), parsed.port.unwrap_or(default_port).to_string()),
    ]);
    if !database.is_empty() {
        aliases.insert("DB_DATABASE".to_string(), percent_decode(database));
    }
    if let Some(username) = parsed.username {
        aliases.insert("DB_USERNAME".to_string(), username);
    }
    if let Some(password) = parsed.password {
        aliases.insert("DB_PASSWORD".to_string(), password);
    }
    aliases
}

/// Laravel `REDIS_*` aliases derived from a `REDIS_URL`.
///
/// `REDIS_DB` follows the URL path (default `0`); `REDIS_CACHE_DB` uses `1`
/// for the default database so the cache and queue/session stores do not share
/// keys, matching Laravel's own defaults.
pub fn redis_env_aliases(url: &str) -> BTreeMap<String, String> {
    let Some(parsed) = parse_url(url) else {
        return BTreeMap::new();
    };
    if !matches!(parsed.scheme.as_str(), "redis" | "rediss") {
        return BTreeMap::new();
    }

    let database = parsed
        .path
        .trim_start_matches('/')
        .split('/')
        .next()
        .unwrap_or_default();
    let database = if database.is_empty() { "0" } else { database };
    let cache_database = if database == "0" { "1" } else { database };

    let mut aliases = BTreeMap::from([
        ("REDIS_HOST".to_string(), parsed.host),
        ("REDIS_PORT".to_string(), parsed.port.unwrap_or(6379).to_string()),
        ("REDIS_DB".to_string(), database.to_string()),
        ("REDIS_CACHE_DB".to_string(), cache_database.to_string()),
    ]);
    if let Some(password) = parsed.password {
        aliases.insert("REDIS_PASSWORD".to_string(), password);
    }
    aliases
}

fn sync_aliases(
    env: &mut BTreeMap<String, String>,
    previous: &BTreeMap<String, String>,
    next: &BTreeMap<String, String>,
) {
    for (key, value) in next {
        let untouched = !env.contains_key(key) || env.get(key) == previous.get(key);
        if untouched {
            env.insert(key.clone(), value.clone());
        }
    }
}

/// Refresh derived aliases after a `DATABASE_URL` changes (preview branches).
///
/// Keys the user set explicitly are preserved; keys that are absent or still
/// hold the previous derived value are updated.
pub fn sync_database_aliases(env: &mut BTreeMap<String, String>, previous_url: Option<&str>, new_url: &str) {
    let previous = previous_url.map(database_env_aliases).unwrap_or_default();
    let next = database_env_aliases(new_url);
    sync_aliases(env, &previous, &next);
}

/// Runtime-aware variant of [`sync_database_aliases`].
///
/// Laravel Go reads `DB_CONNECTION` as a named connection lookup, while the
/// shared Laravel aliases emit the PHP connection name (`pgsql`/`mysql`).
/// Keep it empty (unless the app set it explicitly) so Go stays on the
/// embedded `DATABASE_URL` connection.
pub fn sync_database_aliases_for_runtime(
    runtime: &str,
    env: &mut BTreeMap<String, String>,
    previous_url: Option<&str>,
    new_url: &str,
) {
    let previous = previous_url.map(database_env_aliases).unwrap_or_default();
    let mut next = database_env_aliases(new_url);

    if crate::RuntimeKind::parse(runtime) == Some(crate::RuntimeKind::LaravelGo) {
        next.remove("DB_CONNECTION");
        let had_derived_connection = previous
            .get("DB_CONNECTION")
            .is_some_and(|value| env.get("DB_CONNECTION") == Some(value));
        if had_derived_connection {
            env.insert("DB_CONNECTION".to_string(), String::new());
        }
        env.entry("DB_CONNECTION".to_string()).or_insert_with(String::new);
    }

    sync_aliases(env, &previous, &next);
}

/// Refresh derived `REDIS_*` aliases after a `REDIS_URL` changes.
pub fn sync_redis_aliases(env: &mut BTreeMap<String, String>, previous_url: Option<&str>, new_url: &str) {
    let previous = previous_url.map(redis_env_aliases).unwrap_or_default();
    let next = redis_env_aliases(new_url);
    sync_aliases(env, &previous, &next);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn postgres_url_maps_to_laravel_db_aliases() {
        let aliases = database_env_aliases("postgres://stratus:p%40ss@db.default.svc.cluster.local:5432/stratus");

        assert_eq!(aliases.get("DB_CONNECTION").map(String::as_str), Some("pgsql"));
        assert_eq!(
            aliases.get("DB_HOST").map(String::as_str),
            Some("db.default.svc.cluster.local")
        );
        assert_eq!(aliases.get("DB_PORT").map(String::as_str), Some("5432"));
        assert_eq!(aliases.get("DB_DATABASE").map(String::as_str), Some("stratus"));
        assert_eq!(aliases.get("DB_USERNAME").map(String::as_str), Some("stratus"));
        assert_eq!(aliases.get("DB_PASSWORD").map(String::as_str), Some("p@ss"));
    }

    #[test]
    fn mysql_url_uses_the_mysql_connection_and_default_port() {
        let aliases = database_env_aliases("mysql://root:secret@mysql.example.test/app");

        assert_eq!(aliases.get("DB_CONNECTION").map(String::as_str), Some("mysql"));
        assert_eq!(aliases.get("DB_PORT").map(String::as_str), Some("3306"));
        assert_eq!(aliases.get("DB_DATABASE").map(String::as_str), Some("app"));
    }

    #[test]
    fn non_database_urls_have_no_aliases() {
        assert!(database_env_aliases("sqlite:///tmp/app.sqlite").is_empty());
        assert!(database_env_aliases("not a url").is_empty());
        assert!(redis_env_aliases("postgres://u:p@db/app").is_empty());
    }

    #[test]
    fn redis_url_maps_to_laravel_redis_aliases() {
        let aliases = redis_env_aliases("redis://:pass@valkey.default.svc.cluster.local:6379/2");

        assert_eq!(
            aliases.get("REDIS_HOST").map(String::as_str),
            Some("valkey.default.svc.cluster.local")
        );
        assert_eq!(aliases.get("REDIS_PORT").map(String::as_str), Some("6379"));
        assert_eq!(aliases.get("REDIS_PASSWORD").map(String::as_str), Some("pass"));
        assert_eq!(aliases.get("REDIS_DB").map(String::as_str), Some("2"));
        assert_eq!(aliases.get("REDIS_CACHE_DB").map(String::as_str), Some("2"));
    }

    #[test]
    fn redis_default_database_keeps_cache_on_db_one() {
        let aliases = redis_env_aliases("redis://valkey.default.svc.cluster.local:6379");

        assert_eq!(aliases.get("REDIS_DB").map(String::as_str), Some("0"));
        assert_eq!(aliases.get("REDIS_CACHE_DB").map(String::as_str), Some("1"));
        assert!(!aliases.contains_key("REDIS_PASSWORD"));
    }

    #[test]
    fn sync_updates_derived_aliases_but_keeps_explicit_overrides() {
        let old_url = "postgres://stratus:old@base.default.svc.cluster.local:5432/siren";
        let new_url = "postgres://stratus:old@base.default.svc.cluster.local:5432/siren_branch_1";
        let mut env = std::collections::BTreeMap::from([
            ("DATABASE_URL".to_string(), old_url.to_string()),
            ("DB_HOST".to_string(), "custom-db.example.test".to_string()),
        ]);
        sync_database_aliases(&mut env, None, old_url);
        assert_eq!(env.get("DB_DATABASE").map(String::as_str), Some("siren"));
        assert_eq!(env.get("DB_HOST").map(String::as_str), Some("custom-db.example.test"));

        sync_database_aliases(&mut env, Some(old_url), new_url);
        assert_eq!(env.get("DB_DATABASE").map(String::as_str), Some("siren_branch_1"));
        assert_eq!(env.get("DB_HOST").map(String::as_str), Some("custom-db.example.test"));
    }

    #[test]
    fn go_preview_aliases_keep_db_connection_empty() {
        let old_url = "postgres://stratus:first@old.default.svc.cluster.local:5432/app_pr_1";
        let new_url = "postgres://stratus:second@new.default.svc.cluster.local:5432/app_pr_1_next";
        let mut env = BTreeMap::from([("DB_CONNECTION".to_string(), String::new())]);

        sync_database_aliases_for_runtime("laravel-go", &mut env, None, old_url);
        assert_eq!(env.get("DB_CONNECTION").map(String::as_str), Some(""));
        assert_eq!(env.get("DB_DATABASE").map(String::as_str), Some("app_pr_1"));

        sync_database_aliases_for_runtime("laravel-go", &mut env, Some(old_url), new_url);
        assert_eq!(env.get("DB_CONNECTION").map(String::as_str), Some(""));
        assert_eq!(env.get("DB_DATABASE").map(String::as_str), Some("app_pr_1_next"));
        assert_eq!(env.get("DB_PASSWORD").map(String::as_str), Some("second"));
    }

    #[test]
    fn go_preview_resets_derived_php_connection_and_keeps_explicit_named_connection() {
        let old_url = "postgres://stratus:first@old.default.svc.cluster.local:5432/app_pr_1";
        let new_url = "postgres://stratus:second@new.default.svc.cluster.local:5432/app_pr_1_next";

        let mut env = BTreeMap::from([("DB_CONNECTION".to_string(), "pgsql".to_string())]);
        sync_database_aliases_for_runtime("laravel-go", &mut env, Some(old_url), new_url);
        assert_eq!(env.get("DB_CONNECTION").map(String::as_str), Some(""));
        assert_eq!(
            env.get("DB_HOST").map(String::as_str),
            Some("new.default.svc.cluster.local")
        );

        let mut explicit = BTreeMap::from([("DB_CONNECTION".to_string(), "reporting".to_string())]);
        sync_database_aliases_for_runtime("laravel-go", &mut explicit, Some(old_url), new_url);
        assert_eq!(explicit.get("DB_CONNECTION").map(String::as_str), Some("reporting"));
    }

    #[test]
    fn php_preview_aliases_still_use_pgsql_connection() {
        let url = "postgres://stratus:secret@db.default.svc.cluster.local:5432/app_pr_2";
        let mut env = BTreeMap::new();
        sync_database_aliases_for_runtime("php-laravel", &mut env, None, url);
        assert_eq!(env.get("DB_CONNECTION").map(String::as_str), Some("pgsql"));
        assert_eq!(env.get("DB_DATABASE").map(String::as_str), Some("app_pr_2"));
    }
}
