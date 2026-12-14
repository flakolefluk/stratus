use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("applications", |table| {
            table.string("approval_webhook_url").nullable();
            table.text("approval_webhook_secret").nullable();
        })
        .await
}
