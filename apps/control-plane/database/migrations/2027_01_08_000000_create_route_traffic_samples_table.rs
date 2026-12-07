use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("route_traffic_samples", |table| {
            table.id();
            table.string("host");
            table.big_integer("requests");
            table.big_integer("wake_ms").nullable();
            table.timestamp("sampled_at");
            table.timestamps();
            table.index(["host", "sampled_at"]);
        })
        .await
}
