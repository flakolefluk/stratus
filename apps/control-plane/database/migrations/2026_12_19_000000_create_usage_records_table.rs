use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("usage_records", |table| {
            table.id();
            table.integer("organization_id");
            table.integer("application_id").nullable();
            table.string("subject");
            table.string("kind");
            table.double("quantity");
            table.string("unit");
            table.timestamp("recorded_at");
            table.timestamps();
            table.unique(["subject", "kind", "recorded_at"]);
        })
        .await
}
