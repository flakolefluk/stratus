use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("log_archives", |table| {
            table.id();
            table.big_integer("environment_id");
            table.string("source");
            table.string("container");
            table.timestamp("captured_at");
            table.text("content");
            table.timestamps();

            table.index(["environment_id", "captured_at"]);
        })
        .await
}
