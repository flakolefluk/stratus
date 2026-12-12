//! Valkey cache stats and flush through the running pod.

use tokio::io::AsyncReadExt;

use k8s_openapi::api::core::v1::Pod;
use kube::api::{Api, AttachParams, ListParams};

pub struct ValkeyTarget {
    client: kube::Client,
    namespace: String,
}

impl ValkeyTarget {
    pub async fn connect(namespace: impl Into<String>) -> Result<Self, kube::Error> {
        Ok(Self {
            client: kube::Client::try_default().await?,
            namespace: namespace.into(),
        })
    }

    /// Use an already-resolved client and namespace (multi-cluster routing).
    pub fn with_client(client: kube::Client, namespace: impl Into<String>) -> Self {
        Self {
            client,
            namespace: namespace.into(),
        }
    }

    async fn exec(&self, cache: &str, args: &[&str]) -> Result<String, String> {
        let pods: Api<Pod> = Api::namespaced(self.client.clone(), &self.namespace);
        let list = pods
            .list(&ListParams::default().labels(&format!("stratus.dev/cache={cache}")))
            .await
            .map_err(|error| error.to_string())?;

        let pod = list
            .items
            .into_iter()
            .find(|pod| pod.status.as_ref().and_then(|status| status.phase.as_deref()) == Some("Running"))
            .and_then(|pod| pod.metadata.name)
            .ok_or_else(|| format!("cache {cache} has no running pod (it may be asleep)"))?;

        let mut attached = pods
            .exec(
                &pod,
                args.to_vec(),
                &AttachParams {
                    container: Some("valkey".to_string()),
                    stdout: true,
                    stderr: true,
                    ..Default::default()
                },
            )
            .await
            .map_err(|error| error.to_string())?;

        let status = attached.take_status();
        let mut stdout = String::new();
        if let Some(mut reader) = attached.stdout() {
            reader
                .read_to_string(&mut stdout)
                .await
                .map_err(|error| error.to_string())?;
        }
        let mut stderr = String::new();
        if let Some(mut reader) = attached.stderr() {
            reader
                .read_to_string(&mut stderr)
                .await
                .map_err(|error| error.to_string())?;
        }
        let exit = match status {
            Some(status) => status
                .await
                .and_then(|status| status.status)
                .unwrap_or_else(|| "Success".to_string()),
            None => "Success".to_string(),
        };
        attached.join().await.map_err(|error| error.to_string())?;

        if exit != "Success" {
            return Err(format!("valkey-cli failed: {stderr}"));
        }

        Ok(stdout)
    }

    pub async fn stats(&self, cache: &str) -> Result<serde_json::Value, String> {
        let info = self.exec(cache, &["valkey-cli", "INFO"]).await?;

        let field = |name: &str| {
            info.lines()
                .find_map(|line| line.strip_prefix(&format!("{name}:")))
                .map(str::trim)
                .map(ToString::to_string)
        };

        let number = |name: &str| field(name).and_then(|value| value.parse::<u64>().ok()).unwrap_or(0);
        let db0 = field("db0");
        let keys = db0
            .as_deref()
            .and_then(|line| line.split(',').find_map(|part| part.strip_prefix("keys=")))
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(0);

        Ok(serde_json::json!({
            "memory_human": field("used_memory_human"),
            "memory_bytes": number("used_memory"),
            "keys": keys,
            "connected_clients": number("connected_clients"),
            "commands_processed": number("total_commands_processed"),
            "keyspace_hits": number("keyspace_hits"),
            "keyspace_misses": number("keyspace_misses"),
            "uptime_seconds": number("uptime_in_seconds"),
        }))
    }

    pub async fn flush(&self, cache: &str) -> Result<(), String> {
        self.exec(cache, &["valkey-cli", "FLUSHDB"]).await?;

        crate::services::audit::record("cache.flushed", "cache", cache, serde_json::json!({})).await;

        Ok(())
    }

    /// Scan up to `limit` keys matching `pattern` with their type and TTL.
    pub async fn keys(&self, cache: &str, pattern: &str, limit: usize) -> Result<Vec<serde_json::Value>, String> {
        let limit = limit.clamp(1, 200).to_string();
        let script = "n=0\n\
            valkey-cli --scan --pattern \"$1\" | while IFS= read -r key; do\n\
              [ \"$n\" -ge \"$2\" ] && break\n\
              printf '%s|%s|%s\\n' \"$key\" \"$(valkey-cli TYPE \"$key\")\" \"$(valkey-cli TTL \"$key\")\"\n\
              n=$((n+1))\n\
            done";

        let output = self.exec(cache, &["sh", "-c", script, "sh", pattern, &limit]).await?;

        Ok(parse_keys(&output))
    }

    /// Read a key's type, TTL, and a bounded value preview.
    pub async fn value(&self, cache: &str, key: &str) -> Result<serde_json::Value, String> {
        let script = "type=$(valkey-cli TYPE \"$1\")\n\
            ttl=$(valkey-cli TTL \"$1\")\n\
            case \"$type\" in\n\
              string) value=$(valkey-cli GET \"$1\") ;;\n\
              hash) value=$(valkey-cli HGETALL \"$1\") ;;\n\
              list) value=$(valkey-cli LRANGE \"$1\" 0 49) ;;\n\
              set) value=$(valkey-cli SRANDMEMBER \"$1\" 50) ;;\n\
              zset) value=$(valkey-cli ZRANGE \"$1\" 0 49 WITHSCORES) ;;\n\
              *) value=\"\" ;;\n\
            esac\n\
            printf '%s\\n%s\\n%s' \"$type\" \"$ttl\" \"$value\"";

        let output = self.exec(cache, &["sh", "-c", script, "sh", key]).await?;

        Ok(parse_value(key, &output))
    }

    /// Delete up to `limit` keys matching `pattern`. Returns the count and
    /// whether more matching keys remain.
    pub async fn delete_pattern(&self, cache: &str, pattern: &str, limit: usize) -> Result<serde_json::Value, String> {
        let limit = limit.clamp(1, 1000).to_string();
        let script = "deleted=$(valkey-cli --scan --pattern \"$1\" | head -n \"$2\" | \
            xargs -r valkey-cli DEL | awk '{s+=$1} END {print s+0}')\n\
            remaining=$(valkey-cli --scan --pattern \"$1\" | head -n 1 | wc -l)\n\
            printf '%s %s' \"$deleted\" \"$remaining\"";
        let output = self.exec(cache, &["sh", "-c", script, "sh", pattern, &limit]).await?;
        let (deleted, more) = parse_delete_result(&output);

        crate::services::audit::record(
            "cache.pattern_deleted",
            "cache",
            cache,
            serde_json::json!({ "pattern": pattern, "deleted": deleted, "more": more }),
        )
        .await;

        Ok(serde_json::json!({
            "cache": cache,
            "pattern": pattern,
            "deleted": deleted,
            "more": more,
        }))
    }

    /// Delete one key from the cache; returns whether it existed.
    pub async fn delete_key(&self, cache: &str, key: &str) -> Result<bool, String> {
        let output = self.exec(cache, &["valkey-cli", "DEL", key]).await?;
        let deleted = output.trim().parse::<u64>().unwrap_or(0) > 0;

        crate::services::audit::record(
            "cache.key_deleted",
            "cache",
            cache,
            serde_json::json!({ "key": key, "deleted": deleted }),
        )
        .await;

        Ok(deleted)
    }
}

/// Parse `key|type|ttl` lines from the scan script.
pub fn parse_value(key: &str, output: &str) -> serde_json::Value {
    let mut lines = output.splitn(3, '\n');
    let kind = lines.next().unwrap_or("none").trim();
    let ttl = lines
        .next()
        .and_then(|ttl| ttl.trim().parse::<i64>().ok())
        .unwrap_or(-2);
    let value = lines.next().unwrap_or_default();
    let truncated = value.chars().count() > 16_384;
    let preview = value.chars().take(16_384).collect::<String>();

    serde_json::json!({
        "key": key,
        "type": kind,
        "ttl_seconds": ttl,
        "exists": kind != "none",
        "truncated": truncated,
        "value": preview,
    })
}

pub fn parse_delete_result(output: &str) -> (u64, bool) {
    let mut parts = output.split_whitespace();
    let deleted = parts.next().and_then(|value| value.parse::<u64>().ok()).unwrap_or(0);
    let more = parts.next().and_then(|value| value.parse::<u64>().ok()).unwrap_or(0) > 0;

    (deleted, more)
}

pub fn parse_keys(output: &str) -> Vec<serde_json::Value> {
    output
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, '|');
            let key = parts.next()?.trim();
            let kind = parts.next()?.trim();
            let ttl = parts.next()?.trim().parse::<i64>().unwrap_or(-1);

            (!key.is_empty()).then(|| {
                serde_json::json!({
                    "key": key,
                    "type": kind,
                    "ttl_seconds": ttl,
                })
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_info_fields_from_text() {
        let info = "# Server\r\nuptime_in_seconds:42\r\nused_memory_human:1.2M\r\ndb0:keys=3,expires=1\r\n";
        let db0 = info
            .lines()
            .find_map(|line| line.strip_prefix("db0:"))
            .and_then(|line| line.split(',').find_map(|part| part.strip_prefix("keys=")))
            .and_then(|value| value.parse::<u64>().ok());

        assert_eq!(db0, Some(3));
    }

    #[test]
    fn parses_key_values() {
        let value = super::parse_value("user:1", "string\n120\nalice");
        assert_eq!(value["type"], "string");
        assert_eq!(value["ttl_seconds"], 120);
        assert_eq!(value["value"], "alice");
        assert_eq!(value["exists"], true);

        let missing = super::parse_value("none:1", "none\n-2\n");
        assert_eq!(missing["exists"], false);
    }

    #[test]
    fn parses_pattern_delete_counts() {
        assert_eq!(super::parse_delete_result("12 0\n"), (12, false));
        assert_eq!(super::parse_delete_result("500 1"), (500, true));
        assert_eq!(super::parse_delete_result(""), (0, false));
    }

    #[test]
    fn parses_scan_lines_into_keys() {
        let keys = super::parse_keys("user:1|string|120\ncart:9|hash|-1\nbroken\n");

        assert_eq!(keys.len(), 2);
        assert_eq!(keys[0]["key"], "user:1");
        assert_eq!(keys[0]["type"], "string");
        assert_eq!(keys[0]["ttl_seconds"], 120);
        assert_eq!(keys[1]["ttl_seconds"], -1);
    }
}
