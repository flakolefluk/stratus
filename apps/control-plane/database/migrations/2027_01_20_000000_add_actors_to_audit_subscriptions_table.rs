use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("audit_subscriptions", |table| {
            table.string("actors").default("*");
        })
        .await
}
