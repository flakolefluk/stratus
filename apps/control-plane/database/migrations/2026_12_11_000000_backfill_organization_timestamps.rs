use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("UPDATE organizations SET created_at = now() WHERE created_at IS NULL")
        .statement()
        .await?;
    tx.query("UPDATE organizations SET updated_at = now() WHERE updated_at IS NULL")
        .statement()
        .await?;

    Ok(())
}
