use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("UPDATE organizations SET created_at = now() WHERE created_at IS NULL")
        .statement()
        .await?;
    tx.query("UPDATE organizations SET updated_at = now() WHERE updated_at IS NULL")
        .statement()
        .await?;

    Ok(())
}
