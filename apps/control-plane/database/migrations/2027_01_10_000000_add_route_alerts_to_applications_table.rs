use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("applications", |table| {
            table.integer("traffic_alert_5xx").nullable();
            table.big_integer("wake_alert_ms").nullable();
        })
        .await
}
