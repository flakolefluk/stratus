use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("approvals", |table| {
            table.timestamp("consumed_at").nullable();
        })
        .await
}
