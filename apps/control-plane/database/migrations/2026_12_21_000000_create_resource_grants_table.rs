use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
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
