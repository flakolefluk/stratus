use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("audit_checkpoints", |table| {
            table.id();
            table.big_integer("from_id");
            table.big_integer("up_to_id");
            table.big_integer("row_count");
            table.string("digest");
            table.timestamps();
            table.index(["up_to_id"]);
        })
        .await
}
