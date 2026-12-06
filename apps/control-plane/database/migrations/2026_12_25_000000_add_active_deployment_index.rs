use laravel::db::{AnyTransaction, Driver};

/// One active deployment per environment, enforced by the database so two
/// concurrent requests cannot both enqueue.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    let sql = match tx.driver() {
        Driver::Postgres => Some(
            "CREATE UNIQUE INDEX IF NOT EXISTS deployments_active_environment_unique \
             ON deployments (environment_id) \
             WHERE status IN ('queued','building','deploying','health_checking','post_deploying')",
        ),
        Driver::Sqlite => Some(
            "CREATE UNIQUE INDEX IF NOT EXISTS deployments_active_environment_unique \
             ON deployments (environment_id) \
             WHERE status IN ('queued','building','deploying','health_checking','post_deploying')",
        ),
        Driver::MySql | Driver::MariaDb => None,
    };

    if let Some(sql) = sql {
        tx.query(sql).statement().await?;
    }

    Ok(())
}
