use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("application_members", |table| {
            table.id();
            table.integer("application_id");
            table.integer("user_id");
            table.string("role");
            table.timestamps();
            table.unique(["application_id", "user_id"]);
        })
        .await
}
