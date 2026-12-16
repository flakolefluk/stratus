use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("organizations", |table| {
            table.string("notification_url").nullable();
            table.timestamp("usage_alerted_at").nullable();
        })
        .await
}
