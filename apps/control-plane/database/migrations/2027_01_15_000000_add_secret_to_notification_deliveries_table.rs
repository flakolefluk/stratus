use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("notification_deliveries", |table| {
            table.string("secret").nullable();
        })
        .await
}
