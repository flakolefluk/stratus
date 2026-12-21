//! Internal certificate authority and per-domain gateway certificates.
//!
//! Stratus issues short-lived certificates for environment domains from a local
//! CA. The CA and issued certificates live in Kubernetes Secrets; the gateway
//! reads its per-domain directory at startup, so issuing or renewing a
//! certificate rolls the gateway Deployment.

use std::collections::BTreeSet;
use std::time::Duration as StdDuration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use k8s_openapi::api::apps::v1::Deployment;
use k8s_openapi::api::core::v1::Secret;
use kube::Client;
use kube::api::{Api, ApiResource, DynamicObject, Patch, PatchParams};
use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, KeyPair, KeyUsagePurpose, SerialNumber,
};
use serde::Serialize;
use serde_json::json;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

const CA_COMMON_NAME: &str = "Stratus Local CA";
const CERTIFICATE_DAYS: i64 = 90;

#[derive(Debug, Clone, Serialize)]
pub struct CertificateInfo {
    pub hostname: String,
    pub issuer: String,
    pub expires_at: String,
    pub certificate: String,
    pub ca: String,
}

fn namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

/// Namespace of the local edge gateway (SNI certificate bundle, cert-manager
/// Certificates, and gateway rollout). The Helm chart runs the gateway in the
/// release namespace, which differs from the tenant namespace in
/// `STRATUS_NAMESPACE`; local dev keeps both in `default`.
fn gateway_namespace() -> String {
    std::env::var("STRATUS_GATEWAY_NAMESPACE")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(namespace)
}

fn ca_secret_name() -> String {
    std::env::var("STRATUS_CA_SECRET").unwrap_or_else(|_| "stratus-ca".to_string())
}

fn gateway_secret_name() -> String {
    std::env::var("STRATUS_GATEWAY_CERT_SECRET").unwrap_or_else(|_| "stratus-gateway-certificates".to_string())
}

/// Default (wildcard) certificate mounted by the gateway.
fn gateway_tls_secret_name() -> String {
    std::env::var("STRATUS_GATEWAY_TLS_SECRET").unwrap_or_else(|_| "stratus-gateway-tls".to_string())
}

/// Namespace the edge gateway runs in when a cluster does not set one.
pub fn default_edge_namespace() -> String {
    "stratus-edge".to_string()
}

fn gateway_deployment_name() -> String {
    std::env::var("STRATUS_GATEWAY_DEPLOYMENT").unwrap_or_else(|_| "stratus-gateway".to_string())
}

fn cert_manager_issuer() -> Option<String> {
    std::env::var("STRATUS_CERT_MANAGER_ISSUER")
        .ok()
        .map(|issuer| issuer.trim().to_string())
        .filter(|issuer| !issuer.is_empty())
}

fn certificate_name(hostname: &str) -> String {
    format!("stratus-cert-{}", hostname.replace('.', "-"))
}

fn certificate_secret(hostname: &str) -> String {
    format!("stratus-cert-{hostname}")
}

/// DNS SANs for a hostname. An apex domain also covers its `www.` alias so the
/// gateway can terminate HTTPS before redirecting it to the apex.
fn dns_names(hostname: &str) -> Vec<String> {
    let mut names = vec![hostname.to_string()];
    if !hostname.starts_with("www.") && hostname.contains('.') && hostname.parse::<std::net::IpAddr>().is_err() {
        names.push(format!("www.{hostname}"));
    }
    names
}

fn auto_issue_enabled() -> bool {
    std::env::var("STRATUS_AUTO_CERTIFICATES")
        .map(|value| value != "false" && value != "0")
        .unwrap_or(true)
}

fn decode(secret: &Secret, key: &str) -> Option<String> {
    secret
        .data
        .as_ref()?
        .get(key)
        .map(|value| String::from_utf8_lossy(&value.0).to_string())
}

fn ca_params() -> CertificateParams {
    let mut params = CertificateParams::new(Vec::<String>::new()).expect("CA parameters");
    params.distinguished_name.push(DnType::CommonName, CA_COMMON_NAME);
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params.key_usages = vec![
        KeyUsagePurpose::KeyCertSign,
        KeyUsagePurpose::CrlSign,
        KeyUsagePurpose::DigitalSignature,
    ];
    params.not_before = rcgen::date_time_ymd(2024, 1, 1);
    params.not_after = rcgen::date_time_ymd(2036, 1, 1);
    params
}

/// The issuer only contributes its subject and public key to leaf signatures;
/// reconstructing it from the stored key keeps signing stateless.
fn issuer(ca_key: &KeyPair) -> Result<rcgen::Certificate, String> {
    ca_params().self_signed(ca_key).map_err(|error| error.to_string())
}

async fn ensure_ca(client: &Client) -> Result<(String, String), String> {
    let secrets: Api<Secret> = Api::namespaced(client.clone(), &gateway_namespace());
    let name = ca_secret_name();

    if let Some(secret) = secrets.get_opt(&name).await.map_err(|error| error.to_string())?
        && let (Some(certificate), Some(key)) = (decode(&secret, "ca.crt"), decode(&secret, "ca.key"))
    {
        return Ok((certificate, key));
    }

    let key = KeyPair::generate().map_err(|error| error.to_string())?;
    let certificate = issuer(&key)?;
    let certificate_pem = certificate.pem();
    let key_pem = key.serialize_pem();

    secrets
        .patch(
            &name,
            &PatchParams::apply("stratus-control-plane").force(),
            &Patch::Apply(json!({
                "apiVersion": "v1",
                "kind": "Secret",
                "metadata": { "name": name, "namespace": gateway_namespace() },
                "type": "Opaque",
                "data": {
                    "ca.crt": BASE64.encode(certificate_pem.as_bytes()),
                    "ca.key": BASE64.encode(key_pem.as_bytes()),
                }
            })),
        )
        .await
        .map_err(|error| error.to_string())?;

    Ok((certificate_pem, key_pem))
}

async fn ensure_gateway_secret(secrets: &Api<Secret>, name: &str) -> Result<(), String> {
    if secrets
        .get_opt(name)
        .await
        .map_err(|error| error.to_string())?
        .is_some()
    {
        return Ok(());
    }

    secrets
        .patch(
            name,
            &PatchParams::apply("stratus-control-plane").force(),
            &Patch::Apply(json!({
                "apiVersion": "v1",
                "kind": "Secret",
                "metadata": { "name": name, "namespace": gateway_namespace() },
                "type": "Opaque",
            })),
        )
        .await
        .map_err(|error| error.to_string())?;

    Ok(())
}

async fn roll_gateway(client: &Client) -> Result<(), String> {
    roll_deployment(client, &gateway_namespace(), &gateway_deployment_name()).await
}

async fn roll_deployment(client: &Client, namespace: &str, name: &str) -> Result<(), String> {
    let deployments: Api<Deployment> = Api::namespaced(client.clone(), namespace);

    if deployments
        .get_opt(name)
        .await
        .map_err(|error| error.to_string())?
        .is_none()
    {
        return Ok(());
    }

    deployments
        .patch(
            name,
            &PatchParams::default(),
            &Patch::Merge(json!({
                "spec": {
                    "template": {
                        "metadata": {
                            "annotations": {
                                "stratus.dev/certificates": format!("{}", OffsetDateTime::now_utc().unix_timestamp_nanos())
                            }
                        }
                    }
                }
            })),
        )
        .await
        .map_err(|error| error.to_string())?;

    Ok(())
}

/// Issue (or renew) a certificate for `hostname` and publish it to the gateway.
pub async fn issue(hostname: &str) -> Result<CertificateInfo, String> {
    let hostname = hostname.trim().trim_end_matches('.').to_ascii_lowercase();
    if hostname.is_empty() || hostname.contains('/') {
        return Err("invalid hostname".to_string());
    }

    let client = Client::try_default().await.map_err(|error| error.to_string())?;

    if let Some(issuer) = cert_manager_issuer() {
        return issue_via_cert_manager(&client, &hostname, &issuer).await;
    }

    let (ca_pem, ca_key_pem) = ensure_ca(&client).await?;
    let ca_key = KeyPair::from_pem(&ca_key_pem).map_err(|error| error.to_string())?;
    let issuer = issuer(&ca_key)?;

    let now = OffsetDateTime::now_utc();
    let expires = now + time::Duration::days(CERTIFICATE_DAYS);
    let mut params = CertificateParams::new(dns_names(&hostname)).map_err(|error| error.to_string())?;
    params.distinguished_name.push(DnType::CommonName, hostname.clone());
    params.not_before = now - StdDuration::from_secs(300);
    params.not_after = expires;
    params.serial_number = Some(SerialNumber::from(rand::random::<u64>().to_be_bytes().to_vec()));
    params.key_usages = vec![KeyUsagePurpose::DigitalSignature, KeyUsagePurpose::KeyEncipherment];
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    params.use_authority_key_identifier_extension = true;

    let key = KeyPair::generate().map_err(|error| error.to_string())?;
    let certificate = params
        .signed_by(&key, &issuer, &ca_key)
        .map_err(|error| error.to_string())?;
    let certificate_pem = certificate.pem();
    let key_pem = key.serialize_pem();
    let expires_at = expires.format(&Rfc3339).map_err(|error| error.to_string())?;

    let secrets: Api<Secret> = Api::namespaced(client.clone(), &gateway_namespace());
    let secret_name = gateway_secret_name();
    ensure_gateway_secret(&secrets, &secret_name).await?;

    let mut data = serde_json::Map::new();
    data.insert(
        format!("{hostname}.crt"),
        json!(BASE64.encode(certificate_pem.as_bytes())),
    );
    data.insert(format!("{hostname}.key"), json!(BASE64.encode(key_pem.as_bytes())));
    data.insert(
        format!("{hostname}.expires"),
        json!(BASE64.encode(expires_at.as_bytes())),
    );
    data.insert(
        format!("{hostname}.issuer"),
        json!(BASE64.encode(CA_COMMON_NAME.as_bytes())),
    );
    data.insert("ca.crt".to_string(), json!(BASE64.encode(ca_pem.as_bytes())));

    secrets
        .patch(
            &secret_name,
            &PatchParams::default(),
            &Patch::Merge(json!({ "data": data })),
        )
        .await
        .map_err(|error| error.to_string())?;

    roll_gateway(&client).await?;
    let _ = sync_registered().await;

    Ok(CertificateInfo {
        hostname,
        issuer: CA_COMMON_NAME.to_string(),
        expires_at,
        certificate: certificate_pem,
        ca: ca_pem,
    })
}

/// Read the certificate stored for `hostname`, if any.
pub async fn show(hostname: &str) -> Result<Option<CertificateInfo>, String> {
    let hostname = hostname.trim().trim_end_matches('.').to_ascii_lowercase();
    let client = Client::try_default().await.map_err(|error| error.to_string())?;
    let secrets: Api<Secret> = Api::namespaced(client, &gateway_namespace());

    let Some(secret) = secrets
        .get_opt(&gateway_secret_name())
        .await
        .map_err(|error| error.to_string())?
    else {
        return Ok(None);
    };

    let Some(certificate) = decode(&secret, &format!("{hostname}.crt")) else {
        return Ok(None);
    };
    let expires_at = decode(&secret, &format!("{hostname}.expires")).unwrap_or_default();
    let issuer = decode(&secret, &format!("{hostname}.issuer")).unwrap_or_else(|| CA_COMMON_NAME.to_string());
    let ca = decode(&secret, "ca.crt").unwrap_or_default();

    Ok(Some(CertificateInfo {
        hostname,
        issuer,
        expires_at,
        certificate,
        ca,
    }))
}

/// Remove a domain's certificate when the domain is deleted.
pub async fn remove(hostname: &str) -> Result<(), String> {
    let hostname = hostname.trim().trim_end_matches('.').to_ascii_lowercase();
    let client = Client::try_default().await.map_err(|error| error.to_string())?;
    let secrets: Api<Secret> = Api::namespaced(client.clone(), &gateway_namespace());
    let name = gateway_secret_name();

    if cert_manager_issuer().is_some() {
        let certificates: Api<DynamicObject> =
            Api::namespaced_with(client.clone(), &gateway_namespace(), &certificate_resource());
        let cert_name = certificate_name(&hostname);
        if certificates
            .get_opt(&cert_name)
            .await
            .map_err(|error| error.to_string())?
            .is_some()
        {
            let _ = certificates.delete(&cert_name, &Default::default()).await;
        }
        // cert-manager leaves the target Secret behind when the Certificate is
        // deleted; remove the leaf key material explicitly.
        let _ = secrets
            .delete(&certificate_secret(&hostname), &Default::default())
            .await;
    }

    if secrets
        .get_opt(&name)
        .await
        .map_err(|error| error.to_string())?
        .is_none()
    {
        return Ok(());
    }

    let mut data = serde_json::Map::new();
    data.insert(format!("{hostname}.crt"), serde_json::Value::Null);
    data.insert(format!("{hostname}.key"), serde_json::Value::Null);
    data.insert(format!("{hostname}.expires"), serde_json::Value::Null);
    data.insert(format!("{hostname}.issuer"), serde_json::Value::Null);

    secrets
        .patch(&name, &PatchParams::default(), &Patch::Merge(json!({ "data": data })))
        .await
        .map_err(|error| error.to_string())?;

    roll_gateway(&client).await
}

/// Reissue certificates that are missing or expire within `within_days`.
pub async fn renew_due(within_days: i64) -> Result<usize, String> {
    use crate::models::Domain;

    let domains = Domain::query().get().await.map_err(|error| error.to_string())?;
    let now = OffsetDateTime::now_utc();
    let mut renewed = 0;

    for domain in domains {
        let due = match show(&domain.hostname).await? {
            None => true,
            Some(info) => OffsetDateTime::parse(&info.expires_at, &Rfc3339)
                .map(|expires| expires <= now + time::Duration::days(within_days))
                .unwrap_or(true),
        };

        if due && issue(&domain.hostname).await.is_ok() {
            renewed += 1;
        }
    }

    Ok(renewed)
}

/// Issue certificates for domains that are missing one. Used at boot and by
/// the maintenance schedule.
pub async fn backfill(hostnames: Vec<String>) -> Result<usize, String> {
    if !auto_issue_enabled() {
        return Ok(0);
    }

    let mut issued = 0;
    for hostname in hostnames {
        if show(&hostname).await?.is_some() {
            continue;
        }
        if issue(&hostname).await.is_ok() {
            issued += 1;
        }
    }

    Ok(issued)
}

/// Public hostnames that should have a certificate: environment routes and
/// managed Reverb WebSocket hosts across every cluster. Internal Service names
/// are skipped; cert-manager cannot issue for them.
pub async fn route_hostnames() -> Result<Vec<String>, String> {
    let mut hosts = BTreeSet::new();

    for scope in crate::services::clusters::candidate_scopes().await? {
        let resources = scope.resources();
        for (kind, plural) in [("Environment", "environments"), ("Reverb", "reverbs")] {
            let Ok(items) = resources.list_all(kind, plural).await else {
                continue;
            };
            for item in items {
                let Some(list) = item.pointer("/spec/hosts").and_then(serde_json::Value::as_array) else {
                    continue;
                };
                for host in list.iter().filter_map(serde_json::Value::as_str) {
                    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
                    if !host.is_empty() && !host.ends_with(".svc.cluster.local") && host != "localhost" {
                        hosts.insert(host);
                    }
                }
            }
        }
    }

    Ok(hosts.into_iter().collect())
}

/// Issue certificates for every route host that is missing one. Used by the
/// scheduled sweep and after deploy/preview/Reverb changes so a fresh host gets
/// TLS without an operator calling the issue endpoint.
pub async fn backfill_routes() -> Result<usize, String> {
    if !auto_issue_enabled() {
        return Ok(0);
    }

    let hosts = route_hostnames().await?;
    backfill(hosts).await
}

/// Kick a background certificate backfill without delaying the caller.
pub fn kick_backfill() {
    if !auto_issue_enabled() {
        return;
    }

    laravel::task::spawn(async {
        if let Err(error) = backfill_routes().await {
            tracing::warn!(%error, "certificate backfill failed");
        }
    });
}

/// cert-manager condition reasons that mean issuance will not recover on its
/// own; everything else (`DoesNotExist`, `Issuing`) is worth polling through.
fn fatal_certificate_reason(reason: &str) -> bool {
    matches!(reason, "Failed" | "Denied" | "InvalidRequest")
}

fn certificate_resource() -> ApiResource {
    ApiResource {
        group: "cert-manager.io".to_string(),
        version: "v1".to_string(),
        api_version: "cert-manager.io/v1".to_string(),
        kind: "Certificate".to_string(),
        plural: "certificates".to_string(),
    }
}

async fn issue_via_cert_manager(client: &Client, hostname: &str, issuer: &str) -> Result<CertificateInfo, String> {
    let namespace = gateway_namespace();
    let certificates: Api<DynamicObject> = Api::namespaced_with(client.clone(), &namespace, &certificate_resource());
    let name = certificate_name(hostname);
    let secret_name = certificate_secret(hostname);
    let dns_names = dns_names(hostname);

    certificates
        .patch(
            &name,
            &PatchParams::apply("stratus-control-plane").force(),
            &Patch::Apply(json!({
                "apiVersion": "cert-manager.io/v1",
                "kind": "Certificate",
                "metadata": { "name": name, "namespace": namespace },
                "spec": {
                    "secretName": secret_name,
                    "dnsNames": dns_names,
                    "issuerRef": {
                        "name": issuer,
                        "kind": "ClusterIssuer",
                        "group": "cert-manager.io",
                    },
                    "duration": "2160h",
                    "renewBefore": "720h",
                }
            })),
        )
        .await
        .map_err(|error| format!("creating Certificate: {error}"))?;

    let mut not_after = None;
    for _ in 0..60 {
        if let Some(certificate) = certificates.get_opt(&name).await.map_err(|error| error.to_string())? {
            let ready = certificate
                .data
                .pointer("/status/conditions")
                .and_then(serde_json::Value::as_array)
                .and_then(|conditions| {
                    conditions
                        .iter()
                        .find(|condition| condition.get("type").and_then(serde_json::Value::as_str) == Some("Ready"))
                });
            if ready
                .and_then(|condition| condition.get("status"))
                .and_then(serde_json::Value::as_str)
                == Some("True")
            {
                not_after = certificate
                    .data
                    .pointer("/status/notAfter")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string);
                break;
            }
            // `Ready=False` is normal while the order is being fulfilled
            // (`DoesNotExist`/`Issuing`); only a terminal reason is fatal.
            if ready
                .and_then(|condition| condition.get("status"))
                .and_then(serde_json::Value::as_str)
                == Some("False")
                && ready
                    .and_then(|condition| condition.get("reason"))
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(fatal_certificate_reason)
            {
                let message = ready
                    .and_then(|condition| condition.get("message"))
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("certificate is not ready");
                return Err(format!("cert-manager: {message}"));
            }
        }
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    }

    let secrets: Api<Secret> = Api::namespaced(client.clone(), &namespace);
    let secret = secrets
        .get_opt(&secret_name)
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "cert-manager did not create the TLS secret".to_string())?;
    let certificate_pem = decode(&secret, "tls.crt").ok_or_else(|| "missing tls.crt".to_string())?;
    let key_pem = decode(&secret, "tls.key").ok_or_else(|| "missing tls.key".to_string())?;
    let ca_pem = secrets
        .get_opt("stratus-ca")
        .await
        .ok()
        .flatten()
        .and_then(|secret| decode(&secret, "ca.crt"))
        .unwrap_or_default();
    let expires_at = not_after.unwrap_or_default();

    let gateway_secret = gateway_secret_name();
    ensure_gateway_secret(&secrets, &gateway_secret).await?;
    let mut data = serde_json::Map::new();
    data.insert(
        format!("{hostname}.crt"),
        json!(BASE64.encode(certificate_pem.as_bytes())),
    );
    data.insert(format!("{hostname}.key"), json!(BASE64.encode(key_pem.as_bytes())));
    data.insert(
        format!("{hostname}.expires"),
        json!(BASE64.encode(expires_at.as_bytes())),
    );
    data.insert(format!("{hostname}.issuer"), json!(BASE64.encode(issuer.as_bytes())));
    data.insert("ca.crt".to_string(), json!(BASE64.encode(ca_pem.as_bytes())));

    secrets
        .patch(
            &gateway_secret,
            &PatchParams::default(),
            &Patch::Merge(json!({ "data": data })),
        )
        .await
        .map_err(|error| error.to_string())?;

    roll_gateway(client).await?;
    let _ = sync_registered().await;

    Ok(CertificateInfo {
        hostname: hostname.to_string(),
        issuer: format!("cert-manager:{issuer}"),
        expires_at,
        certificate: certificate_pem,
        ca: ca_pem,
    })
}

/// Days until expiry and a renewal state (`ok`, `due`, `expired`, `missing`).
pub fn certificate_state(expires_at: &str, now: OffsetDateTime) -> (Option<i64>, &'static str) {
    let Ok(expires) = OffsetDateTime::parse(expires_at, &Rfc3339) else {
        return (None, "missing");
    };
    let days = (expires - now).whole_days();

    let state = if days < 0 {
        "expired"
    } else if days <= 30 {
        "due"
    } else {
        "ok"
    };

    (Some(days), state)
}

/// Dashboard/API summary of a domain's certificate, including renewal state.
pub fn summary(hostname: &str, certificate: Option<&CertificateInfo>) -> serde_json::Value {
    match certificate {
        Some(info) => {
            let (days, state) = certificate_state(&info.expires_at, OffsetDateTime::now_utc());
            json!({
                "hostname": hostname,
                "issuer": info.issuer,
                "expires_at": info.expires_at,
                "days_remaining": days,
                "state": state,
            })
        }
        None => json!({
            "hostname": hostname,
            "issuer": null,
            "expires_at": null,
            "days_remaining": null,
            "state": "missing",
        }),
    }
}

/// Copy the gateway TLS material to every registered cluster that has an edge.
pub async fn sync_registered() -> Result<usize, String> {
    let clusters = crate::models::Cluster::query()
        .get()
        .await
        .map_err(|error| error.to_string())?;

    let mut synced = 0;
    for cluster in clusters {
        if cluster.gateway_url.is_none() {
            continue;
        }
        let namespace = cluster.edge_namespace.clone().unwrap_or_else(default_edge_namespace);

        if sync_cluster(&cluster.name, &namespace).await.is_ok() {
            synced += 1;
        }
    }

    Ok(synced)
}

/// Publish the wildcard and per-domain Secrets into a remote edge namespace.
pub async fn sync_cluster(name: &str, edge_namespace: &str) -> Result<(), String> {
    let target = crate::services::clusters::target(name).await?;
    let local = Client::try_default().await.map_err(|error| error.to_string())?;
    let source: Api<Secret> = Api::namespaced(local, &gateway_namespace());

    // The edge namespace is owned by the gateway chart; syncing into a
    // missing namespace fails and is retried with maintenance:sync-certificates.
    let destination: Api<Secret> = Api::namespaced(target.client.clone(), edge_namespace);
    for secret_name in [gateway_secret_name(), gateway_tls_secret_name()] {
        let Some(mut secret) = source.get_opt(&secret_name).await.map_err(|error| error.to_string())? else {
            continue;
        };
        secret.metadata.namespace = Some(edge_namespace.to_string());
        secret.metadata.resource_version = None;
        secret.metadata.uid = None;
        secret.metadata.creation_timestamp = None;
        secret.metadata.managed_fields = None;
        secret.metadata.owner_references = None;

        let _ = destination.delete(&secret_name, &Default::default()).await;
        destination
            .create(&Default::default(), &secret)
            .await
            .map_err(|error| error.to_string())?;
    }

    // The gateway loads its certificate directory at startup.
    roll_deployment(&target.client, edge_namespace, &gateway_deployment_name()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_certificate_expiry() {
        let now = OffsetDateTime::parse("2026-12-07T00:00:00Z", &Rfc3339).unwrap();

        assert_eq!(certificate_state("2027-03-07T00:00:00Z", now), (Some(90), "ok"));
        assert_eq!(certificate_state("2026-12-27T00:00:00Z", now), (Some(20), "due"));
        assert_eq!(certificate_state("2026-12-06T00:00:00Z", now), (Some(-1), "expired"));
        assert_eq!(certificate_state("nonsense", now), (None, "missing"));
    }

    #[test]
    fn issuer_reconstruction_keeps_the_common_name() {
        let key = KeyPair::generate().unwrap();
        let certificate = issuer(&key).unwrap();
        assert!(certificate.pem().contains("BEGIN CERTIFICATE"));
        assert_eq!(CA_COMMON_NAME, "Stratus Local CA");
    }

    #[test]
    fn only_terminal_certificate_reasons_fail_the_wait() {
        assert!(!fatal_certificate_reason("DoesNotExist"));
        assert!(!fatal_certificate_reason("Issuing"));
        assert!(fatal_certificate_reason("Failed"));
        assert!(fatal_certificate_reason("Denied"));
        assert!(fatal_certificate_reason("InvalidRequest"));
    }

    #[test]
    fn ca_secret_and_gateway_secret_have_distinct_defaults() {
        assert_ne!(ca_secret_name(), gateway_secret_name());
    }

    #[test]
    fn cert_manager_certificate_and_target_secret_names() {
        assert_eq!(certificate_name("app.example.com"), "stratus-cert-app-example-com");
        assert_eq!(certificate_secret("app.example.com"), "stratus-cert-app.example.com");
    }

    #[test]
    fn apex_domains_also_cover_the_www_alias() {
        assert_eq!(
            dns_names("example.com"),
            vec!["example.com".to_string(), "www.example.com".to_string()]
        );
        assert_eq!(dns_names("www.example.com"), vec!["www.example.com".to_string()]);
        assert_eq!(dns_names("localhost"), vec!["localhost".to_string()]);
        assert_eq!(dns_names("127.0.0.1"), vec!["127.0.0.1".to_string()]);
    }
}
