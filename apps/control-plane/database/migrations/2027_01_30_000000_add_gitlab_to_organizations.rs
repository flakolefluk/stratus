use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("organizations", |table| {
            table.text("gitlab_token").nullable();
            table.string("gitlab_login").nullable();
        })
        .await
}
