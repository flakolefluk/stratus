//! Cascading application deletion.

use crate::models::{Application, Environment, NotificationDelivery, Preview};
use crate::services::environments::EnvironmentTarget;
use crate::services::previews;
use crate::services::resources::ResourceTarget;
use crate::services::secrets::EnvironmentSecrets;

fn namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

/// Delete an application and everything it owns: previews, branches,
/// environments, secrets, managed resources, and notification deliveries.
pub async fn delete_cascade(application: Application) -> Result<(), String> {
    let previews = Preview::query()
        .filter(Preview::application_id.eq(application.id))
        .get()
        .await
        .map_err(|error| error.to_string())?;

    for preview in previews {
        previews::delete_preview(&application, preview).await?;
    }

    let environments = Environment::query()
        .filter(Environment::application_id.eq(application.id))
        .get()
        .await
        .map_err(|error| error.to_string())?;

    if let Ok(target) = EnvironmentTarget::connect(namespace()).await {
        for environment in &environments {
            target.delete(&environment.slug).await?;

            if let Ok(store) = EnvironmentSecrets::connect(namespace()).await {
                let _ = store.delete(&environment.slug).await;
            }
        }
    }

    if let Ok(resources) = ResourceTarget::connect(namespace()).await {
        for (kind, plural) in [("Database", "databases"), ("Cache", "caches"), ("Queue", "queues")] {
            if let Ok(items) = resources.list(kind, plural, &application.slug).await {
                for item in items {
                    if let Some(name) = item.get("name").and_then(serde_json::Value::as_str) {
                        let _ = resources.delete(kind, plural, name).await;
                    }
                }
            }
        }
    }

    let _ = NotificationDelivery::query()
        .filter(NotificationDelivery::application.eq(application.slug.clone()))
        .delete()
        .await;

    application.delete().await.map_err(|error| error.to_string())?;

    Ok(())
}
