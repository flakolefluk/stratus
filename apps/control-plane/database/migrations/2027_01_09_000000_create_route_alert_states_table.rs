use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("route_alert_states", |table| {
            table.id();
            table.string("host");
            table.string("kind");
            table.big_integer("last_value");
            table.timestamp("alerted_at").nullable();
            table.timestamps();
            table.index(["host", "kind"]);
        })
        .await
}
