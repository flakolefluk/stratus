use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("previews", |table| {
            table.big_integer("deployment_id").nullable();
            table.string("commit_sha").nullable();
            table.string("image").nullable();
            table.text("failure_reason").nullable();
        })
        .await
}
