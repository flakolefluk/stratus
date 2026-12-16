use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("clusters", |table| {
            table.string("edge_namespace").nullable();
        })
        .await
}
