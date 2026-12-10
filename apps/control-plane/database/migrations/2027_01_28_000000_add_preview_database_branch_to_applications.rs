use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("applications", |table| {
            table.boolean("preview_database_branch").default(false);
        })
        .await
}
