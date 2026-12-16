use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("api_usage_records", |table| {
            table.big_integer("environment_id").nullable();
        })
        .await
}
