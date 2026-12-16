use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("dashboard_login_attempts", |table| {
            table.id();
            table.string("ip");
            table.timestamps();
            table.index(["ip", "created_at"]);
        })
        .await
}
