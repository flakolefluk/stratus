use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("notification_deliveries", |table| {
            table.text("payload").nullable();
        })
        .await
}
