use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("audit_logs", |table| {
            table.id();
            table.string("actor").default("api");
            table.string("action");
            table.string("subject_type");
            table.string("subject_id");
            table.text("metadata").nullable();
            table.timestamps();

            table.index(["action", "id"]);
            table.index(["subject_type", "subject_id"]);
        })
        .await
}
