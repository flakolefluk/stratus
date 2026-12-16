use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("previews", |table| {
            table.big_integer("github_comment_id").nullable();
        })
        .await
}
