use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("organizations", |table| {
            table.string("retention_tier").nullable();
            table.integer("usage_retention_days").nullable();
        })
        .await
}
