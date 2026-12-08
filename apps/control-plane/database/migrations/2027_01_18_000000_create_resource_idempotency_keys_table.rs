use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("resource_idempotency_keys", |table| {
            table.id();
            table.integer("application_id");
            table.string("key");
            table.string("resource_kind");
            table.string("resource_name");
            table.text("response");
            table.timestamps();
            table.unique(["application_id", "key"]);
        })
        .await
}
