use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("api_tokens", |table| {
            table.integer("budget_requests").nullable();
            table.integer("budget_used").default(0);
        })
        .await
}
