use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("organizations", |table| {
            table.text("bitbucket_token").nullable();
            table.string("bitbucket_login").nullable();
        })
        .await
}
