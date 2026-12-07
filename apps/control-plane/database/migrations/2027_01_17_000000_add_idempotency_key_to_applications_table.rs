use laravel::db::{AnyTransaction, Driver};

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("applications", |table| {
            table.string("idempotency_key").nullable();
        })
        .await?;

    let sql = match tx.driver() {
        Driver::Postgres | Driver::Sqlite => Some(
            "CREATE UNIQUE INDEX IF NOT EXISTS applications_idempotency_unique \
             ON applications (organization_id, idempotency_key) \
             WHERE idempotency_key IS NOT NULL",
        ),
        Driver::MySql | Driver::MariaDb => None,
    };

    if let Some(sql) = sql {
        tx.query(sql).statement().await?;
    }

    Ok(())
}
