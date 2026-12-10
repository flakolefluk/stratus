mod crd;
mod reconciler;
mod resources;

use std::sync::Arc;

use futures::StreamExt;
use kube::Client;
use kube::api::Api;
use kube::runtime::Controller;
use kube::runtime::watcher;
use tracing::info;
use tracing_subscriber::EnvFilter;

use crate::crd::{App, Cache, Database, Environment, Preview, Queue, Reverb};
use crate::reconciler::{
    Context, error_policy, error_policy_cache, error_policy_database, error_policy_environment, error_policy_preview,
    error_policy_queue, error_policy_reverb, reconcile, reconcile_cache, reconcile_database, reconcile_environment,
    reconcile_preview, reconcile_queue, reconcile_reverb,
};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .init();

    // Pin one rustls provider: kube and reqwest both enable rustls, and the
    // crate features alone leave the choice ambiguous.
    let _ = rustls::crypto::ring::default_provider().install_default();

    // Resolve a Vault Transit-wrapped sealing key before reconciling anything.
    stratus_secrets::initialize()
        .await
        .map_err(|error| anyhow::anyhow!("failed to resolve the sealing key: {error}"))?;

    let client = Client::try_default().await?;
    let apps: Api<App> = Api::all(client.clone());
    let environments: Api<Environment> = Api::all(client.clone());
    let databases: Api<Database> = Api::all(client.clone());
    let caches: Api<Cache> = Api::all(client.clone());
    let queues: Api<Queue> = Api::all(client.clone());
    let previews: Api<Preview> = Api::all(client.clone());
    let reverbs: Api<Reverb> = Api::all(client.clone());
    let context = Arc::new(Context { client: client.clone() });

    info!("stratus operator started");

    let app_controller = Controller::new(apps, watcher::Config::default())
        .run(reconcile, error_policy, context.clone())
        .for_each(|result| async move {
            match result {
                Ok((app, _action)) => info!(app = %app.name, "app reconciled"),
                Err(error) => tracing::error!(%error, "app controller error"),
            }
        });

    let environment_controller = Controller::new(environments, watcher::Config::default())
        .run(reconcile_environment, error_policy_environment, context.clone())
        .for_each(|result| async move {
            match result {
                Ok((environment, _action)) => {
                    info!(environment = %environment.name, "environment reconciled")
                }
                Err(error) => tracing::error!(%error, "environment controller error"),
            }
        });

    let preview_controller = Controller::new(previews, watcher::Config::default())
        .run(reconcile_preview, error_policy_preview, context.clone())
        .for_each(|result| async move {
            match result {
                Ok((preview, _action)) => info!(preview = %preview.name, "preview reconciled"),
                Err(error) => tracing::error!(%error, "preview controller error"),
            }
        });

    let database_controller = Controller::new(databases, watcher::Config::default())
        .run(reconcile_database, error_policy_database, context.clone())
        .for_each(|result| async move {
            match result {
                Ok((database, _action)) => info!(database = %database.name, "database reconciled"),
                Err(error) => tracing::error!(%error, "database controller error"),
            }
        });

    let cache_controller = Controller::new(caches, watcher::Config::default())
        .run(reconcile_cache, error_policy_cache, context.clone())
        .for_each(|result| async move {
            match result {
                Ok((cache, _action)) => info!(cache = %cache.name, "cache reconciled"),
                Err(error) => tracing::error!(%error, "cache controller error"),
            }
        });

    let queue_controller = Controller::new(queues, watcher::Config::default())
        .run(reconcile_queue, error_policy_queue, context.clone())
        .for_each(|result| async move {
            match result {
                Ok((queue, _action)) => info!(queue = %queue.name, "queue reconciled"),
                Err(error) => tracing::error!(%error, "queue controller error"),
            }
        });

    let reverb_controller = Controller::new(reverbs, watcher::Config::default())
        .run(reconcile_reverb, error_policy_reverb, context)
        .for_each(|result| async move {
            match result {
                Ok((reverb, _action)) => info!(reverb = %reverb.name, "reverb reconciled"),
                Err(error) => tracing::error!(%error, "reverb controller error"),
            }
        });

    tokio::join!(
        app_controller,
        environment_controller,
        preview_controller,
        database_controller,
        cache_controller,
        queue_controller,
        reverb_controller
    );

    Ok(())
}
