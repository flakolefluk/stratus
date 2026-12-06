use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("invitations", |table| {
            table.id();
            table.integer("organization_id");
            table.string("email");
            table.string("role");
            table.string("token_hash").unique();
            table.timestamp("expires_at");
            table.timestamp("accepted_at").nullable();
            table.timestamps();
            table.unique(["organization_id", "email"]);
            table.index(["organization_id"]);
        })
        .await
}
