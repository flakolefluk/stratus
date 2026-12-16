use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("scheduled_task_runs", |table| {
            table.id();
            table.string("task");
            table.string("status");
            table.timestamp("started_at");
            table.timestamp("finished_at").nullable();
            table.text("error").nullable();
            table.timestamps();
            table.index(["task", "started_at"]);
        })
        .await
}
