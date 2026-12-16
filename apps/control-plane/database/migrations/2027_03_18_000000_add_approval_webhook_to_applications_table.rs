use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("applications", |table| {
            table.string("approval_webhook_url").nullable();
            table.text("approval_webhook_secret").nullable();
        })
        .await
}
