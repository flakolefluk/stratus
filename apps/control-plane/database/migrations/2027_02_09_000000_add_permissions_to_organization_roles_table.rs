use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("organization_roles", |table| {
            table.string("permissions").nullable();
        })
        .await
}
