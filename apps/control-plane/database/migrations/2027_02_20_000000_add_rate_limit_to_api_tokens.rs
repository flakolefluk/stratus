use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("api_tokens", |table| {
            table.big_integer("window_started_at").nullable();
            table.integer("window_count").nullable();
        })
        .await
}
