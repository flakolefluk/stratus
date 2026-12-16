use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("organization_roles", |table| {
            table.string("permissions").nullable();
        })
        .await
}
