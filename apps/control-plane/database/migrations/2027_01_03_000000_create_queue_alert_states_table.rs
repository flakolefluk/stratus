use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("queue_alert_states", |table| {
            table.id();
            table.string("queue").unique();
            table.timestamp("alerted_at").nullable();
            table.timestamps();
        })
        .await
}
