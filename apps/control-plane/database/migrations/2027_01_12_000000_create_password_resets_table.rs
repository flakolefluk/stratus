use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("password_resets", |table| {
            table.id();
            table.string("email");
            table.string("token_hash").unique();
            table.timestamp("expires_at");
            table.timestamps();
            table.index(["email"]);
        })
        .await
}
