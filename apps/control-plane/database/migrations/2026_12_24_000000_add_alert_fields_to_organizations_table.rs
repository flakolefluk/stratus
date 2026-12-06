use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("organizations", |table| {
            table.string("notification_url").nullable();
            table.timestamp("usage_alerted_at").nullable();
        })
        .await
}
