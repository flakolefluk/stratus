use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("organizations", |table| {
            table.string("export_bucket").nullable();
        })
        .await
}
