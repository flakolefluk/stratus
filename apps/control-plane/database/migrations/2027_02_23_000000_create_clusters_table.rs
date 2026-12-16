use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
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
