use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("api_usage_records", |table| {
            table.big_integer("environment_id").nullable();
        })
        .await
}
