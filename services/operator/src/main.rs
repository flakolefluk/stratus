mod crd;
mod leader;
mod reconciler;
mod resources;

use std::sync::Arc;

use futures::StreamExt;
use k8s_openapi::chrono::Utc;
use kube::Client;
use kube::api::Api;
use kube::runtime::Controller;
use kube::runtime::watcher;
use tokio::sync::{oneshot, watch};
use tokio::time::sleep;
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

use crate::crd::{App, Cache, Database, Environment, Preview, Queue, Reverb};
use crate::reconciler::{
    Context, error_policy, error_policy_cache, error_policy_database, error_policy_environment, error_policy_preview,
    error_policy_queue, error_policy_reverb, reconcile, reconcile_cache, reconcile_database, reconcile_environment,
    reconcile_preview, reconcile_queue, reconcile_reverb,
};

fn shutdown_trigger(shutdown: &watch::Receiver<bool>) -> impl std::future::Future<Output = ()> + Send + Sync + 'static {
    let mut shutdown = shutdown.clone();
    async move {
        let _ = shutdown.wait_for(|stop| *stop).await;
    }
}

async fn run_controllers(client: Client, shutdown: watch::Receiver<bool>) -> anyhow::Result<()> {
    let apps: Api<App> = Api::all(client.clone());
    let environments: Api<Environment> = Api::all(client.clone());
    let databases: Api<Database> = Api::all(client.clone());
    let caches: Api<Cache> = Api::all(client.clone());
    let queues: Api<Queue> = Api::all(client.clone());
    let previews: Api<Preview> = Api::all(client.clone());
    let reverbs: Api<Reverb> = Api::all(client.clone());
    let context = Arc::new(Context { client });

    let app_controller = Controller::new(apps, watcher::Config::default())
        .graceful_shutdown_on(shutdown_trigger(&shutdown))
        .run(reconcile, error_policy, context.clone())
        .for_each(|result| async move {
            match result {
                Ok((app, _action)) => info!(app = %app.name, "app reconciled"),
                Err(error) => tracing::error!(%error, "app controller error"),
            }
        });

    let environment_controller = Controller::new(environments, watcher::Config::default())
        .graceful_shutdown_on(shutdown_trigger(&shutdown))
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
        .graceful_shutdown_on(shutdown_trigger(&shutdown))
        .run(reconcile_preview, error_policy_preview, context.clone())
        .for_each(|result| async move {
            match result {
                Ok((preview, _action)) => info!(preview = %preview.name, "preview reconciled"),
                Err(error) => tracing::error!(%error, "preview controller error"),
            }
        });

    let database_controller = Controller::new(databases, watcher::Config::default())
        .graceful_shutdown_on(shutdown_trigger(&shutdown))
        .run(reconcile_database, error_policy_database, context.clone())
        .for_each(|result| async move {
            match result {
                Ok((database, _action)) => info!(database = %database.name, "database reconciled"),
                Err(error) => tracing::error!(%error, "database controller error"),
            }
        });

    let cache_controller = Controller::new(caches, watcher::Config::default())
        .graceful_shutdown_on(shutdown_trigger(&shutdown))
        .run(reconcile_cache, error_policy_cache, context.clone())
        .for_each(|result| async move {
            match result {
                Ok((cache, _action)) => info!(cache = %cache.name, "cache reconciled"),
                Err(error) => tracing::error!(%error, "cache controller error"),
            }
        });

    let queue_controller = Controller::new(queues, watcher::Config::default())
        .graceful_shutdown_on(shutdown_trigger(&shutdown))
        .run(reconcile_queue, error_policy_queue, context.clone())
        .for_each(|result| async move {
            match result {
                Ok((queue, _action)) => info!(queue = %queue.name, "queue reconciled"),
                Err(error) => tracing::error!(%error, "queue controller error"),
            }
        });

    let reverb_controller = Controller::new(reverbs, watcher::Config::default())
        .graceful_shutdown_on(shutdown_trigger(&shutdown))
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

async fn run_leader(client: Client, config: leader::LeaseConfig) -> anyhow::Result<()> {
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let (lost_tx, lost_rx) = oneshot::channel();
    let renew_client = client.clone();
    let renew_config = config.clone();
    let renew_handle = tokio::spawn(async move {
        leader::maintain_leadership(renew_client, renew_config, lost_tx).await;
    });
    let controllers = run_controllers(client, shutdown_rx);
    tokio::pin!(controllers);
    tokio::select! {
        result = &mut controllers => {
            renew_handle.abort();
            result
        }
        _ = lost_rx => {
            warn!("operator lost leadership; stopping controllers");
            let _ = shutdown_tx.send(true);
            let result = controllers.await;
            renew_handle.abort();
            result
        }
    }
}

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
    let config = leader::LeaseConfig::from_env();

    info!("stratus operator started");

    if !config.enabled {
        info!("operator leader election disabled");
        let (_shutdown_tx, shutdown_rx) = watch::channel(false);
        return run_controllers(client, shutdown_rx).await;
    }

    loop {
        match leader::try_acquire(&client, &config, Utc::now()).await {
            Ok(leader::Leadership::Acquired) => {
                leader::log_acquired(&config);
                if let Err(error) = run_leader(client.clone(), config.clone()).await {
                    warn!(%error, "operator controllers stopped");
                }
            }
            Ok(leader::Leadership::Standby) => {
                tracing::debug!(
                    identity = %config.identity,
                    lease = %config.name,
                    "operator standing by for leadership"
                );
                sleep(config.retry_interval).await;
            }
            Err(error) => {
                warn!(%error, "operator leadership acquisition failed; retrying");
                sleep(config.retry_interval).await;
            }
        }
    }
}
