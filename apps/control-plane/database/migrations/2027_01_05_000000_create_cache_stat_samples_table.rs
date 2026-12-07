use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("cache_stat_samples", |table| {
            table.id();
            table.string("cache");
            table.big_integer("memory_bytes");
            table.big_integer("keys");
            table.big_integer("connected_clients");
            table.timestamp("sampled_at");
            table.timestamps();
            table.index(["cache", "sampled_at"]);
        })
        .await
}
