//! Smoke-test the generated client against a running control plane.
//!
//! ```sh
//! STRATUS_API_URL=http://127.0.0.1:8000 STRATUS_TOKEN=... \
//!   cargo run --manifest-path packages/api-client/rust/Cargo.toml --example smoke
//! ```

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let base = std::env::var("STRATUS_API_URL").unwrap_or_else(|_| "http://127.0.0.1:8000".to_string());
    let token = std::env::var("STRATUS_TOKEN").expect("STRATUS_TOKEN");
    let client = stratus_api::Client::new(base, token);

    let organizations = client.list_organizations().await?;
    println!("{} organizations", organizations.len());
    for organization in &organizations {
        println!("- {} ({})", organization.name, organization.slug);
    }

    let users = client.list_users().await?;
    println!("{} users", users.len());

    if let Some(organization) = organizations.first() {
        let members = client.list_members(&organization.slug).await?;
        let invitations = client.list_invitations(&organization.slug).await?;
        println!("{} members, {} pending invitations", members.len(), invitations.len());
    }

    let applications = client.list_applications().await?;
    println!("{} applications", applications.len());
    for application in &applications {
        println!("- {} ({})", application.name, application.slug);
    }

    if let Ok(organization) = std::env::var("STRATUS_ORGANIZATION") {
        let roles = client.list_organization_roles(&organization).await?;
        println!("{} custom roles", roles.len());
        for role in &roles {
            println!("- {} {:?}", role.slug, role.permissions);
        }
    }

    let status = client.get_environment_status("staging").await?;
    println!("staging ready: {}", status.ready);
    let metrics = client.get_environment_metrics("staging").await?;
    println!(
        "staging pods: {} ready, {} restarts",
        metrics.pods.ready, metrics.pods.restarts
    );

    let pending = client.get_pending_changes("staging").await?;
    println!("{}", serde_json::to_string_pretty(&pending)?);

    let runs = client.list_scheduled_runs().await?;
    println!("{} scheduled tasks tracked", runs.runs.len());
    let preview = client.preview_retention(&[("days", "30")]).await?;
    println!(
        "retention preview: {} audit rows, {} deployments would delete",
        preview.audit.matched, preview.deployments.would_delete
    );

    let routes = client.list_routes(&[]).await?;
    println!("{} routes ({} pages)", routes.total, routes.pages);
    let wakes = client.list_route_wakes(&[("hours", "24")]).await?;
    println!("{} wakes in the last {}h", wakes.wakes.len(), wakes.hours);
    let states = client.list_route_alert_states().await?;
    let history = client.list_route_alerts(&[("limit", "5")]).await?;
    println!(
        "{} alert windows, {} recent alert events",
        states.states.len(),
        history.alerts.len()
    );
    let hook = client.get_deploy_hook("staging").await?;
    println!("staging deploy hook: {}", hook.enabled);
    if let Some(application) = applications.first() {
        let deliveries = client
            .list_notification_deliveries(&application.slug, &[("limit", "5")])
            .await?;
        println!("{} recent notification deliveries", deliveries.len());
    }

    Ok(())
}
