use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("applications", |table| {
            table.string("buildkit_addr").nullable();
        })
        .await
}
