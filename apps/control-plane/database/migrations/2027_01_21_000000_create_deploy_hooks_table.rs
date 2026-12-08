use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("deploy_hooks", |table| {
            table.id();
            table.integer("environment_id");
            table.string("token");
            table.timestamps();
            table.unique(["environment_id"]);
            table.unique(["token"]);
        })
        .await
}
