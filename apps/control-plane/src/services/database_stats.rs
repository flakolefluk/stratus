//! Live database statistics through `psql`/`mysql` in the database pod.

use std::collections::HashMap;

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

/// One pipe-joined row so the shared `parse_stats` can read it.
pub const MYSQL_STATS_SQL: &str = "select concat_ws('|', database(), \
     coalesce((select sum(data_length + index_length) from information_schema.tables where table_schema = database()), 0), \
     (select count(*) from information_schema.processlist where db = database()), \
     (select count(*) from information_schema.processlist where db = database() and command <> 'Sleep'), \
     (select count(*) from information_schema.tables where table_schema = database()), \
     coalesce(round(100 * (1 - max(case when variable_name='Innodb_buffer_pool_reads' then variable_value end) / \
       nullif(max(case when variable_name='Innodb_buffer_pool_read_requests' then variable_value end), 0)), 2), 0), \
     coalesce(max(case when variable_name='Uptime' then variable_value end), 0), 0, 0) \
     from performance_schema.global_status";

pub const MYSQL_TABLES_SQL: &str = "select concat_ws('|', table_schema, table_name, coalesce(table_rows, 0), \
     coalesce(data_length + index_length, 0), \
     concat(round(coalesce(data_length + index_length, 0) / 1024 / 1024, 1), ' MB')) \
     from information_schema.tables where table_schema = database() \
     order by coalesce(data_length + index_length, 0) desc limit 50";

pub const MYSQL_ACTIVITY_SQL: &str = "select concat_ws(char(31), id, coalesce(host, ''), command, coalesce(state, ''), \
     left(coalesce(info, ''), 200), coalesce(time, 0)) \
     from information_schema.processlist \
     where db = database() and id <> connection_id() \n     order by time desc limit 50";

pub fn mysql_slow_queries_sql(limit: u32) -> String {
    let limit = limit.clamp(1, 100);
    format!(
        "select coalesce(json_arrayagg(json_object(\
           'queryid', digest, \
           'calls', count_star, \
           'total_ms', round(sum_timer_wait / 1000000000, 1), \
           'mean_ms', round(avg_timer_wait / 1000000000, 2), \
           'rows', sum_rows_examined, \
           'query', left(digest_text, 500))), json_array()) \
         from (select digest, count_star, sum_timer_wait, avg_timer_wait, sum_rows_examined, digest_text \
               from performance_schema.events_statements_summary_by_digest \
               where digest_text is not null and digest_text not like '%performance_schema%' \
               order by sum_timer_wait desc limit {limit}) t"
    )
}

pub const EXTENSIONS_SQL: &str = "select extname, extversion from pg_extension order by extname";

pub const ACTIVITY_SQL: &str = "select pid || chr(31) || coalesce(client_addr::text, 'local') || chr(31) || \
     state || chr(31) || coalesce(wait_event_type, '') || chr(31) || \
     coalesce(left(query, 200), '') || chr(31) || \
     extract(epoch from (now() - query_start))::bigint \
     from pg_stat_activity \
     where datname = current_database() and pid <> pg_backend_pid() and state <> 'idle' \
     order by query_start nulls last limit 50";

pub const TABLES_SQL: &str = "select schemaname, relname, n_live_tup, \
     pg_total_relation_size(relid), pg_size_pretty(pg_total_relation_size(relid)) \
     from pg_stat_user_tables order by pg_total_relation_size(relid) desc limit 50";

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

/// Settings that may be changed from the dashboard. Values are validated and
/// the names are taken from this list, never from user input.
pub const PARAMETER_ALLOWLIST: &[&str] = &[
    "work_mem",
    "maintenance_work_mem",
    "effective_cache_size",
    "shared_buffers",
    "max_connections",
    "random_page_cost",
    "checkpoint_completion_target",
    "autovacuum_max_workers",
    "idle_in_transaction_session_timeout",
    "statement_timeout",
];

/// MySQL settings exposed for editing: (name, unit, requires_restart).
pub const MYSQL_PARAMETER_ALLOWLIST: &[(&str, &str, bool)] = &[
    ("max_connections", "", false),
    ("table_open_cache", "", false),
    ("thread_cache_size", "", false),
    ("innodb_buffer_pool_size", "bytes", false),
    ("innodb_log_file_size", "bytes", true),
    ("innodb_io_capacity", "", false),
    ("innodb_flush_log_at_trx_commit", "", false),
    ("long_query_time", "s", false),
    ("slow_query_log", "", false),
];

pub fn validate_mysql_parameter(name: &str, value: &str) -> Result<(), String> {
    let Some((_, _, _)) = MYSQL_PARAMETER_ALLOWLIST
        .iter()
        .find(|(allowed, _, _)| *allowed == name)
    else {
        return Err(format!("parameter {name} is not editable"));
    };
    let value = value.trim();
    if value.is_empty() {
        return Err("value is required".to_string());
    }

    let integer = |min: u64, max: u64| -> Result<(), String> {
        let parsed = value.parse::<u64>().map_err(|_| format!("{name} must be an integer"))?;
        if parsed < min || parsed > max {
            return Err(format!("{name} must be between {min} and {max}"));
        }
        Ok(())
    };

    match name {
        "max_connections" => integer(1, 100_000)?,
        "table_open_cache" => integer(1, 1_000_000)?,
        "thread_cache_size" => integer(0, 10_000)?,
        "innodb_buffer_pool_size" => integer(1_048_576, 68_719_476_736)?,
        "innodb_log_file_size" => integer(1_048_576, 68_719_476_736)?,
        "innodb_io_capacity" => integer(100, 100_000)?,
        "innodb_flush_log_at_trx_commit" => {
            if !matches!(value, "0" | "1" | "2") {
                return Err("innodb_flush_log_at_trx_commit must be 0, 1, or 2".to_string());
            }
        }
        "long_query_time" => {
            let parsed = value
                .parse::<f64>()
                .map_err(|_| "long_query_time must be a number".to_string())?;
            if !(0.0..=3600.0).contains(&parsed) {
                return Err("long_query_time must be between 0 and 3600".to_string());
            }
        }
        "slow_query_log" if !matches!(value.to_ascii_uppercase().as_str(), "ON" | "OFF" | "1" | "0") => {
            return Err("slow_query_log must be ON or OFF".to_string());
        }
        "slow_query_log" => {}
        _ => {}
    }

    Ok(())
}

pub fn requires_restart(name: &str) -> bool {
    matches!(name, "shared_buffers" | "max_connections" | "autovacuum_max_workers")
}

pub fn validate_parameter(name: &str, value: &str) -> Result<(), String> {
    if !PARAMETER_ALLOWLIST.contains(&name) {
        return Err("parameter is not editable".to_string());
    }

    let value = value.trim();
    if value.is_empty() || value.len() > 64 {
        return Err("value must be 1-64 characters".to_string());
    }
    if !value
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '.' | '-' | ' '))
    {
        return Err("value may contain letters, digits, spaces, _, . and -".to_string());
    }

    match name {
        "max_connections" | "autovacuum_max_workers" => {
            let parsed = value.parse::<u32>().map_err(|_| "value must be a positive integer")?;
            if parsed == 0 {
                return Err("value must be greater than zero".to_string());
            }
        }
        "random_page_cost" => {
            let parsed = value.parse::<f64>().map_err(|_| "value must be a number")?;
            if parsed <= 0.0 {
                return Err("value must be greater than zero".to_string());
            }
        }
        "checkpoint_completion_target" => {
            let parsed = value.parse::<f64>().map_err(|_| "value must be a number")?;
            if !(0.0..=1.0).contains(&parsed) {
                return Err("value must be between 0 and 1".to_string());
            }
        }
        _ => {}
    }

    Ok(())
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

    /// Use an already-resolved client and namespace (multi-cluster routing).
    pub fn with_client(client: kube::Client, namespace: impl Into<String>) -> Self {
        Self {
            client,
            namespace: namespace.into(),
        }
    }

    async fn pod(&self, database: &str) -> Result<(Api<Pod>, String), String> {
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

        Ok((pods, pod))
    }

    async fn engine(&self, database: &str) -> Result<String, String> {
        let resources =
            crate::services::resources::ResourceTarget::with_client(self.client.clone(), self.namespace.clone());

        Ok(resources
            .get("Database", "databases", database)
            .await?
            .and_then(|object| {
                object
                    .pointer("/spec/engine")
                    .and_then(|engine| engine.as_str())
                    .map(ToString::to_string)
            })
            .unwrap_or_else(|| "postgres".to_string()))
    }

    async fn query_postgres(&self, database: &str, sql: &str) -> Result<String, String> {
        let (pods, pod) = self.pod(database).await?;
        let attached = pods
            .exec(
                &pod,
                vec![
                    "psql".to_string(),
                    "-U".to_string(),
                    "stratus".to_string(),
                    "-d".to_string(),
                    "stratus".to_string(),
                    "-tAc".to_string(),
                    sql.to_string(),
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

        self.read_attached(attached, "psql").await
    }

    async fn query_mysql(&self, database: &str, sql: &str) -> Result<String, String> {
        self.query_mysql_as(database, "MYSQL_PASSWORD", "stratus", sql).await
    }

    /// Root is needed for `KILL` on another user's connection.
    async fn query_mysql_root(&self, database: &str, sql: &str) -> Result<String, String> {
        self.query_mysql_as(database, "MYSQL_ROOT_PASSWORD", "root", sql).await
    }

    async fn query_mysql_as(
        &self,
        database: &str,
        password_env: &str,
        user: &str,
        sql: &str,
    ) -> Result<String, String> {
        let (pods, pod) = self.pod(database).await?;
        // The SQL travels as `$1` so no quoting is needed; the image ships sh.
        let attached = pods
            .exec(
                &pod,
                vec![
                    "sh".to_string(),
                    "-c".to_string(),
                    format!(
                        "MYSQL_PWD=\"${password_env}\" exec mysql -u{user} -D stratus --batch --skip-column-names --raw -e \"$1\""
                    ),
                    "sh".to_string(),
                    sql.to_string(),
                ],
                &AttachParams {
                    container: Some("mysql".to_string()),
                    stdout: true,
                    stderr: true,
                    ..Default::default()
                },
            )
            .await
            .map_err(|error| error.to_string())?;

        self.read_attached(attached, "mysql").await
    }

    async fn read_attached(&self, mut attached: kube::api::AttachedProcess, tool: &str) -> Result<String, String> {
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
            return Err(format!("{tool} failed: {stderr}"));
        }

        Ok(stdout)
    }

    pub async fn stats(&self, database: &str) -> Result<serde_json::Value, String> {
        let stdout = if self.engine(database).await?.eq_ignore_ascii_case("mysql") {
            self.query_mysql_root(database, MYSQL_STATS_SQL).await?
        } else {
            self.query_postgres(database, STATS_SQL).await?
        };

        Ok(parse_stats(&stdout))
    }

    pub async fn tables(&self, database: &str) -> Result<Vec<serde_json::Value>, String> {
        let stdout = if self.engine(database).await?.eq_ignore_ascii_case("mysql") {
            self.query_mysql(database, MYSQL_TABLES_SQL).await?
        } else {
            self.query_postgres(database, TABLES_SQL).await?
        };

        Ok(parse_tables(&stdout))
    }

    pub async fn activity(&self, database: &str) -> Result<Vec<serde_json::Value>, String> {
        let stdout = if self.engine(database).await?.eq_ignore_ascii_case("mysql") {
            self.query_mysql_root(database, MYSQL_ACTIVITY_SQL).await?
        } else {
            self.query_postgres(database, ACTIVITY_SQL).await?
        };

        Ok(parse_activity(&stdout))
    }

    /// Clear `pg_stat_statements`/performance_schema statement history.
    pub async fn reset_slow_queries(&self, database: &str) -> Result<(), String> {
        if self.engine(database).await?.eq_ignore_ascii_case("mysql") {
            self.query_mysql_root(
                database,
                "truncate performance_schema.events_statements_summary_by_digest",
            )
            .await?;
        } else {
            self.query_postgres(database, "select pg_stat_statements_reset()")
                .await?;
        }

        crate::services::audit::record(
            "database.slow_queries_reset",
            "database",
            database,
            serde_json::json!({}),
        )
        .await;

        Ok(())
    }

    /// Terminate one backend belonging to this database.
    pub async fn terminate(&self, database: &str, pid: i64) -> Result<serde_json::Value, String> {
        if self.engine(database).await?.eq_ignore_ascii_case("mysql") {
            let exists = self
                .query_mysql_root(
                    database,
                    &format!(
                        "select count(*) from information_schema.processlist \
                         where id = {pid} and db = database() and id <> connection_id()"
                    ),
                )
                .await?
                .trim()
                .parse::<u64>()
                .unwrap_or(0);

            if exists == 0 {
                return Err(format!("connection {pid} not found"));
            }
            self.query_mysql_root(database, &format!("kill {pid}")).await?;
        } else {
            let exists = self
                .query_postgres(
                    database,
                    &format!(
                        "select count(*) from pg_stat_activity \
                         where pid = {pid} and datname = current_database() and pid <> pg_backend_pid()"
                    ),
                )
                .await?
                .trim()
                .parse::<u64>()
                .unwrap_or(0);

            if exists == 0 {
                return Err(format!("backend {pid} not found"));
            }

            let terminated = self
                .query_postgres(database, &format!("select pg_terminate_backend({pid})"))
                .await?;

            if terminated.trim() != "t" {
                return Err(format!("could not terminate backend {pid}"));
            }
        }

        crate::services::audit::record(
            "database.query_terminated",
            "database",
            database,
            serde_json::json!({ "pid": pid }),
        )
        .await;

        Ok(serde_json::json!({ "database": database, "pid": pid, "terminated": true }))
    }

    /// Run VACUUM (ANALYZE) or ANALYZE, optionally on one table. MySQL maps
    /// them to OPTIMIZE/ANALYZE TABLE across the schema.
    pub async fn maintenance(&self, database: &str, operation: &str, table: Option<&str>) -> Result<String, String> {
        if self.engine(database).await?.eq_ignore_ascii_case("mysql") {
            let statement = match operation {
                "vacuum" => "OPTIMIZE TABLE",
                "analyze" => "ANALYZE TABLE",
                other => return Err(format!("unknown operation: {other}")),
            };
            let tables = match table {
                Some(table) => vec![table.to_string()],
                None => self
                    .query_mysql_root(
                        database,
                        "select table_name from information_schema.tables \
                         where table_schema = database() and table_type = 'BASE TABLE'",
                    )
                    .await?
                    .lines()
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .map(ToString::to_string)
                    .collect(),
            };
            if tables.is_empty() {
                return Ok(String::new());
            }
            let list = tables
                .iter()
                .map(|table| format!("`{}`", table.replace('.', "`.`").replace('`', "``")))
                .collect::<Vec<_>>()
                .join(", ");

            return self.query_mysql_root(database, &format!("{statement} {list}")).await;
        }

        let statement = match operation {
            "vacuum" => "VACUUM (ANALYZE)",
            "analyze" => "ANALYZE",
            other => return Err(format!("unknown operation: {other}")),
        };
        let sql = match table {
            Some(table) => format!("{statement} {table}"),
            None => statement.to_string(),
        };

        self.query_postgres(database, &sql).await
    }

    /// Top statements by total execution time from `pg_stat_statements` or
    /// MySQL's statement digest tables.
    pub async fn slow_queries(&self, database: &str, limit: u32) -> Result<serde_json::Value, String> {
        if self.engine(database).await?.eq_ignore_ascii_case("mysql") {
            let stdout = self.query_mysql_root(database, &mysql_slow_queries_sql(limit)).await?;

            return Ok(serde_json::json!({
                "available": true,
                "queries": parse_slow_queries(&stdout),
            }));
        }

        let limit = limit.clamp(1, 100);
        self.query_postgres(database, "create extension if not exists pg_stat_statements")
            .await?;
        let sql = format!(
            "select coalesce(json_agg(t), '[]'::json)::text from (\
               select queryid, calls, \
                      round(total_exec_time::numeric, 1) as total_ms, \
                      round(mean_exec_time::numeric, 2) as mean_ms, \
                      rows, left(query, 500) as query \
               from pg_stat_statements \
               where query not ilike '%pg_stat_statements%' \
               order by total_exec_time desc limit {limit}\
             ) t"
        );
        let stdout = self.query_postgres(database, &sql).await?;

        Ok(serde_json::json!({
            "available": true,
            "queries": parse_slow_queries(&stdout),
        }))
    }

    /// Postgres settings exposed for editing from the dashboard.
    pub async fn parameters(&self, database: &str) -> Result<Vec<serde_json::Value>, String> {
        if self.engine(database).await?.eq_ignore_ascii_case("mysql") {
            let names = MYSQL_PARAMETER_ALLOWLIST
                .iter()
                .map(|(name, _, _)| format!("'{name}'"))
                .collect::<Vec<_>>()
                .join(",");
            let stdout = self
                .query_mysql_root(
                    database,
                    &format!("show global variables where variable_name in ({names})"),
                )
                .await?;
            let mut values: HashMap<String, String> = HashMap::new();
            for line in stdout.lines() {
                if let Some((name, value)) = line.split_once('\t') {
                    values.insert(name.trim().to_string(), value.trim().to_string());
                }
            }

            return Ok(MYSQL_PARAMETER_ALLOWLIST
                .iter()
                .map(|(name, unit, requires_restart)| {
                    serde_json::json!({
                        "name": name,
                        "setting": values.get(*name).cloned().unwrap_or_default(),
                        "unit": unit,
                        "pending_restart": false,
                        "source": "global",
                        "requires_restart": requires_restart,
                    })
                })
                .collect());
        }

        let names = PARAMETER_ALLOWLIST
            .iter()
            .map(|name| format!("'{name}'"))
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "select coalesce(json_agg(json_build_object('name', name, 'setting', setting, 'unit', unit, 'pending_restart', pending_restart, 'source', source) order by name), '[]') from pg_settings where name in ({names})"
        );
        let stdout = self.query_postgres(database, &sql).await?;

        let mut rows: Vec<serde_json::Value> =
            serde_json::from_str(stdout.trim()).map_err(|error| error.to_string())?;
        for row in &mut rows {
            let needs_restart = row
                .get("name")
                .and_then(serde_json::Value::as_str)
                .map(requires_restart)
                .unwrap_or(false);
            if let Some(object) = row.as_object_mut() {
                object.insert("requires_restart".to_string(), serde_json::json!(needs_restart));
            }
        }

        Ok(rows)
    }

    /// Apply one allowlisted setting with `ALTER SYSTEM` and reload the config.
    pub async fn set_parameter(
        &self,
        database: &str,
        name: &str,
        value: &str,
    ) -> Result<Vec<serde_json::Value>, String> {
        if self.engine(database).await?.eq_ignore_ascii_case("mysql") {
            validate_mysql_parameter(name, value)?;
            let value = if name == "slow_query_log" {
                format!("'{}'", value.trim().to_ascii_uppercase())
            } else {
                value.trim().to_string()
            };
            self.query_mysql_root(database, &format!("set global {name} = {value}"))
                .await?;

            return self.parameters(database).await;
        }

        validate_parameter(name, value)?;
        self.query_postgres(database, &format!("alter system set {name} = '{value}'"))
            .await?;
        self.query_postgres(database, "select pg_reload_conf()").await?;

        self.parameters(database).await
    }

    pub async fn extensions(&self, database: &str) -> Result<Vec<serde_json::Value>, String> {
        let stdout = self.query_postgres(database, EXTENSIONS_SQL).await?;

        Ok(parse_extensions(&stdout))
    }
}

pub fn parse_slow_queries(output: &str) -> Vec<serde_json::Value> {
    serde_json::from_str(output.trim()).unwrap_or_default()
}

pub fn parse_extensions(output: &str) -> Vec<serde_json::Value> {
    output
        .lines()
        .filter_map(|line| {
            let parts = line.trim().split('|').collect::<Vec<_>>();
            if parts.len() < 2 {
                return None;
            }

            Some(serde_json::json!({
                "name": parts[0],
                "version": parts[1],
            }))
        })
        .collect()
}

pub fn parse_activity(output: &str) -> Vec<serde_json::Value> {
    output
        .lines()
        .filter_map(|line| {
            let parts = line.split('\u{1f}').collect::<Vec<_>>();
            let (pid, offset) = if parts.len() >= 6 {
                (parts[0].trim().parse::<i64>().ok(), 1)
            } else {
                (None, 0)
            };
            if parts.len() < offset + 5 {
                return None;
            }

            Some(serde_json::json!({
                "pid": pid,
                "client": parts[offset],
                "state": parts[offset + 1],
                "wait_event": parts[offset + 2],
                "query": parts[offset + 3],
                "seconds": parts[offset + 4].parse::<i64>().unwrap_or(0),
            }))
        })
        .collect()
}

#[cfg(test)]
mod activity_tests {
    use super::parse_activity;

    #[test]
    fn parses_activity_with_and_without_pid() {
        let with_pid = parse_activity("42\u{1f}10.0.0.1\u{1f}active\u{1f}Lock\u{1f}select 1\u{1f}3");
        assert_eq!(with_pid[0]["pid"], 42);
        assert_eq!(with_pid[0]["client"], "10.0.0.1");
        assert_eq!(with_pid[0]["seconds"], 3);

        let legacy = parse_activity("local\u{1f}idle\u{1f}\u{1f}select 2\u{1f}7");
        assert!(legacy[0]["pid"].is_null());
        assert_eq!(legacy[0]["query"], "select 2");
    }
}

pub fn parse_tables(output: &str) -> Vec<serde_json::Value> {
    output
        .lines()
        .filter_map(|line| {
            let parts = line.trim().split('|').collect::<Vec<_>>();
            if parts.len() < 5 {
                return None;
            }

            Some(serde_json::json!({
                "schema": parts[0],
                "table": parts[1],
                "rows": parts[2].parse::<i64>().unwrap_or(0),
                "size_bytes": parts[3].parse::<u64>().unwrap_or(0),
                "size": parts[4],
            }))
        })
        .collect()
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

    #[test]
    fn mysql_queries_are_information_schema_based() {
        assert!(MYSQL_STATS_SQL.contains("concat_ws"));
        assert!(MYSQL_STATS_SQL.contains("information_schema.processlist"));
        assert!(MYSQL_TABLES_SQL.contains("information_schema.tables"));
        assert!(MYSQL_ACTIVITY_SQL.contains("char(31)"));

        let stats = parse_stats("stratus|2048|2|1|3|99.1|120|0|0");
        assert_eq!(stats["size_bytes"], 2048);
        assert_eq!(stats["tables"], 3);
        assert_eq!(stats["uptime_seconds"], 120);
    }

    #[test]
    fn validates_mysql_parameter_bounds() {
        assert!(validate_mysql_parameter("max_connections", "200").is_ok());
        assert!(validate_mysql_parameter("max_connections", "0").is_err());
        assert!(validate_mysql_parameter("innodb_buffer_pool_size", "1048576").is_ok());
        assert!(validate_mysql_parameter("innodb_buffer_pool_size", "1").is_err());
        assert!(validate_mysql_parameter("innodb_flush_log_at_trx_commit", "2").is_ok());
        assert!(validate_mysql_parameter("innodb_flush_log_at_trx_commit", "3").is_err());
        assert!(validate_mysql_parameter("long_query_time", "1.5").is_ok());
        assert!(validate_mysql_parameter("long_query_time", "9999").is_err());
        assert!(validate_mysql_parameter("slow_query_log", "ON").is_ok());
        assert!(validate_mysql_parameter("slow_query_log", "maybe").is_err());
        assert!(validate_mysql_parameter("work_mem", "4MB").is_err());
        assert!(validate_mysql_parameter("max_connections", "1; drop").is_err());
    }

    #[test]
    fn parses_extensions() {
        let extensions = parse_extensions("plpgsql|1.0\nvector|0.8.0\n");
        assert_eq!(extensions.len(), 2);
        assert_eq!(extensions[0]["name"], "plpgsql");
        assert_eq!(extensions[1]["version"], "0.8.0");
    }

    #[test]
    fn parses_activity_rows() {
        let rows = parse_activity(
            "10.0.0.1\u{1f}active\u{1f}IO\u{1f}select 1\u{1f}3\nlocal\u{1f}active\u{1f}\u{1f}select 2\u{1f}0",
        );
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["client"], "10.0.0.1");
        assert_eq!(rows[0]["query"], "select 1");
        assert_eq!(rows[0]["seconds"], 3);
    }

    #[test]
    fn validates_allowlisted_parameters() {
        assert!(validate_parameter("work_mem", "8MB").is_ok());
        assert!(validate_parameter("checkpoint_completion_target", "0.9").is_ok());
        assert!(validate_parameter("max_connections", "0").is_err());
        assert!(validate_parameter("random_page_cost", "1.1").is_ok());
        assert!(validate_parameter("checkpoint_completion_target", "2").is_err());
        assert!(validate_parameter("work_mem", "8MB; drop table users").is_err());
        assert!(validate_parameter("log_statement", "all").is_err());
        assert!(requires_restart("shared_buffers"));
        assert!(!requires_restart("work_mem"));
    }

    #[test]
    fn parses_table_sizes() {
        let tables = parse_tables("public|users|12|8192|8 kB\npublic|posts|3|16384|16 kB\nbroken\n");

        assert_eq!(tables.len(), 2);
        assert_eq!(tables[0]["table"], "users");
        assert_eq!(tables[0]["rows"], 12);
        assert_eq!(tables[1]["size"], "16 kB");
    }
}

#[cfg(test)]
mod slow_query_tests {
    use super::parse_slow_queries;

    #[test]
    fn parses_json_rows_and_falls_back_to_empty() {
        let rows = parse_slow_queries(
            r#"[{"queryid":1,"calls":3,"total_ms":12.5,"mean_ms":4.17,"rows":9,"query":"select 1"}]"#,
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["query"], "select 1");
        assert!(parse_slow_queries("").is_empty());
        assert!(parse_slow_queries("not json").is_empty());
    }
}
