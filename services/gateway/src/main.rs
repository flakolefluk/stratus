//! Stratus edge gateway.
//!
//! Host → upstream proxying, dynamic routes from `Environment` CRs, and
//! scale-to-zero wake/idle handling.

mod tls;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use futures_util::future::join_all;
use futures_util::{SinkExt, StreamExt};
use hyper::upgrade;
use hyper_util::rt::TokioIo;
use k8s_openapi::api::apps::v1::Deployment as K8sDeployment;
use k8s_openapi::api::core::v1::{Endpoints, Secret};
use kube::api::{Api, ApiResource, DynamicObject, Patch, PatchParams};
use serde_json::json;
use stratus_gateway::{
    Metrics, RateLimiter, ResponseCache, RouteTarget, Routes, WakeRegistry, cache_ttl, cacheable_request, dynamic,
    is_static_path,
};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::RwLock;
use tokio::time::sleep;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::Role;
use tokio_tungstenite::{WebSocketStream, connect_async};
use tower_http::compression::CompressionLayer;
use tower_http::trace::TraceLayer;
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

#[derive(Clone)]
struct AppState {
    routes: Arc<RwLock<Routes>>,
    wake: Arc<WakeRegistry>,
    http: reqwest::Client,
    kube: Option<kube::Client>,
    scaled_down: Arc<Mutex<HashSet<String>>>,
    waking: Arc<Mutex<HashSet<String>>>,
    limiter: Option<Arc<RateLimiter>>,
    target_limiters: Arc<Mutex<HashMap<String, Arc<RateLimiter>>>>,
    cache: Arc<ResponseCache>,
    static_ttl: Duration,
    force_https: bool,
    secrets: Arc<SecretCache>,
    metrics: Arc<Metrics>,
}

type SecretEntry = (Instant, Option<(String, String)>);

/// Caches Basic-auth credentials read from Kubernetes Secrets.
struct SecretCache {
    client: Option<kube::Client>,
    entries: Mutex<HashMap<String, SecretEntry>>,
}

impl SecretCache {
    fn new(client: Option<kube::Client>) -> Self {
        Self {
            client,
            entries: Mutex::new(HashMap::new()),
        }
    }

    async fn credentials(&self, namespace: &str, name: &str) -> Option<(String, String)> {
        let key = format!("{namespace}/{name}");

        {
            let entries = self.entries.lock().expect("secret cache poisoned");
            if let Some((stored, credentials)) = entries.get(&key)
                && stored.elapsed() < Duration::from_secs(15)
            {
                return credentials.clone();
            }
        }

        let client = self.client.clone()?;
        let secrets: Api<Secret> = Api::namespaced(client, namespace);
        let credentials = match secrets.get_opt(name).await {
            Ok(Some(secret)) => {
                let data = secret.data.unwrap_or_default();
                let read = |key: &str| data.get(key).map(|value| String::from_utf8_lossy(&value.0).to_string());

                read("username").zip(read("password"))
            }
            _ => None,
        };

        self.entries
            .lock()
            .expect("secret cache poisoned")
            .insert(key, (Instant::now(), credentials.clone()));

        credentials
    }
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }

    left.iter().zip(right).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
}

fn basic_auth_ok(headers: &HeaderMap, username: &str, password: &str) -> bool {
    use base64::Engine;

    let Some(value) = headers.get(header::AUTHORIZATION).and_then(|value| value.to_str().ok()) else {
        return false;
    };
    let Some(encoded) = value.strip_prefix("Basic ").or_else(|| value.strip_prefix("basic ")) else {
        return false;
    };
    let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(encoded.trim()) else {
        return false;
    };
    let Ok(decoded) = String::from_utf8(decoded) else {
        return false;
    };
    let Some((user, pass)) = decoded.split_once(':') else {
        return false;
    };

    constant_time_eq(user.as_bytes(), username.as_bytes()) & constant_time_eq(pass.as_bytes(), password.as_bytes())
}

/// Set by `route_request` when a request is routed to a canary upstream so the
/// metrics middleware can attribute the response to the canary.
#[derive(Clone)]
struct CanaryFlag(Arc<AtomicBool>);

/// Holds a host awake for the lifetime of a WebSocket connection, including
/// the wake-up and handshake window.
struct ConnectionGuard {
    wake: Arc<WakeRegistry>,
    host: String,
}

impl ConnectionGuard {
    fn new(wake: Arc<WakeRegistry>, host: impl Into<String>) -> Self {
        let host = host.into();
        wake.begin_connection(&host);
        Self { wake, host }
    }
}

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        self.wake.end_connection(&self.host);
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // reqwest and kube pull rustls with different providers; pick one explicitly.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();

    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .init();

    let static_routes = Routes::parse(&std::env::var("GATEWAY_ROUTES").unwrap_or_default());
    if static_routes.is_empty() {
        info!("no static GATEWAY_ROUTES; waiting for Environment CRs");
    }

    let routes = Arc::new(RwLock::new(static_routes.clone()));
    let wake = Arc::new(WakeRegistry::with_default_idle());
    let scaled_down = Arc::new(Mutex::new(HashSet::new()));
    let waking = Arc::new(Mutex::new(HashSet::new()));

    let cache = Arc::new(ResponseCache::new(
        std::env::var("GATEWAY_CACHE_BYTES")
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(64 * 1024 * 1024),
        Duration::from_secs(
            std::env::var("GATEWAY_CACHE_MAX_TTL_SECONDS")
                .ok()
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(300)
                .max(1),
        ),
    ));

    let kube = kube::Client::try_default().await.ok();
    let kube = match kube {
        Some(client) => {
            tokio::spawn(dynamic::watch_routes(
                client.clone(),
                routes.clone(),
                static_routes,
                cache.clone(),
            ));
            tokio::spawn(idle_watcher(
                routes.clone(),
                wake.clone(),
                client.clone(),
                scaled_down.clone(),
                waking.clone(),
            ));
            Some(client)
        }
        None => {
            warn!("no Kubernetes client; using static routes without wake");
            None
        }
    };

    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(60))
        .build()?;

    let per_second = std::env::var("GATEWAY_RATE_LIMIT_RPS")
        .ok()
        .and_then(|value| value.parse::<f64>().ok())
        .unwrap_or(50.0);
    let burst = std::env::var("GATEWAY_RATE_LIMIT_BURST")
        .ok()
        .and_then(|value| value.parse::<f64>().ok())
        .unwrap_or(100.0)
        .max(1.0);
    // Global per-host + client-IP ceiling. Per-environment limits below only
    // tighten this bucket; they cannot raise an environment above it.
    let limiter = (per_second > 0.0).then(|| Arc::new(RateLimiter::new(per_second, burst)));
    if limiter.is_some() {
        info!(per_second, burst, "gateway rate limiting enabled");
    }

    let cache_bytes = std::env::var("GATEWAY_CACHE_BYTES")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(64 * 1024 * 1024);
    let cache_ttl_seconds = std::env::var("GATEWAY_CACHE_MAX_TTL_SECONDS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(300)
        .max(1);
    let secrets = Arc::new(SecretCache::new(kube.clone()));
    let metrics = Arc::new(Metrics::new());
    let static_ttl_seconds = std::env::var("GATEWAY_CACHE_STATIC_TTL_SECONDS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(300);
    let static_ttl = Duration::from_secs(static_ttl_seconds);
    if cache.enabled() {
        info!(
            cache_bytes,
            cache_ttl_seconds, static_ttl_seconds, "gateway response cache enabled"
        );
    }

    let force_https = matches!(std::env::var("GATEWAY_REDIRECT_HTTPS").as_deref(), Ok("1") | Ok("true"));

    let state = AppState {
        routes,
        wake,
        http,
        kube,
        scaled_down,
        waking,
        limiter,
        target_limiters: Arc::new(Mutex::new(HashMap::new())),
        cache,
        static_ttl,
        force_https,
        secrets,
        metrics,
    };

    let app = Router::new()
        .route("/healthz", get(health))
        .fallback(route_request)
        .with_state(state.clone())
        .layer(axum::middleware::from_fn(security_headers))
        .layer(axum::middleware::from_fn_with_state(state.clone(), record_metrics))
        .layer(TraceLayer::new_for_http())
        .layer(CompressionLayer::new());

    let tls_addr = std::env::var("GATEWAY_TLS_ADDR").unwrap_or_default();
    if !tls_addr.is_empty() {
        let cert = std::env::var("GATEWAY_TLS_CERT")
            .map_err(|_| anyhow::anyhow!("GATEWAY_TLS_ADDR is set but GATEWAY_TLS_CERT is not"))?;
        let key = std::env::var("GATEWAY_TLS_KEY")
            .map_err(|_| anyhow::anyhow!("GATEWAY_TLS_ADDR is set but GATEWAY_TLS_KEY is not"))?;
        let cert_dir = std::env::var("GATEWAY_TLS_CERT_DIR").ok();
        let config = tls::load_config(&cert, &key, cert_dir.as_deref())?;

        let tls_app = app.clone().layer(axum::middleware::from_fn(mark_https));

        tokio::spawn(async move {
            if let Err(error) = tls::serve(tls_app, &tls_addr, config).await {
                warn!(%error, "tls server stopped");
            }
        });
    }

    if let Ok(metrics_address) = std::env::var("GATEWAY_METRICS_ADDR")
        && !metrics_address.is_empty()
    {
        let metrics_app = Router::new()
            .route("/metrics", get(metrics_text))
            .with_state(state.clone());
        match tokio::net::TcpListener::bind(&metrics_address).await {
            Ok(listener) => {
                info!(%metrics_address, "gateway metrics listening");
                tokio::spawn(async move {
                    if let Err(error) = axum::serve(listener, metrics_app).await {
                        warn!(%error, "metrics server stopped");
                    }
                });
            }
            Err(error) => warn!(%metrics_address, %error, "metrics listener failed"),
        }
    }

    let address = std::env::var("GATEWAY_ADDR").unwrap_or_else(|_| "0.0.0.0:8080".to_string());
    let listener = tokio::net::TcpListener::bind(&address).await?;

    info!(%address, "stratus gateway listening");
    axum::serve(listener, app).await?;

    Ok(())
}

async fn health() -> &'static str {
    "ok"
}

async fn metrics_text(State(state): State<AppState>) -> String {
    state.metrics.render(state.routes.read().await.len())
}

async fn record_metrics(State(state): State<AppState>, mut request: Request, next: Next) -> Response {
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .map(|host| host.split(':').next().unwrap_or(host).to_ascii_lowercase());
    let canary = CanaryFlag(Arc::new(AtomicBool::new(false)));
    request.extensions_mut().insert(canary.clone());

    let response = next.run(request).await;
    let status = response.status().as_u16();
    state.metrics.record_status(status);
    if let Some(host) = host {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs())
            .unwrap_or_default();
        state.metrics.record_host(&host, now, status);
        if canary.0.load(Ordering::Relaxed) {
            state.metrics.record_canary(&host, status);
        }
    }
    response
}

/// Marks requests that arrived over the TLS listener so the redirect logic can
/// tell them apart from plain HTTP.
async fn mark_https(mut request: Request, next: Next) -> Response {
    request
        .headers_mut()
        .insert("x-forwarded-proto", HeaderValue::from_static("https"));

    next.run(request).await
}

async fn security_headers(request: Request, next: Next) -> Response {
    static REQUEST_ID: AtomicU64 = AtomicU64::new(1);

    let mut response = next.run(request).await;
    let request_id = format!(
        "stratus-{:x}-{:x}",
        std::process::id(),
        REQUEST_ID.fetch_add(1, Ordering::Relaxed)
    );
    let headers = response.headers_mut();

    if let Ok(value) = HeaderValue::from_str(&request_id) {
        headers.entry("x-stratus-request-id").or_insert(value);
    }

    response
}

fn client_ip(headers: &HeaderMap) -> Option<&str> {
    headers
        .get("x-forwarded-for")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(',').next())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .or_else(|| {
            headers
                .get("x-real-ip")
                .and_then(|value| value.to_str().ok())
                .map(str::trim)
                .filter(|value| !value.is_empty())
        })
}

fn client_key(headers: &HeaderMap, host: &str) -> String {
    format!("{host}:{}", client_ip(headers).unwrap_or("unknown"))
}

/// Splits a `Host` header value into its hostname and optional port.
fn split_host_port(host: &str) -> (&str, Option<&str>) {
    if let Some(rest) = host.strip_prefix('[')
        && let Some(end) = rest.find(']')
    {
        let name_len = end + 2;
        let port = rest[end + 1..].strip_prefix(':').filter(|port| !port.is_empty());
        return (&host[..name_len], port);
    }

    match host.rsplit_once(':') {
        Some((name, port)) if !name.contains(':') && !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => {
            (name, Some(port))
        }
        _ => (host, None),
    }
}

/// Returns a canonical `www.` → apex redirect when the apex host is explicitly
/// routed and the `www.` alias is not routed itself. A plain HTTP alias goes
/// straight to HTTPS when the apex (or the gateway globally) forces HTTPS.
fn www_redirect(
    routes: &Routes,
    host: &str,
    path_and_query: &str,
    is_https: bool,
    force_https: bool,
) -> Option<String> {
    let (hostname, port) = split_host_port(host);
    let hostname = hostname.to_ascii_lowercase();
    let apex = hostname.strip_prefix("www.")?;
    if apex.is_empty() {
        return None;
    }

    if !routes.matches(apex) || routes.matches(&hostname) {
        return None;
    }

    let apex_forces_https = force_https || routes.resolve(apex).is_some_and(|target| target.force_https);
    let scheme = if is_https || apex_forces_https { "https" } else { "http" };
    let port = port.map(|port| format!(":{port}")).unwrap_or_default();
    Some(format!("{scheme}://{apex}{port}{path_and_query}"))
}

async fn route_request(State(state): State<AppState>, request: Request) -> Response {
    let (parts, body) = request.into_parts();

    let host = parts
        .headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_string();

    let path_and_query = parts
        .uri
        .path_and_query()
        .map(|value| value.as_str())
        .unwrap_or("/")
        .to_string();

    let target = {
        let routes = state.routes.read().await;
        routes.resolve(&host).cloned()
    };

    let forwarded_https = parts
        .headers
        .get("x-forwarded-proto")
        .and_then(|value| value.to_str().ok())
        == Some("https");

    if !is_websocket_upgrade(&parts.headers)
        && let Some(location) = www_redirect(
            &*state.routes.read().await,
            &host,
            &path_and_query,
            forwarded_https,
            state.force_https,
        )
    {
        return (StatusCode::PERMANENT_REDIRECT, [(header::LOCATION, location)]).into_response();
    }

    let Some(mut target) = target else {
        return (StatusCode::NOT_FOUND, format!("no route for host: {host}")).into_response();
    };

    if (state.force_https || target.force_https) && !host.is_empty() && !forwarded_https {
        let location = format!("https://{host}{path_and_query}");
        return (StatusCode::PERMANENT_REDIRECT, [(header::LOCATION, location)]).into_response();
    }

    if let Some(limit) = target.max_body_bytes
        && parts
            .headers
            .get(header::CONTENT_LENGTH)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<u64>().ok())
            .is_some_and(|length| length > limit)
    {
        return (StatusCode::PAYLOAD_TOO_LARGE, "request body is too large").into_response();
    }

    if target.blocks_path(parts.uri.path()) {
        return (StatusCode::FORBIDDEN, "this path is blocked for the environment").into_response();
    }

    if !target.allowed_cidrs.is_empty() {
        let allowed = client_ip(&parts.headers)
            .and_then(|ip| ip.parse::<std::net::IpAddr>().ok())
            .is_some_and(|ip| target.allows_ip(ip));

        if !allowed {
            return (StatusCode::FORBIDDEN, "this environment does not allow your address").into_response();
        }
    }

    if let Some(message) = target.maintenance_message.clone() {
        state.metrics.inc(&state.metrics.maintenance_responses);
        return maintenance_response(&message, target.sends_security_headers());
    }

    if target.paused {
        state.metrics.inc(&state.metrics.paused_responses);
        return paused_response(target.sends_security_headers());
    }

    let weighted = target.canary_weight > 0 && random_percent() < target.canary_weight;
    let canary_selected = target.canary_upstream.is_some() && (wants_canary(&parts.headers) || weighted);
    if canary_selected {
        if let Some(flag) = parts.extensions.get::<CanaryFlag>() {
            flag.0.store(true, Ordering::Relaxed);
        }
        state.metrics.inc(&state.metrics.canary_requests);
        if let Some(upstream) = target.canary_upstream.clone() {
            target.upstream = upstream;
        }
        target.scale_to_zero = false;
    }

    if let Some(secret) = &target.basic_auth_secret {
        let credentials = state.secrets.credentials(&target.namespace, secret).await;
        let authorized = credentials
            .as_ref()
            .is_some_and(|(username, password)| basic_auth_ok(&parts.headers, username, password));

        if !authorized {
            let mut response = (StatusCode::UNAUTHORIZED, "authentication required").into_response();
            response.headers_mut().insert(
                header::WWW_AUTHENTICATE,
                HeaderValue::from_static("Basic realm=\"Stratus\""),
            );
            return response;
        }
    }

    let host_key = host.split(':').next().unwrap_or(&host);

    if let Some(limiter) = &state.limiter
        && !limiter.allow(&client_key(&parts.headers, host_key))
    {
        let mut response = (StatusCode::TOO_MANY_REQUESTS, "rate limit exceeded").into_response();
        response
            .headers_mut()
            .insert("retry-after", HeaderValue::from_static("1"));
        return response;
    }

    // Per-environment limiter: secondary to the global ceiling above, so the
    // effective rate is min(global, target).
    if let Some((per_second, burst)) = target.rate_limit {
        let key = format!("{}:{per_second}:{burst}", target.environment);
        let limiter = {
            let mut limiters = state.target_limiters.lock().expect("target limiters poisoned");
            limiters
                .entry(key)
                .or_insert_with(|| Arc::new(RateLimiter::new(per_second, burst)))
                .clone()
        };

        if !limiter.allow(&client_key(&parts.headers, host_key)) {
            let mut response = (StatusCode::TOO_MANY_REQUESTS, "rate limit exceeded").into_response();
            response
                .headers_mut()
                .insert("retry-after", HeaderValue::from_static("1"));
            return response;
        }
    }

    let websocket = is_websocket_upgrade(&parts.headers);
    let cacheable = state.cache.enabled() && !websocket && cacheable_request(parts.method.as_str(), &parts.headers);
    let cache_key = format!(
        "{} {host_key}{path_and_query}{}",
        parts.method,
        if canary_selected { " canary" } else { "" }
    );

    if cacheable && let Some(hit) = state.cache.get(&cache_key, Instant::now()) {
        state.metrics.inc(&state.metrics.cache_hits);
        let mut builder = Response::builder().status(hit.status);
        for (name, value) in hit.headers {
            builder = builder.header(name, value);
        }
        let mut response = builder
            .header("x-cache", "hit")
            .body(Body::from(hit.body))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
        if target.sends_security_headers() {
            insert_security_headers(response.headers_mut());
        }
        return response;
    }

    let connection = websocket.then(|| ConnectionGuard::new(state.wake.clone(), host_key));
    let was_asleep = state
        .wake
        .touch_with(host_key, Duration::from_secs(target.sleep_seconds.max(1)));
    state.scaled_down.lock().expect("scaled set poisoned").remove(host_key);

    if target.scale_to_zero && target.is_managed() && was_asleep {
        state.metrics.inc(&state.metrics.wakes);
        let started = Instant::now();
        // Skip idle scale-down while the wake rollout is in flight: PHP-FPM
        // warm-up can be longer than a short sleep timeout.
        state
            .waking
            .lock()
            .expect("waking set poisoned")
            .insert(host_key.to_string());
        let wake_result = wake_environment(&state, &target).await;
        state.waking.lock().expect("waking set poisoned").remove(host_key);

        match wake_result {
            Ok(()) => {
                state
                    .wake
                    .touch_with(host_key, Duration::from_secs(target.sleep_seconds.max(1)));
                state
                    .metrics
                    .record_wake(host_key, started.elapsed().as_millis() as u64);
            }
            Err(error) => {
                warn!(%host, %error, "wake failed");
                return (
                    StatusCode::SERVICE_UNAVAILABLE,
                    format!("environment is waking: {error}"),
                )
                    .into_response();
            }
        }
    }

    if websocket {
        state.metrics.inc(&state.metrics.websockets);
        let upstream = if target.sticky_ws {
            let endpoints = reverb_endpoints(&state, &target).await;
            choose_sticky_endpoint(&endpoints)
        } else {
            None
        };

        return proxy_websocket(
            &target,
            parts,
            body,
            &host,
            &path_and_query,
            connection.expect("websocket connection guard"),
            upstream.as_deref(),
        )
        .await;
    }

    if target.fan_out && is_pusher_event_publish(parts.method.as_str(), &path_and_query) {
        let endpoints = reverb_endpoints(&state, &target).await;
        if endpoints.len() > 1 {
            return fan_out_event(&state, &parts, body, &host, &path_and_query, endpoints).await;
        }
    }

    let url = format!("{}{}", target.upstream, path_and_query);

    let body = match axum::body::to_bytes(body, 10 * 1024 * 1024).await {
        Ok(body) => body,
        Err(error) => {
            return (StatusCode::PAYLOAD_TOO_LARGE, error.to_string()).into_response();
        }
    };

    let mut headers = reqwest::header::HeaderMap::new();
    for (name, value) in parts.headers.iter() {
        if is_hop_by_hop(name.as_str()) {
            continue;
        }

        let Ok(name) = reqwest::header::HeaderName::from_bytes(name.as_str().as_bytes()) else {
            continue;
        };
        let Ok(value) = reqwest::header::HeaderValue::from_bytes(value.as_bytes()) else {
            continue;
        };
        headers.append(name, value);
    }

    if let Ok(value) = reqwest::header::HeaderValue::from_str(&host) {
        headers.insert("x-forwarded-host", value);
    }
    headers.insert("x-forwarded-proto", reqwest::header::HeaderValue::from_static("http"));

    let upstream_request = state
        .http
        .request(parts.method.clone(), &url)
        .headers(headers)
        .body(body);

    let upstream_response = match upstream_request.send().await {
        Ok(response) => response,
        Err(error) => {
            warn!(%host, %url, %error, "upstream request failed");
            state.metrics.inc(&state.metrics.upstream_errors);
            return (StatusCode::BAD_GATEWAY, error.to_string()).into_response();
        }
    };

    let status = upstream_response.status();
    let response_headers = upstream_response.headers().clone();
    let mut builder = Response::builder().status(status);

    for (name, value) in &response_headers {
        if is_hop_by_hop(name.as_str()) {
            continue;
        }
        builder = builder.header(name, value);
    }

    if canary_selected {
        builder = builder.header("x-stratus-canary", "true");
    }

    match upstream_response.bytes().await {
        Ok(body) => {
            let ttl = cache_ttl(&response_headers, Duration::from_secs(300)).or_else(|| {
                (!state.static_ttl.is_zero()
                    && !response_headers.contains_key(header::CACHE_CONTROL)
                    && is_static_path(&path_and_query))
                .then_some(state.static_ttl)
            });

            if cacheable
                && status == StatusCode::OK
                && let Some(ttl) = ttl
            {
                let pairs = response_headers
                    .iter()
                    .filter(|(name, _)| !is_hop_by_hop(name.as_str()))
                    .filter(|(name, _)| !SECURITY_HEADERS.iter().any(|(security, _)| name == security))
                    .filter_map(|(name, value)| value.to_str().ok().map(|value| (name.to_string(), value.to_string())))
                    .collect();
                state
                    .cache
                    .insert(&cache_key, status.as_u16(), pairs, body.to_vec(), ttl, Instant::now());
            }

            if cacheable {
                builder = builder.header("x-cache", "miss");
            }

            let mut response = builder
                .body(Body::from(body))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
            if target.sends_security_headers() {
                insert_security_headers(response.headers_mut());
            }
            response
        }
        Err(error) => (StatusCode::BAD_GATEWAY, error.to_string()).into_response(),
    }
}

async fn proxy_websocket(
    target: &RouteTarget,
    parts: axum::http::request::Parts,
    body: Body,
    host: &str,
    path_and_query: &str,
    connection: ConnectionGuard,
    upstream: Option<&str>,
) -> Response {
    let Some(key) = parts
        .headers
        .get("sec-websocket-key")
        .and_then(|value| value.to_str().ok())
    else {
        return (StatusCode::BAD_REQUEST, "missing Sec-WebSocket-Key").into_response();
    };

    let upstream_url = websocket_url(upstream.unwrap_or(&target.upstream), path_and_query);
    let mut upstream_request = match upstream_url.as_str().into_client_request() {
        Ok(request) => request,
        Err(error) => {
            return (StatusCode::BAD_REQUEST, error.to_string()).into_response();
        }
    };

    {
        let headers = upstream_request.headers_mut();
        for (name, value) in &parts.headers {
            if should_forward_websocket_header(name.as_str()) {
                headers.insert(name.clone(), value.clone());
            }
        }

        if let Ok(value) = axum::http::HeaderValue::from_str(host) {
            headers.insert(header::HOST, value);
        }
    }

    let (upstream, upstream_response) = match connect_async(upstream_request).await {
        Ok(pair) => pair,
        Err(error) => {
            warn!(%host, %upstream_url, %error, "websocket upstream failed");
            return (StatusCode::BAD_GATEWAY, format!("websocket upstream failed: {error}")).into_response();
        }
    };

    let mut builder = Response::builder()
        .status(StatusCode::SWITCHING_PROTOCOLS)
        .header(header::UPGRADE, "websocket")
        .header(header::CONNECTION, "upgrade")
        .header("sec-websocket-accept", derive_accept_key(key.as_bytes()));

    if let Some(protocol) = upstream_response.headers().get("sec-websocket-protocol") {
        builder = builder.header("sec-websocket-protocol", protocol);
    }

    let on_upgrade = upgrade::on(Request::from_parts(parts, body));
    tokio::spawn(async move {
        match on_upgrade.await {
            Ok(upgraded) => {
                let client = WebSocketStream::from_raw_socket(TokioIo::new(upgraded), Role::Server, None).await;
                pipe_websockets(client, upstream).await;
            }
            Err(error) => warn!(%error, "client websocket upgrade failed"),
        }

        drop(connection);
    });

    builder
        .body(Body::empty())
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

async fn pipe_websockets<C, U>(mut client: WebSocketStream<C>, mut upstream: WebSocketStream<U>)
where
    C: AsyncRead + AsyncWrite + Unpin,
    U: AsyncRead + AsyncWrite + Unpin,
{
    loop {
        tokio::select! {
            message = client.next() => {
                match message {
                    Some(Ok(message)) => {
                        let closing = matches!(message, Message::Close(_));
                        if upstream.send(message).await.is_err() || closing {
                            break;
                        }
                    }
                    Some(Err(_)) | None => {
                        let _ = upstream.send(Message::Close(None)).await;
                        break;
                    }
                }
            }
            message = upstream.next() => {
                match message {
                    Some(Ok(message)) => {
                        let closing = matches!(message, Message::Close(_));
                        if client.send(message).await.is_err() || closing {
                            break;
                        }
                    }
                    Some(Err(_)) | None => {
                        let _ = client.send(Message::Close(None)).await;
                        break;
                    }
                }
            }
        }
    }
}

fn is_websocket_upgrade(headers: &HeaderMap) -> bool {
    headers
        .get(header::UPGRADE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.eq_ignore_ascii_case("websocket"))
}

fn should_forward_websocket_header(name: &str) -> bool {
    !matches!(
        name.to_ascii_lowercase().as_str(),
        "connection"
            | "upgrade"
            | "host"
            | "content-length"
            | "transfer-encoding"
            | "sec-websocket-key"
            | "sec-websocket-version"
            | "sec-websocket-extensions"
    ) && !is_hop_by_hop(name)
}

fn websocket_url(upstream: &str, path_and_query: &str) -> String {
    let scheme = if let Some(rest) = upstream.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = upstream.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        upstream.to_string()
    };

    format!("{scheme}{path_and_query}")
}

fn is_pusher_event_publish(method: &str, path_and_query: &str) -> bool {
    let path = path_and_query.split('?').next().unwrap_or(path_and_query);

    method.eq_ignore_ascii_case("POST")
        && path.starts_with("/apps/")
        && (path.ends_with("/events") || path.ends_with("/batch_events"))
}

async fn fan_out_event(
    state: &AppState,
    parts: &axum::http::request::Parts,
    body: Body,
    host: &str,
    path_and_query: &str,
    endpoints: Vec<String>,
) -> Response {
    let body = match axum::body::to_bytes(body, 10 * 1024 * 1024).await {
        Ok(body) => body,
        Err(error) => {
            return (StatusCode::PAYLOAD_TOO_LARGE, error.to_string()).into_response();
        }
    };

    let mut headers = reqwest::header::HeaderMap::new();
    for (name, value) in parts.headers.iter() {
        if is_hop_by_hop(name.as_str()) {
            continue;
        }

        let Ok(name) = reqwest::header::HeaderName::from_bytes(name.as_str().as_bytes()) else {
            continue;
        };
        let Ok(value) = reqwest::header::HeaderValue::from_bytes(value.as_bytes()) else {
            continue;
        };
        headers.append(name, value);
    }

    if let Ok(value) = reqwest::header::HeaderValue::from_str(host) {
        headers.insert("x-forwarded-host", value);
    }
    headers.insert("x-forwarded-proto", reqwest::header::HeaderValue::from_static("http"));

    let requests = endpoints.iter().map(|endpoint| {
        state
            .http
            .request(parts.method.clone(), format!("{endpoint}{path_and_query}"))
            .headers(headers.clone())
            .body(body.clone())
    });

    let responses = join_all(requests.map(|request| request.send())).await;
    let mut failure = None;

    for response in responses {
        match response {
            Ok(response) if response.status().is_success() => {
                let status = response.status();
                let content_type = response.headers().get(reqwest::header::CONTENT_TYPE).cloned();
                let bytes = response.bytes().await.ok();

                info!(
                    host = %host,
                    endpoints = endpoints.len(),
                    "fanned out reverb event"
                );

                let mut builder = Response::builder().status(status);
                if let Some(content_type) = content_type {
                    builder = builder.header(header::CONTENT_TYPE, content_type.as_bytes());
                }

                return builder
                    .body(Body::from(bytes.unwrap_or_default()))
                    .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
            }
            Ok(response) => failure = Some(format!("upstream returned {}", response.status())),
            Err(error) => failure = Some(error.to_string()),
        }
    }

    (
        StatusCode::BAD_GATEWAY,
        failure.unwrap_or_else(|| "no reverb endpoints succeeded".to_string()),
    )
        .into_response()
}

async fn reverb_endpoints(state: &AppState, target: &RouteTarget) -> Vec<String> {
    let Some(client) = state.kube.as_ref() else {
        return Vec::new();
    };

    let endpoints: Api<Endpoints> = Api::namespaced(client.clone(), &target.namespace);
    let Ok(Some(endpoints)) = endpoints.get_opt(&target.environment).await else {
        return Vec::new();
    };

    endpoint_urls(&endpoints)
}

fn choose_sticky_endpoint(endpoints: &[String]) -> Option<String> {
    let mut candidates: Vec<(&String, std::net::IpAddr)> = endpoints
        .iter()
        .filter_map(|url| {
            let host = url.strip_prefix("http://")?.split(':').next()?;
            Some((url, host.parse().ok()?))
        })
        .collect();

    candidates.sort_by_key(|(_, address)| *address);
    candidates
        .first()
        .map(|(url, _)| (*url).clone())
        .or_else(|| endpoints.first().cloned())
}

fn endpoint_urls(endpoints: &Endpoints) -> Vec<String> {
    let mut urls = Vec::new();

    for subset in endpoints.subsets.iter().flatten() {
        let port = subset
            .ports
            .iter()
            .flatten()
            .find(|port| port.name.as_deref() == Some("ws"))
            .or_else(|| subset.ports.as_ref().and_then(|ports| ports.first()))
            .map(|port| port.port)
            .unwrap_or(8080);

        for address in subset.addresses.iter().flatten() {
            let url = format!("http://{}:{}", address.ip, port);
            if !urls.contains(&url) {
                urls.push(url);
            }
        }
    }

    urls
}

async fn wake_environment(state: &AppState, target: &RouteTarget) -> Result<(), String> {
    let client = state.kube.as_ref().ok_or("no Kubernetes client")?;

    patch_replicas(client, target, 1).await?;

    for _ in 0..60 {
        if deployment_ready(client, target).await? {
            return Ok(());
        }
        sleep(Duration::from_secs(1)).await;
    }

    Err("timed out waiting for the deployment".to_string())
}

fn should_scale_down(
    target: &RouteTarget,
    wake: &WakeRegistry,
    scaled_down: &HashSet<String>,
    waking: &HashSet<String>,
    host: &str,
) -> bool {
    if !target.scale_to_zero || wake.has_active_connections(host) {
        return false;
    }
    if scaled_down.contains(host) || waking.contains(host) {
        return false;
    }
    wake.idle_for(host)
        .is_some_and(|idle| idle >= Duration::from_secs(target.sleep_seconds.max(1)))
}

async fn idle_watcher(
    routes: Arc<RwLock<Routes>>,
    wake: Arc<WakeRegistry>,
    client: kube::Client,
    scaled_down: Arc<Mutex<HashSet<String>>>,
    waking: Arc<Mutex<HashSet<String>>>,
) {
    loop {
        sleep(Duration::from_secs(5)).await;

        let targets = {
            let routes = routes.read().await;
            routes.managed_targets()
        };

        for (host, target) in targets {
            let should_scale = {
                let scaled = scaled_down.lock().expect("scaled set poisoned");
                let waking = waking.lock().expect("waking set poisoned");
                should_scale_down(&target, &wake, &scaled, &waking, &host)
            };
            if !should_scale {
                continue;
            }

            match patch_replicas(&client, &target, 0).await {
                Ok(()) => {
                    scaled_down.lock().expect("scaled set poisoned").insert(host.clone());
                    info!(%host, environment = %target.environment, "scaled to zero");
                }
                Err(error) => warn!(%host, %error, "scale-to-zero failed"),
            }
        }
    }
}

async fn patch_replicas(client: &kube::Client, target: &RouteTarget, replicas: i32) -> Result<(), String> {
    let resource = ApiResource {
        group: "stratus.dev".to_string(),
        version: "v1alpha1".to_string(),
        api_version: "stratus.dev/v1alpha1".to_string(),
        kind: "Environment".to_string(),
        plural: "environments".to_string(),
    };
    let environments: Api<DynamicObject> = Api::namespaced_with(client.clone(), &target.namespace, &resource);

    environments
        .patch(
            &target.environment,
            &PatchParams::default(),
            &Patch::Merge(json!({ "spec": { "replicas": replicas } })),
        )
        .await
        .map_err(|error| error.to_string())?;

    Ok(())
}

async fn deployment_ready(client: &kube::Client, target: &RouteTarget) -> Result<bool, String> {
    let deployments: Api<K8sDeployment> = Api::namespaced(client.clone(), &target.namespace);

    match deployments.get_opt(&target.environment).await {
        Ok(Some(deployment)) => Ok(deployment.status.and_then(|status| status.ready_replicas).unwrap_or(0) > 0),
        Ok(None) => Ok(false),
        Err(error) => Err(error.to_string()),
    }
}

fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

const SECURITY_HEADERS: [(&str, &str); 5] = [
    ("x-content-type-options", "nosniff"),
    ("x-frame-options", "SAMEORIGIN"),
    ("referrer-policy", "strict-origin-when-cross-origin"),
    ("permissions-policy", "camera=(), microphone=(), geolocation=()"),
    ("strict-transport-security", "max-age=31536000; includeSubDomains"),
];

fn insert_security_headers(headers: &mut HeaderMap) {
    for (name, value) in SECURITY_HEADERS {
        if !headers.contains_key(name) {
            headers.insert(name, HeaderValue::from_static(value));
        }
    }
}

fn maintenance_response(message: &str, security_headers: bool) -> Response {
    let body = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>Under maintenance</title></head>\
         <body style=\"font-family: system-ui, sans-serif; text-align: center; padding: 4rem\">\
         <h1>Under maintenance</h1><p>{}</p></body></html>",
        escape_html(message)
    );

    let mut response = Response::builder()
        .status(StatusCode::SERVICE_UNAVAILABLE)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .header("retry-after", "3600")
        .body(Body::from(body))
        .unwrap_or_else(|_| StatusCode::SERVICE_UNAVAILABLE.into_response());

    if security_headers {
        insert_security_headers(response.headers_mut());
    }
    response
}

fn paused_response(security_headers: bool) -> Response {
    let body = "<!doctype html><html><head><meta charset=\"utf-8\"><title>Paused</title></head>\
                <body style=\"font-family: system-ui, sans-serif; text-align: center; padding: 4rem\">\
                <h1>Environment paused</h1><p>Resume it from the dashboard or CLI.</p></body></html>";

    let mut response = Response::builder()
        .status(StatusCode::SERVICE_UNAVAILABLE)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .header("retry-after", "300")
        .body(Body::from(body))
        .unwrap_or_else(|_| StatusCode::SERVICE_UNAVAILABLE.into_response());

    if security_headers {
        insert_security_headers(response.headers_mut());
    }
    response
}

fn random_percent() -> u8 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_nanos();

    (nanos % 100) as u8
}

fn wants_canary(headers: &HeaderMap) -> bool {
    if headers
        .get("x-stratus-canary")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value == "1" || value.eq_ignore_ascii_case("true"))
    {
        return true;
    }

    headers
        .get(header::COOKIE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|cookies| {
            cookies
                .split(';')
                .any(|cookie| cookie.trim().eq_ignore_ascii_case("stratus-canary=1"))
        })
}

fn is_hop_by_hop(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "connection"
            | "keep-alive"
            | "proxy-authenticate"
            | "proxy-authorization"
            | "te"
            | "trailer"
            | "transfer-encoding"
            | "upgrade"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn verifies_basic_auth_credentials() {
        use base64::Engine;

        let encoded = base64::engine::general_purpose::STANDARD.encode("user:pass");
        let mut headers = HeaderMap::new();
        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_str(&format!("Basic {encoded}")).unwrap(),
        );

        assert!(basic_auth_ok(&headers, "user", "pass"));
        assert!(!basic_auth_ok(&headers, "user", "wrong"));
        assert!(!basic_auth_ok(&headers, "other", "pass"));
        assert!(!basic_auth_ok(&HeaderMap::new(), "user", "pass"));
    }

    #[test]
    fn maintenance_escapes_html() {
        assert_eq!(escape_html("<b>&\"x"), "&lt;b&gt;&amp;&quot;x");
    }

    #[test]
    fn detects_canary_requests() {
        let mut headers = HeaderMap::new();
        assert!(!wants_canary(&headers));

        headers.insert("x-stratus-canary", HeaderValue::from_static("1"));
        assert!(wants_canary(&headers));

        headers.insert("x-stratus-canary", HeaderValue::from_static("false"));
        headers.insert(header::COOKIE, HeaderValue::from_static("a=b; stratus-canary=1"));
        assert!(wants_canary(&headers));

        headers.insert(header::COOKIE, HeaderValue::from_static("a=b"));
        assert!(!wants_canary(&headers));
    }

    #[test]
    fn detects_websocket_upgrades() {
        let mut headers = HeaderMap::new();
        headers.insert(header::UPGRADE, HeaderValue::from_static("WebSocket"));
        assert!(is_websocket_upgrade(&headers));

        headers.insert(header::UPGRADE, HeaderValue::from_static("h2c"));
        assert!(!is_websocket_upgrade(&headers));
        assert!(!is_websocket_upgrade(&HeaderMap::new()));
    }

    #[test]
    fn idle_scale_down_skips_a_waking_host_and_starts_after_wake() {
        use std::thread::sleep as thread_sleep;
        use std::time::Duration;

        let mut target = RouteTarget {
            scale_to_zero: true,
            sleep_seconds: 1,
            ..Default::default()
        };
        let wake = WakeRegistry::new(Duration::from_secs(1));
        let scaled = HashSet::new();
        let waking: HashSet<String> = ["php.example.test".to_string()].into_iter().collect();

        // Never touched: idle watcher has no observation to act on.
        assert!(!should_scale_down(
            &target,
            &wake,
            &scaled,
            &HashSet::new(),
            "php.example.test"
        ));

        // Idle past the timeout, but a wake rollout is in flight.
        assert!(wake.touch_with("php.example.test", Duration::from_secs(1)));
        thread_sleep(Duration::from_millis(1100));
        assert!(!should_scale_down(&target, &wake, &scaled, &waking, "php.example.test"));

        // Once the wake completes and touches the host, the idle clock resets.
        wake.touch_with("php.example.test", Duration::from_secs(1));
        assert!(!should_scale_down(
            &target,
            &wake,
            &scaled,
            &HashSet::new(),
            "php.example.test"
        ));

        thread_sleep(Duration::from_millis(1100));
        assert!(should_scale_down(
            &target,
            &wake,
            &scaled,
            &HashSet::new(),
            "php.example.test"
        ));

        let mut already_scaled: HashSet<String> = ["php.example.test".to_string()].into_iter().collect();
        assert!(!should_scale_down(
            &target,
            &wake,
            &already_scaled,
            &HashSet::new(),
            "php.example.test"
        ));
        already_scaled.clear();
        target.scale_to_zero = false;
        assert!(!should_scale_down(
            &target,
            &wake,
            &already_scaled,
            &HashSet::new(),
            "php.example.test"
        ));
    }

    #[test]
    fn websocket_url_keeps_the_path() {
        assert_eq!(
            websocket_url("http://siren.default.svc.cluster.local:80", "/app/key?x=1"),
            "ws://siren.default.svc.cluster.local:80/app/key?x=1"
        );
        assert_eq!(
            websocket_url("https://siren.local", "/app/key"),
            "wss://siren.local/app/key"
        );
    }

    #[test]
    fn handshake_headers_are_not_forwarded_twice() {
        assert!(!should_forward_websocket_header("Sec-WebSocket-Key"));
        assert!(!should_forward_websocket_header("upgrade"));
        assert!(!should_forward_websocket_header("connection"));
        assert!(should_forward_websocket_header("cookie"));
        assert!(should_forward_websocket_header("origin"));
        assert!(should_forward_websocket_header("sec-websocket-protocol"));
    }

    #[test]
    fn computes_the_rfc6455_accept_key() {
        assert_eq!(
            derive_accept_key(b"dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }

    #[test]
    fn identifies_pusher_event_publishes() {
        assert!(is_pusher_event_publish("POST", "/apps/10001/events"));
        assert!(is_pusher_event_publish("POST", "/apps/10001/batch_events?x=1"));
        assert!(!is_pusher_event_publish("POST", "/apps/10001/channels"));
        assert!(!is_pusher_event_publish("GET", "/apps/10001/events"));
    }

    #[test]
    fn builds_endpoint_urls_from_subsets() {
        use k8s_openapi::api::core::v1::{EndpointAddress, EndpointPort, EndpointSubset};

        let endpoints = Endpoints {
            subsets: Some(vec![EndpointSubset {
                addresses: Some(vec![
                    EndpointAddress {
                        ip: "10.0.0.1".to_string(),
                        ..Default::default()
                    },
                    EndpointAddress {
                        ip: "10.0.0.2".to_string(),
                        ..Default::default()
                    },
                ]),
                ports: Some(vec![EndpointPort {
                    name: Some("ws".to_string()),
                    port: 8080,
                    ..Default::default()
                }]),
                ..Default::default()
            }]),
            ..Default::default()
        };

        assert_eq!(
            endpoint_urls(&endpoints),
            vec!["http://10.0.0.1:8080".to_string(), "http://10.0.0.2:8080".to_string()]
        );
    }

    #[test]
    fn security_headers_fill_missing_without_overwriting() {
        let mut headers = HeaderMap::new();
        headers.insert("x-frame-options", HeaderValue::from_static("DENY"));
        insert_security_headers(&mut headers);

        assert_eq!(headers.get("x-frame-options").unwrap(), "DENY");
        assert_eq!(headers.get("x-content-type-options").unwrap(), "nosniff");
        assert_eq!(
            headers.get("referrer-policy").unwrap(),
            "strict-origin-when-cross-origin"
        );
        assert!(headers.contains_key("strict-transport-security"));
    }

    #[test]
    fn sticky_routing_picks_the_lowest_ip_numerically() {
        let endpoints = vec![
            "http://10.0.0.10:8080".to_string(),
            "http://10.0.0.2:8080".to_string(),
            "http://10.0.0.7:8080".to_string(),
        ];

        assert_eq!(
            choose_sticky_endpoint(&endpoints),
            Some("http://10.0.0.2:8080".to_string())
        );
        assert_eq!(choose_sticky_endpoint(&[]), None);
    }

    #[test]
    fn redirects_www_aliases_to_the_apex() {
        let routes = Routes::parse("siren.local=http://127.0.0.1:18082");

        assert_eq!(
            www_redirect(&routes, "www.siren.local", "/siren?x=1", false, false),
            Some("http://siren.local/siren?x=1".to_string())
        );
        assert_eq!(
            www_redirect(&routes, "WWW.SIREN.LOCAL:18084", "/", false, false),
            Some("http://siren.local:18084/".to_string())
        );
        assert_eq!(
            www_redirect(&routes, "www.siren.local", "/dashboard", true, false),
            Some("https://siren.local/dashboard".to_string())
        );
    }

    #[test]
    fn www_redirect_promotes_http_straight_to_https_when_apex_forces_https() {
        let mut routes = Routes::parse("example.test=http://127.0.0.1:18082");
        let mut apex = RouteTarget::static_upstream("http://127.0.0.1:18082");
        apex.force_https = true;
        routes.insert("example.test", apex);

        assert_eq!(
            www_redirect(&routes, "www.example.test", "/up?probe=1", false, false),
            Some("https://example.test/up?probe=1".to_string())
        );
        assert_eq!(
            www_redirect(&routes, "www.example.test", "/up", false, true),
            Some("https://example.test/up".to_string())
        );
        assert_eq!(
            www_redirect(&routes, "www.example.test", "/up", true, true),
            Some("https://example.test/up".to_string())
        );
    }

    #[test]
    fn skips_www_redirect_when_the_alias_or_apex_is_not_a_route() {
        let routes = Routes::parse("siren.local=http://127.0.0.1:18082, *=http://127.0.0.1:9999");

        assert_eq!(www_redirect(&routes, "www.unknown.local", "/", false, false), None);
        assert_eq!(www_redirect(&routes, "siren.local", "/", false, false), None);

        let explicit = Routes::parse("siren.local=http://a, www.siren.local=http://b");
        assert_eq!(www_redirect(&explicit, "www.siren.local", "/", false, false), None);
    }

    #[test]
    fn splits_ipv4_and_ipv6_host_ports() {
        assert_eq!(split_host_port("siren.local:18084"), ("siren.local", Some("18084")));
        assert_eq!(split_host_port("siren.local"), ("siren.local", None));
        assert_eq!(split_host_port("[::1]:18084"), ("[::1]", Some("18084")));
        assert_eq!(split_host_port("[::1]"), ("[::1]", None));
        assert_eq!(split_host_port("2001:db8::1"), ("2001:db8::1", None));
    }
}
