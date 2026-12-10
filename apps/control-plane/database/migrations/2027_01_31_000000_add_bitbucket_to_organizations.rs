use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("organizations", |table| {
            table.text("bitbucket_token").nullable();
            table.string("bitbucket_login").nullable();
        })
        .await
}
