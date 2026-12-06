//! Organization quotas.
//!
//! `None` means unlimited; every check counts current rows/resources before a
//! create operation.

use crate::models::{Application, Environment, Organization, Preview};
use crate::services::resources::ResourceTarget;

pub async fn enforce_applications(organization_id: i64) -> Result<(), String> {
    let Some(organization) = find(organization_id).await? else {
        return Err("organization not found".to_string());
    };
    let Some(limit) = organization.max_applications else {
        return Ok(());
    };

    let count = Application::query()
        .filter(Application::organization_id.eq(organization_id))
        .count()
        .await
        .map_err(|error| error.to_string())?;

    if count >= limit as u64 {
        return Err(format!(
            "organization `{}` allows at most {limit} applications",
            organization.slug
        ));
    }

    Ok(())
}

pub async fn enforce_environments(application: &Application) -> Result<(), String> {
    let Some(organization) = find(application.organization_id).await? else {
        return Ok(());
    };
    let Some(limit) = organization.max_environments else {
        return Ok(());
    };

    let count = Environment::query()
        .filter(Environment::application_id.eq(application.id))
        .count()
        .await
        .map_err(|error| error.to_string())?;

    if count >= limit as u64 {
        return Err(format!(
            "organization `{}` allows at most {limit} environments per application",
            organization.slug
        ));
    }

    Ok(())
}

pub async fn enforce_previews(application: &Application) -> Result<(), String> {
    let Some(organization) = find(application.organization_id).await? else {
        return Ok(());
    };
    let Some(limit) = organization.max_previews else {
        return Ok(());
    };

    let count = Preview::query()
        .filter(Preview::application_id.eq(application.id))
        .count()
        .await
        .map_err(|error| error.to_string())?;

    if count >= limit as u64 {
        return Err(format!(
            "organization `{}` allows at most {limit} previews per application",
            organization.slug
        ));
    }

    Ok(())
}

pub async fn enforce_resources(application: &Application, kind: &str) -> Result<(), String> {
    let Some(organization) = find(application.organization_id).await? else {
        return Ok(());
    };

    let (limit, label, plural) = match kind {
        "Database" => (organization.max_databases, "databases", "databases"),
        "Cache" => (organization.max_caches, "caches", "caches"),
        "Queue" => (organization.max_queues, "queues", "queues"),
        _ => return Ok(()),
    };

    let Some(limit) = limit else {
        return Ok(());
    };

    let resources =
        ResourceTarget::connect(std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string()))
            .await
            .map_err(|error| error.to_string())?;

    let apps = Application::query()
        .filter(Application::organization_id.eq(organization.id))
        .get()
        .await
        .map_err(|error| error.to_string())?;

    let mut count = 0;
    for app in apps {
        count += resources
            .list(kind, plural, &app.slug)
            .await
            .map(|items| items.len())
            .unwrap_or(0);
    }

    if count >= limit as usize {
        return Err(format!(
            "organization `{}` allows at most {limit} {label}",
            organization.slug
        ));
    }

    Ok(())
}

async fn find(organization_id: i64) -> Result<Option<Organization>, String> {
    Organization::query()
        .filter(Organization::id.eq(organization_id))
        .first()
        .await
        .map_err(|error| error.to_string())
}
