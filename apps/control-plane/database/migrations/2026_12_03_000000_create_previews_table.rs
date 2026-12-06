use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("previews", |table| {
            table.id();
            table.foreign_id("application_id").constrained().cascade_on_delete();
            table.foreign_id("environment_id").constrained().cascade_on_delete();
            table.big_integer("pull_request");
            table.string("branch");
            table.string("host");
            table.string("status").default("provisioning");
            table.timestamps();

            table.unique(["application_id", "pull_request"]);
            table.index(["application_id", "status"]);
        })
        .await
}
