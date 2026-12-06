use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("notification_deliveries", |table| {
            table.id();
            table.string("application");
            table.string("event");
            table.string("url");
            table.string("status");
            table.integer("attempts");
            table.integer("response_code").nullable();
            table.text("error").nullable();
            table.timestamps();
        })
        .await
}
