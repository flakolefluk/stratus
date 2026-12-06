use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("organizations", |table| {
            table.id();
            table.string("name");
            table.string("slug").unique();
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("applications", |table| {
            table.id();
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table.string("name");
            table.string("slug").unique();
            table.string("region");
            table.string("repository").nullable();
            table.string("branch").default("main");
            table.string("root_directory").nullable();
            table.string("framework").nullable();
            table.string("runtime").default("laravel-rust");
            table.timestamps();

            table.index(["organization_id", "name"]);
        })
        .await?;

    tx.schema()
        .create("environments", |table| {
            table.id();
            table.foreign_id("application_id").constrained().cascade_on_delete();
            table.string("name");
            table.string("slug");
            table.string("branch");
            table.string("status").default("active");
            table.text("settings").nullable();
            table.timestamps();

            table.unique(["application_id", "slug"]);
            table.index(["application_id", "name"]);
        })
        .await?;

    tx.schema()
        .create("deployments", |table| {
            table.id();
            table.foreign_id("environment_id").constrained().cascade_on_delete();
            table.string("commit_sha");
            table.string("status").default("queued");
            table.string("triggered_by").default("manual");
            table.string("image").nullable();
            table.string("digest").nullable();
            table.text("failure_reason").nullable();
            table.timestamp("started_at").nullable();
            table.timestamp("finished_at").nullable();
            table.timestamps();

            table.index(["environment_id", "id"]);
            table.index(["environment_id", "status"]);
        })
        .await?;

    tx.schema()
        .create("domains", |table| {
            table.id();
            table.foreign_id("environment_id").constrained().cascade_on_delete();
            table.string("hostname").unique();
            table.string("kind").default("custom");
            table.string("status").default("pending");
            table.timestamps();

            table.index(["environment_id", "hostname"]);
        })
        .await
}
