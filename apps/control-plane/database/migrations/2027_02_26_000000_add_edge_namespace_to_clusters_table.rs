use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("clusters", |table| {
            table.string("edge_namespace").nullable();
        })
        .await
}
