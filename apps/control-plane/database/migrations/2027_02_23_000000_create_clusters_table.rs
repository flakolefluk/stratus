use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("clusters", |table| {
            table.id();
            table.string("name").unique();
            table.string("api_url");
            table.string("namespace");
            table.text("kubeconfig");
            table.timestamps();
        })
        .await
}
