use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("queue_depth_samples", |table| {
            table.id();
            table.string("queue");
            table.big_integer("depth");
            table.timestamp("sampled_at");
            table.timestamps();
            table.index(["queue", "sampled_at"]);
        })
        .await
}
