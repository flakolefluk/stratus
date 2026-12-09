use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("previews", |table| {
            table.big_integer("github_comment_id").nullable();
        })
        .await
}
