//! Optional TLS termination for the edge.
//!
//! Enabled with `GATEWAY_TLS_ADDR` plus `GATEWAY_TLS_CERT`/`GATEWAY_TLS_KEY`.
//! The HTTP listener keeps running so health checks and HTTP→HTTPS redirects
//! still work.

use std::sync::Arc;

use axum::Router;
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::service::TowerToHyperService;
use rustls::ServerConfig;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio_rustls::TlsAcceptor;
use tracing::{info, warn};

pub fn load_config(cert_path: &str, key_path: &str) -> anyhow::Result<ServerConfig> {
    let certs = CertificateDer::pem_file_iter(cert_path)
        .map_err(|error| anyhow::anyhow!("reading {cert_path}: {error}"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| anyhow::anyhow!("parsing {cert_path}: {error}"))?;
    let key = PrivateKeyDer::from_pem_file(key_path).map_err(|error| anyhow::anyhow!("reading {key_path}: {error}"))?;

    let mut config = ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(certs, key)?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];

    Ok(config)
}

pub async fn serve(app: Router, addr: &str, config: ServerConfig) -> anyhow::Result<()> {
    let acceptor = TlsAcceptor::from(Arc::new(config));
    let listener = tokio::net::TcpListener::bind(addr).await?;

    info!(%addr, "stratus gateway TLS listening");

    loop {
        let (stream, _peer) = listener.accept().await?;
        let acceptor = acceptor.clone();
        let service = TowerToHyperService::new(app.clone());

        tokio::spawn(async move {
            let Ok(tls) = acceptor.accept(stream).await else {
                warn!("tls handshake failed");
                return;
            };

            if let Err(error) = hyper_util::server::conn::auto::Builder::new(TokioExecutor::new())
                .serve_connection_with_upgrades(TokioIo::new(tls), service)
                .await
            {
                warn!(%error, "tls connection error");
            }
        });
    }
}
