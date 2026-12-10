use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("audit_logs", |table| {
            table.string("ip").nullable();
            table.text("user_agent").nullable();
        })
        .await
}
