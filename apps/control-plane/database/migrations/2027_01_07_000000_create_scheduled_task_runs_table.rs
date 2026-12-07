use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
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
