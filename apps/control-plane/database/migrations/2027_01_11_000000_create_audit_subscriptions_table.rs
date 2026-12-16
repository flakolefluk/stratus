use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("audit_subscriptions", |table| {
            table.id();
            table.big_integer("organization_id");
            table.string("url");
            table.string("actions").default("*");
            table.string("secret").nullable();
            table.boolean("active").default(true);
            table.big_integer("last_audit_id");
            table.timestamp("last_delivered_at").nullable();
            table.timestamps();
            table.index(["organization_id"]);
        })
        .await
}
