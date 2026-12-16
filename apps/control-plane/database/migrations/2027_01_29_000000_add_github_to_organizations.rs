use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("organizations", |table| {
            table.text("github_token").nullable();
            table.string("github_login").nullable();
        })
        .await
}
