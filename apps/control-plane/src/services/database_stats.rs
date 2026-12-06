//! Live PostgreSQL statistics through `psql` in the database pod.

use tokio::io::AsyncReadExt;

use k8s_openapi::api::core::v1::Pod;
use kube::api::{Api, AttachParams, ListParams};

pub const STATS_SQL: &str = "select current_database(), \
     pg_database_size(current_database()), \
     (select count(*) from pg_stat_activity where datname = current_database()), \
     (select count(*) from pg_stat_activity where datname = current_database() and state = 'active'), \
     (select count(*) from information_schema.tables where table_schema = 'public'), \
     coalesce((select round(100.0 * blks_hit / nullif(blks_hit + blks_read, 0), 2) from pg_stat_database where datname = current_database()), 0), \
     extract(epoch from (now() - pg_postmaster_start_time()))::bigint, \
     (select count(*) from pg_stat_replication), \
     (select coalesce(max(pg_wal_lsn_diff(pg_current_wal_lsn(), replay_lsn)), 0)::bigint from pg_stat_replication)";

pub fn parse_stats(line: &str) -> serde_json::Value {
    let parts = line.trim().split('|').collect::<Vec<_>>();
    let value = |index: usize| parts.get(index).map(|part| part.trim()).unwrap_or("");

    serde_json::json!({
        "database": value(0),
        "size_bytes": value(1).parse::<u64>().unwrap_or(0),
        "connections": value(2).parse::<u64>().unwrap_or(0),
        "active_connections": value(3).parse::<u64>().unwrap_or(0),
        "tables": value(4).parse::<u64>().unwrap_or(0),
        "cache_hit_percent": value(5).parse::<f64>().unwrap_or(0.0),
        "uptime_seconds": value(6).parse::<i64>().unwrap_or(0),
        "replicas": value(7).parse::<u64>().unwrap_or(0),
        "replica_lag_bytes": value(8).parse::<i64>().unwrap_or(0),
    })
}

pub struct DatabaseStats {
    client: kube::Client,
    namespace: String,
}

impl DatabaseStats {
    pub async fn connect(namespace: impl Into<String>) -> Result<Self, kube::Error> {
        Ok(Self {
            client: kube::Client::try_default().await?,
            namespace: namespace.into(),
        })
    }

    pub async fn stats(&self, database: &str) -> Result<serde_json::Value, String> {
        let pods: Api<Pod> = Api::namespaced(self.client.clone(), &self.namespace);
        let list = pods
            .list(&ListParams::default().labels(&format!("stratus.dev/database={database}")))
            .await
            .map_err(|error| error.to_string())?;

        let pod = list
            .items
            .into_iter()
            .find(|pod| pod.status.as_ref().and_then(|status| status.phase.as_deref()) == Some("Running"))
            .and_then(|pod| pod.metadata.name)
            .ok_or_else(|| format!("database {database} has no running pod (it may be asleep)"))?;

        let mut attached = pods
            .exec(
                &pod,
                vec![
                    "psql".to_string(),
                    "-U".to_string(),
                    "stratus".to_string(),
                    "-d".to_string(),
                    "stratus".to_string(),
                    "-tAc".to_string(),
                    STATS_SQL.to_string(),
                ],
                &AttachParams {
                    container: Some("postgres".to_string()),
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
            return Err(format!("psql failed: {stderr}"));
        }

        Ok(parse_stats(&stdout))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pipe_separated_stats() {
        let stats = parse_stats("stratus|1048576|3|1|7|98.5|3600|1|512");

        assert_eq!(stats["database"], "stratus");
        assert_eq!(stats["size_bytes"], 1_048_576);
        assert_eq!(stats["connections"], 3);
        assert_eq!(stats["active_connections"], 1);
        assert_eq!(stats["tables"], 7);
        assert_eq!(stats["cache_hit_percent"], 98.5);
        assert_eq!(stats["uptime_seconds"], 3600);
        assert_eq!(stats["replicas"], 1);
        assert_eq!(stats["replica_lag_bytes"], 512);
    }
}
