use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("resource_grants", |table| {
            table.id();
            table.string("kind");
            table.string("name");
            table.integer("user_id");
            table.string("role");
            table.timestamps();
            table.unique(["kind", "name", "user_id"]);
        })
        .await
}
