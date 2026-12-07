use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("environment_health_samples", |table| {
            table.id();
            table.string("environment");
            table.boolean("ready");
            table.timestamp("sampled_at");
            table.timestamps();
            table.index(["environment", "sampled_at"]);
        })
        .await
}
