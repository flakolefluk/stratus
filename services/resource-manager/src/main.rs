//! M0 resource manager skeleton.
//!
//! Responsibilities (M2+):
//! - provision Postgres via CloudNativePG, Valkey via its operator,
//! - generate and rotate credentials,
//! - schedule logical/physical backups to S3,
//! - restore to a new cluster,
//! - emit usage events (compute seconds, storage bytes, connections).

use std::time::Duration;

use tracing::info;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .init();

    info!("stratus resource manager started");

    loop {
        // M0 heartbeat. M2 replaces this with a work queue consumer.
        tokio::time::sleep(Duration::from_secs(60)).await;
        info!("resource manager idle");
    }
}
