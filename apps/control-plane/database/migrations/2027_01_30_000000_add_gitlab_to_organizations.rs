use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("organizations", |table| {
            table.text("gitlab_token").nullable();
            table.string("gitlab_login").nullable();
        })
        .await
}
