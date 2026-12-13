use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("api_tokens", |table| {
            table.integer("budget_requests").nullable();
            table.integer("budget_used").default(0);
        })
        .await
}
