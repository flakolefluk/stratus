use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("users", |table| {
            table.id();
            table.string("name");
            table.string("email").unique();
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("memberships", |table| {
            table.id();
            table.integer("organization_id");
            table.integer("user_id");
            table.string("role");
            table.timestamps();
            table.unique(["organization_id", "user_id"]);
        })
        .await
}
