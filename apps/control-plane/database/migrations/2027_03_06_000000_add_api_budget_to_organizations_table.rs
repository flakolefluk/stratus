use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("organizations", |table| {
            table.integer("api_request_budget").nullable();
            table.integer("api_requests_used").default(0);
            table.timestamp("api_requests_window_started_at").nullable();
        })
        .await
}
