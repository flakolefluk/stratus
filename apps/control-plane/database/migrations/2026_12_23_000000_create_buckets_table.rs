use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("buckets", |table| {
            table.id();
            table.integer("application_id");
            table.string("name").unique();
            table.string("endpoint");
            table.string("region");
            table.string("bucket_name");
            table.boolean("path_style").default(false);
            table.timestamps();
        })
        .await
}
