use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("environment_members", |table| {
            table.id();
            table.integer("environment_id");
            table.integer("user_id");
            table.string("role");
            table.timestamps();
            table.unique(["environment_id", "user_id"]);
        })
        .await
}
