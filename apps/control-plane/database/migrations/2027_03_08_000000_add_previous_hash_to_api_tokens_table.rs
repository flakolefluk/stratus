use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("api_tokens", |table| {
            table.string("previous_token_hash").nullable();
            table.timestamp("previous_expires_at").nullable();
        })
        .await
}
