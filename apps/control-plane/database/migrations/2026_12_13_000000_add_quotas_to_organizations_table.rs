use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("organizations", |table| {
            table.integer("max_applications").nullable();
            table.integer("max_environments").nullable();
            table.integer("max_databases").nullable();
            table.integer("max_caches").nullable();
            table.integer("max_queues").nullable();
            table.integer("max_previews").nullable();
        })
        .await
}
