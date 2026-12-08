use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("deploy_hooks", |table| {
            table.integer("window_started_at").nullable();
            table.integer("window_count").default(0);
        })
        .await
}
