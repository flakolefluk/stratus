//! Optional TLS termination for the edge.
//!
//! Enabled with `GATEWAY_TLS_ADDR` plus `GATEWAY_TLS_CERT`/`GATEWAY_TLS_KEY`.
//! The HTTP listener keeps running so health checks and HTTP→HTTPS redirects
//! still work.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use axum::Router;
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::service::TowerToHyperService;
use rustls::ServerConfig;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;
use tokio_rustls::TlsAcceptor;
use tracing::{info, warn};

#[derive(Debug)]
struct SniResolver {
    default: Arc<CertifiedKey>,
    by_name: HashMap<String, Arc<CertifiedKey>>,
}

impl ResolvesServerCert for SniResolver {
    fn resolve(&self, hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        let Some(name) = hello.server_name() else {
            return Some(self.default.clone());
        };
        let name = name.to_ascii_lowercase();

        if let Some(cert) = self.by_name.get(&name) {
            return Some(cert.clone());
        }
        if let Some((_, rest)) = name.split_once('.')
            && let Some(cert) = self.by_name.get(&format!("*.{rest}"))
        {
            return Some(cert.clone());
        }

        Some(self.default.clone())
    }
}

fn certified_key(cert_path: &str, key_path: &str) -> anyhow::Result<Arc<CertifiedKey>> {
    let certs = CertificateDer::pem_file_iter(cert_path)
        .map_err(|error| anyhow::anyhow!("reading {cert_path}: {error}"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| anyhow::anyhow!("parsing {cert_path}: {error}"))?;
    let key = PrivateKeyDer::from_pem_file(key_path).map_err(|error| anyhow::anyhow!("reading {key_path}: {error}"))?;
    let signing_key = rustls::crypto::aws_lc_rs::sign::any_supported_type(&key)
        .map_err(|error| anyhow::anyhow!("unsupported key in {key_path}: {error}"))?;

    Ok(Arc::new(CertifiedKey::new(certs, signing_key)))
}

/// Load `<domain>.crt` / `<domain>.key` pairs from a directory.
fn load_certificates(directory: &Path) -> anyhow::Result<HashMap<String, Arc<CertifiedKey>>> {
    let mut certificates = HashMap::new();

    for entry in std::fs::read_dir(directory)? {
        let path = entry?.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Some(domain) = name.strip_suffix(".crt") else {
            continue;
        };
        let key_path = path.with_file_name(format!("{domain}.key"));
        if !key_path.exists() {
            continue;
        }

        let cert = certified_key(path.to_str().unwrap_or_default(), key_path.to_str().unwrap_or_default())?;
        certificates.insert(domain.to_ascii_lowercase(), cert);
    }

    Ok(certificates)
}

pub fn load_config(cert_path: &str, key_path: &str, cert_dir: Option<&str>) -> anyhow::Result<ServerConfig> {
    let default = certified_key(cert_path, key_path)?;
    let by_name = match cert_dir.map(Path::new).filter(|path| path.is_dir()) {
        Some(directory) => load_certificates(directory)?,
        None => HashMap::new(),
    };
    let names = by_name.len();

    let resolver = Arc::new(SniResolver { default, by_name });
    let mut config = ServerConfig::builder()
        .with_no_client_auth()
        .with_cert_resolver(resolver);
    config.alpn_protocols = vec![b"http/1.1".to_vec()];

    if names > 0 {
        info!(certificates = names, "loaded per-domain TLS certificates");
    }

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
