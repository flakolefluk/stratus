use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("organizations", |table| {
            table.big_integer("max_compute_seconds").nullable();
            table.big_integer("max_database_gib_seconds").nullable();
            table.big_integer("max_cache_mib_seconds").nullable();
            table.big_integer("max_queue_worker_seconds").nullable();
        })
        .await
}
