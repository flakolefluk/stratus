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
}
