use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("organization_roles", |table| {
            table.id();
            table.integer("organization_id");
            table.string("name");
            table.string("slug");
            table.string("base_role");
            table.timestamps();
            table.unique(["organization_id", "slug"]);
        })
        .await
}
