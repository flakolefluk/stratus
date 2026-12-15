use laravel::db::{AnyTransaction, Driver};

/// One API usage bucket per (token, client, hour) so concurrent requests can
/// upsert atomically instead of racing to insert duplicate rows. Existing
/// duplicates are summed into the lowest id before the unique index is added.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    let statements: Vec<&str> = match tx.driver() {
        Driver::Postgres | Driver::Sqlite => vec![
            "UPDATE api_usage_records SET requests = (SELECT SUM(b.requests) FROM api_usage_records b \
             WHERE b.token_id = api_usage_records.token_id AND b.client = api_usage_records.client \
             AND b.period_start = api_usage_records.period_start) \
             WHERE id IN (SELECT MIN(id) FROM api_usage_records GROUP BY token_id, client, period_start)",
            "DELETE FROM api_usage_records WHERE id NOT IN \
             (SELECT MIN(id) FROM api_usage_records GROUP BY token_id, client, period_start)",
            "CREATE UNIQUE INDEX IF NOT EXISTS api_usage_records_bucket_unique \
             ON api_usage_records (token_id, client, period_start)",
        ],
        Driver::MySql | Driver::MariaDb => vec![
            "UPDATE api_usage_records a JOIN (SELECT token_id, client, period_start, \
             SUM(requests) AS total, MIN(id) AS keep_id FROM api_usage_records \
             GROUP BY token_id, client, period_start) b ON a.id = b.keep_id SET a.requests = b.total",
            "DELETE a FROM api_usage_records a JOIN (SELECT token_id, client, period_start, \
             MIN(id) AS keep_id FROM api_usage_records GROUP BY token_id, client, period_start) b \
             ON a.token_id = b.token_id AND a.client = b.client AND a.period_start = b.period_start \
             AND a.id <> b.keep_id",
            "CREATE UNIQUE INDEX api_usage_records_bucket_unique \
             ON api_usage_records (token_id, client, period_start)",
        ],
    };

    for sql in statements {
        tx.query(sql).statement().await?;
    }

    Ok(())
}
