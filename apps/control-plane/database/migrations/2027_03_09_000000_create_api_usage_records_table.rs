use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("api_usage_records", |table| {
            table.id();
            table.big_integer("organization_id").nullable();
            table.big_integer("token_id");
            table.string("client");
            table.string("actor").default("human");
            table.big_integer("requests").default(0);
            table.timestamp("period_start");
            table.timestamps();
        })
        .await
}
