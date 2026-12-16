use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("users", |table| {
            table.boolean("two_factor_enabled").default(false);
        })
        .await?;

    tx.schema()
        .create("login_codes", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("code_hash");
            table.integer("attempts").default(0);
            table.timestamp("expires_at");
            table.timestamps();
            table.index(["user_id"]);
        })
        .await
}
