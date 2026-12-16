use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("api_tokens", |table| {
            table.big_integer("window_started_at").nullable();
            table.integer("window_count").nullable();
        })
        .await
}
