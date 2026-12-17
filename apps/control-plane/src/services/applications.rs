//! Cascading application deletion.

use k8s_openapi::api::core::v1::Secret;
use kube::api::Api;

use crate::models::{Application, Bucket, Domain, Environment, NotificationDelivery, Preview};
use crate::services::environments::EnvironmentTarget;
use crate::services::previews;
use crate::services::secrets::EnvironmentSecrets;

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

    for environment in &environments {
        let _ = crate::services::deploy_hooks::delete_for(environment.id).await;
        let _ = crate::services::reverb::remove_for(environment).await;

        if let Ok(domains) = Domain::query()
            .filter(Domain::environment_id.eq(environment.id))
            .get()
            .await
        {
            for domain in domains {
                if let Err(error) = crate::services::certificates::remove(&domain.hostname).await {
                    tracing::warn!(%error, hostname = %domain.hostname, "certificate removal failed");
                }
            }
        }

        if let Ok(target) = EnvironmentTarget::for_environment(environment).await {
            target.delete(&environment.slug).await?;
        }

        if let Ok(store) = EnvironmentSecrets::for_environment(environment).await {
            let _ = store.delete(&environment.slug).await;
            let _ = store.delete_registry(&environment.slug).await;
            let _ = store.delete_ecr(&environment.slug).await;
        }

        if let Ok(commands) = crate::services::commands::CommandTarget::for_environment(environment).await {
            let _ = commands.delete_for(&environment.slug).await;
        }
    }

    if let Ok(scope) = crate::services::clusters::ResourceScope::for_application(&application).await {
        let resources = scope.resources();
        for (kind, plural) in [("Database", "databases"), ("Cache", "caches"), ("Queue", "queues")] {
            if let Ok(items) = resources.list(kind, plural, &application.slug).await {
                for item in items {
                    if let Some(name) = item.get("name").and_then(serde_json::Value::as_str) {
                        if kind == "Database" {
                            let _ = scope.backups().delete_for_database(name).await;
                        }
                        let _ = resources.delete(kind, plural, name).await;
                        // The resource's connection Secret is not owned by the
                        // CR, so deleting the app has to remove it too.
                        let store = scope.secrets();
                        let _ = store.delete_named(&format!("{name}-env")).await;
                        let _ = store.delete_named(&format!("{name}-sqs")).await;
                    }
                }
            }
        }
    }

    if let Ok(buckets) = Bucket::query()
        .filter(Bucket::application_id.eq(application.id))
        .get()
        .await
    {
        let secrets = crate::services::clusters::ResourceScope::for_application(&application)
            .await
            .ok()
            .map(|scope| Api::<Secret>::namespaced(scope.client, &scope.namespace));
        for bucket in &buckets {
            if let Some(secrets) = &secrets {
                let _ = secrets
                    .delete(&format!("{}-env", bucket.name), &Default::default())
                    .await;
            }
            let _ = bucket.clone().delete().await;
        }
    }

    let _ = NotificationDelivery::query()
        .filter(NotificationDelivery::application.eq(application.slug.clone()))
        .delete()
        .await;

    application.delete().await.map_err(|error| error.to_string())?;

    Ok(())
}
