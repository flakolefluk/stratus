use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("approvals", |table| {
            table.id();
            table.string("kind");
            table.integer("deployment_id").nullable();
            table.integer("application_id");
            table.integer("environment_id");
            table.string("subject");
            table.string("digest");
            table.text("summary");
            table.string("status").default("pending");
            table.string("requested_by").default("api");
            table.text("note").nullable();
            table.timestamp("expires_at");
            table.timestamp("decided_at").nullable();
            table.string("decided_by").nullable();
            table.text("decision_note").nullable();
            table.timestamps();
        })
        .await
}
