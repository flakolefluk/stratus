use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("approvals", |table| {
            table.timestamp("consumed_at").nullable();
        })
        .await
}
