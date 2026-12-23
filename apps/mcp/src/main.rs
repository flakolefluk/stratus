#![recursion_limit = "1024"]

//! Stratus MCP server over stdio or Streamable HTTP.
//!
//! Implements the MCP JSON-RPC handshake and proxies tools to the control-plane
//! API. Configuration: `STRATUS_API_URL`, `STRATUS_TOKEN` (stdio) and
//! `STRATUS_MCP_ADDR`/`--http <addr>` (remote, bearer per request).

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use std::collections::HashSet;
use std::sync::OnceLock;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

struct Api {
    base: String,
    token: Option<String>,
    http: reqwest::Client,
    /// Send `X-Stratus-Confirm`, satisfying the control plane's gate.
    confirm: bool,
    /// Send `X-Stratus-Dry-Run`, asking for a server-generated plan.
    dry_run: bool,
    /// Send `X-Stratus-Approval`, retrying an approved action request.
    approval: Option<i64>,
}

impl Api {
    fn new() -> Self {
        let base = std::env::var("STRATUS_API_URL").unwrap_or_else(|_| "http://127.0.0.1:8000".to_string());

        Self::with_base(base, std::env::var("STRATUS_TOKEN").ok())
    }

    fn with_base(base: impl Into<String>, token: Option<String>) -> Self {
        Self {
            base: base.into().trim_end_matches('/').to_string(),
            token,
            http: reqwest::Client::new(),
            confirm: false,
            dry_run: false,
            approval: None,
        }
    }

    /// The same client, forwarding an effect decision to the control plane.
    fn effect(&self, confirm: bool, dry_run: bool) -> Self {
        Self {
            base: self.base.clone(),
            token: self.token.clone(),
            http: self.http.clone(),
            confirm,
            dry_run,
            approval: None,
        }
    }

    /// The same client, attaching an approved action-approval id.
    fn with_approval(mut self, approval: i64) -> Self {
        self.approval = Some(approval);

        self
    }

    fn url(&self, path: &str) -> String {
        format!("{}/api{path}", self.base)
    }

    fn request(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        let mut request = self.http.request(method, self.url(path));

        if let Some(token) = &self.token {
            request = request.bearer_auth(token);
        }
        request = request.header("x-stratus-client", concat!("stratus-mcp/", env!("CARGO_PKG_VERSION")));
        if self.confirm {
            request = request.header("x-stratus-confirm", "true");
        }
        if self.dry_run {
            request = request.header("x-stratus-dry-run", "true");
        }
        if let Some(approval) = self.approval {
            request = request.header("x-stratus-approval", approval.to_string());
        }

        request
    }

    async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, String> {
        let response = self
            .request(reqwest::Method::GET, path)
            .send()
            .await
            .map_err(|error| error.to_string())?;

        decode(response).await
    }

    async fn get_text(&self, path: &str) -> Result<String, String> {
        let response = self
            .request(reqwest::Method::GET, path)
            .send()
            .await
            .map_err(|error| error.to_string())?;

        let status = response.status();
        let body = response.text().await.unwrap_or_default();

        if !status.is_success() {
            return Err(format!("{status} {body}"));
        }

        Ok(body)
    }

    async fn post_with_key<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
        key: Option<&str>,
    ) -> Result<T, String> {
        let mut request = self.request(reqwest::Method::POST, path).json(body);
        if let Some(key) = key {
            request = request.header("Idempotency-Key", key);
        }
        let response = request.send().await.map_err(|error| error.to_string())?;

        decode(response).await
    }

    async fn post<B: Serialize, T: DeserializeOwned>(&self, path: &str, body: &B) -> Result<T, String> {
        let response = self
            .request(reqwest::Method::POST, path)
            .json(body)
            .send()
            .await
            .map_err(|error| error.to_string())?;

        decode(response).await
    }

    async fn patch<B: Serialize, T: DeserializeOwned>(&self, path: &str, body: &B) -> Result<T, String> {
        let response = self
            .request(reqwest::Method::PATCH, path)
            .json(body)
            .send()
            .await
            .map_err(|error| error.to_string())?;

        decode(response).await
    }

    async fn put<B: Serialize, T: DeserializeOwned>(&self, path: &str, body: &B) -> Result<T, String> {
        let response = self
            .request(reqwest::Method::PUT, path)
            .json(body)
            .send()
            .await
            .map_err(|error| error.to_string())?;

        decode(response).await
    }

    async fn delete(&self, path: &str) -> Result<Value, String> {
        let response = self
            .request(reqwest::Method::DELETE, path)
            .send()
            .await
            .map_err(|error| error.to_string())?;

        let status = response.status();
        let body = response.text().await.unwrap_or_default();

        if !status.is_success() {
            return Err(format!("{status} {body}"));
        }

        serde_json::from_str(&body).or_else(|_| Ok(json!({ "deleted": true })))
    }

    async fn health(&self) -> Result<Value, String> {
        let url = format!("{}/up", self.base);
        let response = self.http.get(&url).send().await.map_err(|error| error.to_string())?;

        if response.status().is_success() {
            Ok(json!({ "status": "ok", "url": self.base }))
        } else {
            Err(format!("control plane returned {}", response.status()))
        }
    }
}

async fn decode<T: DeserializeOwned>(response: reqwest::Response) -> Result<T, String> {
    let status = response.status();
    let body = response.text().await.unwrap_or_default();

    if !status.is_success() {
        return Err(format!("{status} {body}"));
    }

    serde_json::from_str(&body).map_err(|error| format!("{error}: {body}"))
}

/// Handle one JSON-RPC request and return the response, when one is due.
async fn respond(api: &Api, request: Value) -> Option<Value> {
    let id = request.get("id").cloned();
    let method = request.get("method").and_then(Value::as_str).unwrap_or("");
    let params = request.get("params").cloned().unwrap_or(Value::Null);

    let result = match method {
        "initialize" => Some(json!({
            "protocolVersion": "2025-06-18",
            "serverInfo": { "name": "stratus", "version": env!("CARGO_PKG_VERSION") },
            "capabilities": { "tools": {}, "resources": {}, "prompts": {} },
            "instructions": format!(
                "Stratus MCP server. Profile: {}. Set STRATUS_MCP_PROFILE=read|deploy|admin to curate the catalog.",
                profile().as_str()
            )
        })),
        "notifications/initialized" | "notifications/cancelled" => None,
        "ping" => Some(json!({})),
        "tools/list" => Some(profile_catalog()),
        "resources/list" => match list_resources(api).await {
            Ok(resources) => Some(json!({ "resources": resources })),
            Err(error) => Some(json!({ "resources": [], "error": error })),
        },
        "prompts/list" => Some(json!({ "prompts": prompts() })),
        "resources/read" => {
            let uri = params.get("uri").and_then(Value::as_str).unwrap_or("");
            match read_resource(api, uri).await {
                Ok(text) => Some(json!({
                    "contents": [{ "uri": uri, "mimeType": "application/json", "text": text }]
                })),
                Err(error) => Some(json!({ "contents": [], "error": error })),
            }
        }
        "prompts/get" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let arguments = params.get("arguments").cloned().unwrap_or(json!({}));
            match prompt(name, &arguments) {
                Ok(prompt) => Some(prompt),
                Err(error) => Some(json!({ "description": error, "messages": [] })),
            }
        }
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let arguments = params.get("arguments").cloned().unwrap_or(json!({}));

            match call_tool(api, name, arguments).await {
                Ok(text) => Some(json!({
                    "content": [{ "type": "text", "text": text }],
                    "isError": false
                })),
                Err(error) => Some(json!({
                    "content": [{ "type": "text", "text": error }],
                    "isError": true
                })),
            }
        }
        _ => {
            return id.map(|id| {
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": { "code": -32601, "message": "method not found" }
                })
            });
        }
    };

    match (id, result) {
        (Some(id), Some(result)) => Some(json!({ "jsonrpc": "2.0", "id": id, "result": result })),
        _ => None,
    }
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let mut args = std::env::args().skip(1);
    let mut addr = std::env::var("STRATUS_MCP_ADDR").ok().filter(|addr| !addr.is_empty());
    let mut profile_arg: Option<String> = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--http" => addr = args.next(),
            "--profile" => profile_arg = args.next(),
            "--help" | "-h" => {
                println!(
                    "stratus-mcp [--http <addr>] [--profile read|deploy|admin]\n\nstdio by default; STRATUS_MCP_ADDR also selects HTTP; STRATUS_MCP_PROFILE also selects the profile."
                );
                return Ok(());
            }
            _ => {}
        }
    }

    if let Some(profile) = profile_arg {
        let profile = profile.trim().to_ascii_lowercase();
        if !matches!(profile.as_str(), "read" | "deploy" | "admin") {
            eprintln!("unknown profile `{profile}`; expected read, deploy, or admin");
            std::process::exit(2);
        }
        let parsed = match profile.as_str() {
            "read" => Profile::Read,
            "deploy" => Profile::Deploy,
            _ => Profile::Admin,
        };
        let _ = PROFILE.set(parsed);
    }

    match addr {
        Some(addr) => serve_http(&addr).await,
        None => serve_stdio().await,
    }
}

async fn serve_stdio() -> std::io::Result<()> {
    let api = Api::new();
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut stdout = tokio::io::stdout();

    while let Some(line) = lines.next_line().await? {
        let Ok(request) = serde_json::from_str::<Value>(&line) else {
            continue;
        };

        if let Some(response) = respond(&api, request).await {
            write_response(&mut stdout, &response).await?;
        }
    }

    Ok(())
}

#[derive(Clone)]
struct HttpState {
    base: String,
    allowed_origins: Vec<String>,
}

/// Remote MCP over Streamable HTTP. Requests are stateless and authenticated
/// per call; the bearer token is never stored.
async fn serve_http(addr: &str) -> std::io::Result<()> {
    let base = std::env::var("STRATUS_API_URL").unwrap_or_else(|_| "http://127.0.0.1:8000".to_string());
    let allowed_origins = std::env::var("STRATUS_MCP_ALLOWED_ORIGINS")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|origin| !origin.is_empty())
        .map(ToString::to_string)
        .collect();

    let app = Router::new()
        .route("/mcp", post(mcp).get(method_not_allowed))
        .route("/healthz", get(|| async { "ok" }))
        .with_state(HttpState { base, allowed_origins });

    let listener = tokio::net::TcpListener::bind(addr).await?;
    println!("stratus-mcp listening on http://{addr}/mcp");
    axum::serve(listener, app).await
}

async fn method_not_allowed() -> impl IntoResponse {
    (
        StatusCode::METHOD_NOT_ALLOWED,
        [(header::ALLOW, "POST")],
        "use POST /mcp",
    )
}

async fn mcp(State(state): State<HttpState>, headers: HeaderMap, body: axum::body::Bytes) -> impl IntoResponse {
    if let Some(origin) = headers.get(header::ORIGIN).and_then(|value| value.to_str().ok())
        && !state.allowed_origins.iter().any(|allowed| allowed == origin)
    {
        return (StatusCode::FORBIDDEN, "origin not allowed").into_response();
    }

    let Some(token) = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|token| !token.is_empty())
    else {
        return (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, "Bearer")],
            "missing bearer token",
        )
            .into_response();
    };

    let api = Api::with_base(state.base.clone(), Some(token.to_string()));
    if validate_token(&api).await.is_err() {
        return (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, "Bearer")],
            "invalid bearer token",
        )
            .into_response();
    }

    let Ok(payload) = serde_json::from_slice::<Value>(&body) else {
        return (StatusCode::BAD_REQUEST, "invalid JSON").into_response();
    };

    let responses = match payload {
        Value::Array(items) => {
            let mut responses = Vec::new();
            for item in items {
                if let Some(response) = respond(&api, item).await {
                    responses.push(response);
                }
            }
            responses
        }
        request => respond(&api, request).await.into_iter().collect(),
    };

    if responses.is_empty() {
        return StatusCode::ACCEPTED.into_response();
    }
    let body = if responses.len() == 1 {
        responses.into_iter().next().unwrap()
    } else {
        Value::Array(responses)
    };

    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json")],
        body.to_string(),
    )
        .into_response()
}

/// A token is valid when the control plane accepts it; a scoped token that
/// cannot list applications is still authenticated.
async fn validate_token(api: &Api) -> Result<(), String> {
    let response = api
        .request(reqwest::Method::GET, "/applications?per_page=1")
        .send()
        .await
        .map_err(|error| error.to_string())?;

    match response.status() {
        reqwest::StatusCode::UNAUTHORIZED => Err("invalid token".to_string()),
        status if status.is_success() || status == reqwest::StatusCode::FORBIDDEN => Ok(()),
        status => Err(format!("token check failed: {status}")),
    }
}

async fn write_response(stdout: &mut tokio::io::Stdout, response: &Value) -> std::io::Result<()> {
    stdout.write_all(response.to_string().as_bytes()).await?;
    stdout.write_all(b"\n").await?;
    stdout.flush().await
}

/// Curated tool profiles: read < deploy < admin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Profile {
    Read,
    Deploy,
    Admin,
}

impl Profile {
    fn as_str(self) -> &'static str {
        match self {
            Profile::Read => "read",
            Profile::Deploy => "deploy",
            Profile::Admin => "admin",
        }
    }
}

static PROFILE: OnceLock<Profile> = OnceLock::new();

/// Tools a deploy-profile client may call beyond the read-only set.
const DEPLOY_TOOLS: &[&str] = &[
    "deploy",
    "deploy_environment",
    "rollback_environment",
    "cancel_deployment",
    "start_canary",
    "promote_canary",
    "abort_canary",
    "run_command",
    "create_preview",
    "retry_deployment",
    "retry_failed_job",
    "retry_all_failed_jobs",
];

fn profile() -> Profile {
    *PROFILE.get_or_init(parse_profile)
}

fn parse_profile() -> Profile {
    match std::env::var("STRATUS_MCP_PROFILE")
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "read" => Profile::Read,
        "deploy" => Profile::Deploy,
        _ => Profile::Admin,
    }
}

fn profile_allows(profile: Profile, name: &str) -> bool {
    match profile {
        Profile::Admin => true,
        Profile::Read => tool_effect(name).0,
        Profile::Deploy => tool_effect(name).0 || DEPLOY_TOOLS.contains(&name),
    }
}

fn profile_catalog() -> Value {
    let profile = profile();
    let tools = catalog()
        .as_array()
        .map(|tools| {
            tools
                .iter()
                .filter(|tool| {
                    tool.get("name")
                        .and_then(Value::as_str)
                        .is_some_and(|name| profile_allows(profile, name))
                })
                .cloned()
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    json!({ "tools": tools })
}

/// Read-only and destructive classification, used for MCP annotations and
/// server-side gating. The model's opinion is not trusted; this function is.
fn tool_effect(name: &str) -> (bool, bool) {
    let destructive = [
        "delete_",
        "prune_",
        "purge_",
        "cleanup_",
        "remove_",
        "terminate_",
        "reset_",
        "clear_",
        "revoke_",
    ]
    .iter()
    .any(|prefix| name.starts_with(prefix));

    let read_only = !destructive
        && (["list_", "get_", "show_"].iter().any(|prefix| name.starts_with(prefix))
            || matches!(name, "status" | "logs" | "search" | "doctor" | "diff_env_vars"));

    (read_only, destructive)
}

/// The annotated tool catalog, built once per process.
fn catalog() -> &'static Value {
    static CATALOG: OnceLock<Value> = OnceLock::new();
    CATALOG.get_or_init(tools)
}

/// Tools whose original schema already declares `confirm` or `dry_run`; the
/// annotation pass adds both parameters to the rest and must not be mistaken
/// for support.
static CONFIRM_TOOLS: OnceLock<HashSet<String>> = OnceLock::new();
static DRY_RUN_TOOLS: OnceLock<HashSet<String>> = OnceLock::new();

fn tool_accepts(name: &str, declared: &OnceLock<HashSet<String>>) -> bool {
    let _ = catalog();

    declared.get().is_some_and(|tools| tools.contains(name))
}

#[derive(Debug)]
struct Gate {
    arguments: Value,
    /// Forward `X-Stratus-Confirm`; the control plane is the authority.
    confirm: bool,
    /// Forward `X-Stratus-Dry-Run` for a server-generated plan.
    dry_run: bool,
}

/// Destructive tools carry the agent's decision to the control plane. The
/// server enforces the gate; this only refuses obviously unconfirmed calls and
/// strips arguments the tool did not declare.
fn gate(name: &str, mut arguments: Value) -> Result<Gate, String> {
    let (_, destructive) = tool_effect(name);
    if !destructive {
        return Ok(Gate {
            arguments,
            confirm: false,
            dry_run: false,
        });
    }

    let confirmed = arguments.get("confirm").and_then(Value::as_bool) == Some(true);
    let preview = arguments.get("dry_run").and_then(Value::as_bool).unwrap_or(false) && !confirmed;

    if !confirmed && !preview {
        return Err(format!(
            "`{name}` is destructive. Inspect the target and re-run with `confirm: true`; use `dry_run: true` to preview."
        ));
    }

    if !tool_accepts(name, &CONFIRM_TOOLS)
        && let Some(object) = arguments.as_object_mut()
    {
        object.remove("confirm");
    }
    if !tool_accepts(name, &DRY_RUN_TOOLS)
        && let Some(object) = arguments.as_object_mut()
    {
        object.remove("dry_run");
    }

    Ok(Gate {
        arguments,
        confirm: confirmed,
        dry_run: preview,
    })
}

fn tools() -> Value {
    let mut list = json!([
        {
            "name": "status",
            "description": "Check control-plane health.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "list_users",
            "description": "List users.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "create_user",
            "description": "Create a user.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "email": { "type": "string" },
                    "password": { "type": "string" }
                },
                "required": ["name", "email"]
            }
        },
        {
            "name": "delete_user",
            "description": "Delete a user and their memberships.",
            "inputSchema": {
                "type": "object",
                "properties": { "user": { "type": "integer" } },
                "required": ["user"]
            }
        },
        {
            "name": "list_members",
            "description": "List an organization's members and roles.",
            "inputSchema": {
                "type": "object",
                "properties": { "organization": { "type": "string" } },
                "required": ["organization"]
            }
        },
        {
            "name": "list_roles",
            "description": "List an organization's custom roles.",
            "inputSchema": {
                "type": "object",
                "properties": { "organization": { "type": "string" } },
                "required": ["organization"]
            }
        },
        {
            "name": "create_role",
            "description": "Create a named custom role backed by a built-in role.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "organization": { "type": "string" },
                    "name": { "type": "string" },
                    "base_role": { "type": "string", "default": "developer" },
                    "permissions": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "domain:action permissions; omit to copy the base role's defaults"
                    }
                },
                "required": ["organization", "name"]
            }
        },
        {
            "name": "update_role",
            "description": "Replace a custom role's permission set.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "organization": { "type": "string" },
                    "role": { "type": "string" },
                    "permissions": {
                        "type": "array",
                        "items": { "type": "string" }
                    }
                },
                "required": ["organization", "role", "permissions"]
            }
        },
        {
            "name": "delete_role",
            "description": "Delete a custom role that no member or invitation uses.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "organization": { "type": "string" },
                    "role": { "type": "string" }
                },
                "required": ["organization", "role"]
            }
        },
        {
            "name": "add_member",
            "description": "Add a user to an organization as owner, admin, or member.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "organization": { "type": "string" },
                    "user": { "type": "string" },
                    "role": { "type": "string" }
                },
                "required": ["organization", "user"]
            }
        },
        {
            "name": "remove_member",
            "description": "Remove a membership from an organization.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "organization": { "type": "string" },
                    "membership": { "type": "integer" }
                },
                "required": ["organization", "membership"]
            }
        },
        {
            "name": "invite_member",
            "description": "Invite an email to an organization and return a one-time link.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "organization": { "type": "string" },
                    "email": { "type": "string" },
                    "role": { "type": "string", "description": "owner, admin, or member" }
                },
                "required": ["organization", "email"]
            }
        },
        {
            "name": "list_invitations",
            "description": "List pending invitations for an organization.",
            "inputSchema": {
                "type": "object",
                "properties": { "organization": { "type": "string" } },
                "required": ["organization"]
            }
        },
        {
            "name": "resend_invitation",
            "description": "Regenerate a pending invitation's one-time link.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "organization": { "type": "string" },
                    "invitation": { "type": "integer" }
                },
                "required": ["organization", "invitation"]
            }
        },
        {
            "name": "revoke_invitation",
            "description": "Revoke a pending invitation.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "organization": { "type": "string" },
                    "invitation": { "type": "integer" }
                },
                "required": ["organization", "invitation"]
            }
        },
        {
            "name": "list_organizations",
            "description": "List organizations.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "default": 100 },
                    "offset": { "type": "integer", "default": 0 }
                }
            }
        },
        {
            "name": "get_organization_overview",
            "description": "Usage summary for an organization.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "organization": { "type": "string" },
                    "limit": { "type": "integer", "default": 100 },
                    "offset": { "type": "integer", "default": 0 }
                },
                "required": ["organization"]
            }
        },
        {
            "name": "create_organization",
            "description": "Create an organization.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "slug": { "type": "string" },
                    "max_applications": { "type": "integer" },
                    "max_environments": { "type": "integer" },
                    "max_databases": { "type": "integer" },
                    "max_caches": { "type": "integer" },
                    "max_queues": { "type": "integer" },
                    "max_previews": { "type": "integer" },
                    "api_ip_allowlist": { "type": "string", "description": "Comma-separated IPv4/IPv6 addresses or CIDR blocks allowed to use the API." },
                    "api_request_budget": { "type": "integer", "minimum": 1, "description": "API requests allowed per rolling 30-day window across the organization's tokens." },
                    "retention_tier": { "type": "string", "enum": ["standard", "extended", "compliance"], "description": "Named retention tier." },
                    "audit_retention_days": { "type": "integer", "description": "Audit retention in days; cannot exceed the platform maximum." },
                    "usage_retention_days": { "type": "integer", "description": "Usage retention in days; cannot exceed the platform maximum." },
                    "webhook_secret": { "type": "string", "description": "HMAC secret for this organization's webhooks; empty clears it." }
                },
                "required": ["name", "slug"]
            }
        },
        {
            "name": "update_organization",
            "description": "Update an organization's name or slug.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "organization": { "type": "string" },
                    "name": { "type": "string" },
                    "slug": { "type": "string" },
                    "max_applications": { "type": "integer" },
                    "max_environments": { "type": "integer" },
                    "max_databases": { "type": "integer" },
                    "max_caches": { "type": "integer" },
                    "max_queues": { "type": "integer" },
                    "max_previews": { "type": "integer" },
                    "max_compute_seconds": { "type": "integer" },
                    "max_database_gib_seconds": { "type": "integer" },
                    "max_cache_mib_seconds": { "type": "integer" },
                    "max_queue_worker_seconds": { "type": "integer" },
                    "notification_url": { "type": "string" },
                    "notification_email": { "type": "string" },
                    "usage_alert_threshold": { "type": "integer", "minimum": 0, "maximum": 100 },
                    "audit_retention_days": { "type": "integer", "description": "Audit retention in days; cannot exceed the platform maximum." },
                    "retention_tier": { "type": "string", "enum": ["standard", "extended", "compliance"], "description": "Named retention tier." },
                    "usage_retention_days": { "type": "integer", "description": "Usage retention in days; cannot exceed the platform maximum." },
                    "api_ip_allowlist": { "type": "string", "description": "Comma-separated IPv4/IPv6 addresses or CIDR blocks allowed to use the API." },
                    "api_request_budget": { "type": "integer", "minimum": 1, "description": "API requests allowed per rolling 30-day window across the organization's tokens." }
                },
                "required": ["organization"]
            }
        },
        {
            "name": "delete_organization",
            "description": "Delete an empty organization.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "organization": { "type": "string" },
                    "confirm": { "type": "boolean" },
                    "force": { "type": "boolean" }
                },
                "required": ["organization", "confirm"]
            }
        },
        {
            "name": "get_github_connection",
            "description": "Show the organization's GitHub connection status (never the token).",
            "inputSchema": {
                "type": "object",
                "properties": { "organization": { "type": "string" } },
                "required": ["organization"]
            }
        },
        {
            "name": "connect_github",
            "description": "Validate and store a GitHub token sealed at rest.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "organization": { "type": "string" },
                    "token": { "type": "string" }
                },
                "required": ["organization", "token"]
            }
        },
        {
            "name": "disconnect_github",
            "description": "Forget the organization's GitHub token and login.",
            "inputSchema": {
                "type": "object",
                "properties": { "organization": { "type": "string" } },
                "required": ["organization"]
            }
        },
        {
            "name": "list_github_repositories",
            "description": "Repositories the connected GitHub token can push to.",
            "inputSchema": {
                "type": "object",
                "properties": { "organization": { "type": "string" } },
                "required": ["organization"]
            }
        },
        {
            "name": "list_github_branches",
            "description": "Branches for one GitHub repository.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "organization": { "type": "string" },
                    "repository": { "type": "string", "description": "owner/name" }
                },
                "required": ["organization", "repository"]
            }
        },
        {
            "name": "detect_github_repository",
            "description": "Detect the runtime from a GitHub repository's root files.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "organization": { "type": "string" },
                    "repository": { "type": "string", "description": "owner/name" }
                },
                "required": ["organization", "repository"]
            }
        },
        {
            "name": "preview_forge_import",
            "description": "List sites on a Laravel Forge server with their repository and env key count.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "organization": { "type": "string" },
                    "token": { "type": "string", "description": "Forge API token; used for this call only" },
                    "server": { "type": "string", "description": "Forge server ID" }
                },
                "required": ["organization", "token", "server"]
            }
        },
        {
            "name": "import_forge_site",
            "description": "Import one Forge site as an application with a paused environment.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "organization": { "type": "string" },
                    "token": { "type": "string" },
                    "server": { "type": "string" },
                    "site": { "type": "integer" }
                },
                "required": ["organization", "token", "server", "site"]
            }
        },
        {
            "name": "preview_heroku_import",
            "description": "List Heroku apps the token can see with config var counts.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "organization": { "type": "string" },
                    "token": { "type": "string", "description": "Heroku API token; used for this call only" }
                },
                "required": ["organization", "token"]
            }
        },
        {
            "name": "import_heroku_app",
            "description": "Import one Heroku app with its config vars (no repository; paused).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "organization": { "type": "string" },
                    "token": { "type": "string" },
                    "app": { "type": "string", "description": "Heroku app id or name" }
                },
                "required": ["organization", "token", "app"]
            }
        },
        {
            "name": "preview_laravel_cloud_import",
            "description": "List Laravel Cloud applications with environment counts.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "organization": { "type": "string" },
                    "token": { "type": "string", "description": "Laravel Cloud API token; used for this call only" }
                },
                "required": ["organization", "token"]
            }
        },
        {
            "name": "import_laravel_cloud_application",
            "description": "Import one Laravel Cloud application with its environments and variables.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "organization": { "type": "string" },
                    "token": { "type": "string" },
                    "application": { "type": "string", "description": "Laravel Cloud application id or slug" }
                },
                "required": ["organization", "token", "application"]
            }
        },
        { "name": "duplicate_application", "description": "Copy an application's config and environments (paused; no resources/domains/previews).", "inputSchema": { "type": "object", "properties": { "application": { "type": "string" }, "name": { "type": "string" }, "slug": { "type": "string" } }, "required": ["application", "name", "slug"] } },
        { "name": "create_api_token", "description": "Create an API token; the plaintext is returned once. Scopes form a ladder: read < deploy (deploy/rollback/restart/commands) < manage (config and resource writes) < admin (destructive actions, tokens, roles, members, clusters). `write` is the legacy full credential. Use actor=agent for autonomous agents (destructive calls then require confirm) and budget_requests to cap lifetime use.", "inputSchema": { "type": "object", "properties": { "name": { "type": "string" }, "scopes": { "type": "array", "items": { "type": "string", "enum": ["read", "deploy", "manage", "admin", "write"] } }, "organization": { "type": "string", "description": "Restrict to one organization slug" }, "application": { "type": "string", "description": "Restrict to one application slug" }, "user": { "type": "string" }, "expires_in_days": { "type": "integer" }, "actor": { "type": "string", "enum": ["human", "agent"], "default": "human" }, "budget_requests": { "type": "integer", "minimum": 1, "description": "Lifetime request budget; omit for unlimited" }, "require_approval": { "type": "boolean", "default": false, "description": "Destructive actions need a human-approved request instead of confirm" } }, "required": ["name"] } },
        { "name": "set_resource_preview", "description": "Attach or skip a managed resource in preview environments.", "inputSchema": { "type": "object", "properties": { "application": { "type": "string" }, "kind": { "type": "string", "enum": ["databases", "caches", "queues"] }, "name": { "type": "string" }, "preview": { "type": "boolean", "default": true } }, "required": ["application", "kind", "name"] } },
        { "name": "delete_api_token", "description": "Delete an API token.", "inputSchema": { "type": "object", "properties": { "token": { "type": "integer" } }, "required": ["token"] } },
        {
            "name": "update_token",
            "description": "Change a token's scopes, budget, expiry, allowed clients, rate limit, or approval policy.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "token": { "type": "integer" },
                    "name": { "type": "string" },
                    "scopes": { "type": "array", "items": { "type": "string" } },
                    "budget_requests": { "type": ["integer", "null"] },
                    "require_approval": { "type": "boolean" },
                    "allowed_clients": { "type": ["string", "null"] },
                    "allowed_ips": { "type": ["string", "null"] },
                    "rate_limit_override": { "type": ["integer", "null"] },
                    "expires_in_days": { "type": ["integer", "null"] }
                },
                "required": ["token"]
            }
        },
        { "name": "rotate_api_token", "description": "Rotate an API token; the new plaintext is returned once.", "inputSchema": { "type": "object", "properties": { "token": { "type": "integer" } }, "required": ["token"] } },
        { "name": "get_maintenance_status", "description": "Platform log-sink and build-cache settings.", "inputSchema": { "type": "object", "properties": {} } },
        { "name": "run_log_sink", "description": "Copy retained logs to the configured sink now.", "inputSchema": { "type": "object", "properties": { "dry_run": { "type": "boolean" } } } },
        { "name": "prune_log_sink", "description": "Delete sink objects beyond retention.", "inputSchema": { "type": "object", "properties": { "dry_run": { "type": "boolean" }, "older_than_days": { "type": "integer", "minimum": 1 } } } },
        { "name": "prune_build_cache", "description": "Measure and prune the shared BuildKit cache.", "inputSchema": { "type": "object", "properties": { "dry_run": { "type": "boolean" } } } },
        { "name": "reseal_secrets", "description": "Re-seal staged settings, CR env values, and snapshots with the current key.", "inputSchema": { "type": "object", "properties": { "dry_run": { "type": "boolean" } } } },
        { "name": "get_gitlab_connection", "description": "GitLab connection status.", "inputSchema": { "type": "object", "properties": { "organization": { "type": "string" } }, "required": ["organization"] } },
        { "name": "connect_gitlab", "description": "Validate and store a GitLab token sealed at rest.", "inputSchema": { "type": "object", "properties": { "organization": { "type": "string" }, "token": { "type": "string" } }, "required": ["organization", "token"] } },
        { "name": "disconnect_gitlab", "description": "Forget the organization's GitLab token.", "inputSchema": { "type": "object", "properties": { "organization": { "type": "string" } }, "required": ["organization"] } },
        { "name": "list_gitlab_projects", "description": "GitLab projects the token can see.", "inputSchema": { "type": "object", "properties": { "organization": { "type": "string" } }, "required": ["organization"] } },
        { "name": "list_gitlab_branches", "description": "Branches for a GitLab project.", "inputSchema": { "type": "object", "properties": { "organization": { "type": "string" }, "project": { "type": "string" } }, "required": ["organization", "project"] } },
        { "name": "get_bitbucket_connection", "description": "Bitbucket connection status.", "inputSchema": { "type": "object", "properties": { "organization": { "type": "string" } }, "required": ["organization"] } },
        { "name": "connect_bitbucket", "description": "Validate and store a Bitbucket token sealed at rest.", "inputSchema": { "type": "object", "properties": { "organization": { "type": "string" }, "token": { "type": "string" } }, "required": ["organization", "token"] } },
        { "name": "disconnect_bitbucket", "description": "Forget the organization's Bitbucket token.", "inputSchema": { "type": "object", "properties": { "organization": { "type": "string" } }, "required": ["organization"] } },
        { "name": "list_bitbucket_repositories", "description": "Bitbucket repositories the token can see.", "inputSchema": { "type": "object", "properties": { "organization": { "type": "string" } }, "required": ["organization"] } },
        { "name": "list_bitbucket_branches", "description": "Branches for a Bitbucket repository.", "inputSchema": { "type": "object", "properties": { "organization": { "type": "string" }, "repository": { "type": "string" } }, "required": ["organization", "repository"] } },
        {
            "name": "list_applications",
            "description": "List applications.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "default": 100 },
                    "offset": { "type": "integer", "default": 0 }
                }
            }
        },
        {
            "name": "list_environments",
            "description": "List environments for an application.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "application": { "type": "string" },
                    "limit": { "type": "integer", "default": 100 },
                    "offset": { "type": "integer", "default": 0 },
                    "status": { "type": "string" },
                    "event": { "type": "string" },
                    "days": { "type": "integer" }
                },
                "required": ["application"]
            }
        },
        {
            "name": "list_previews",
            "description": "List pull-request previews for an application.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "application": { "type": "string" },
                    "limit": { "type": "integer", "default": 100 },
                    "offset": { "type": "integer", "default": 0 }
                },
                "required": ["application"]
            }
        },
        {
            "name": "create_preview",
            "description": "Create or update a pull-request preview.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "application": { "type": "string" },
                    "pull_request": { "type": "integer" },
                    "branch": { "type": "string" },
                    "host": { "type": "string" },
                    "image": { "type": "string" },
                    "environment": { "type": "string" },
                    "database_branch": { "type": "boolean", "default": false },
                    "env": { "type": "object", "additionalProperties": { "type": "string" } }
                },
                "required": ["application", "pull_request", "branch"]
            }
        },
        {
            "name": "delete_preview",
            "description": "Delete a preview and its derived environment.",
            "inputSchema": {
                "type": "object",
                "properties": { "preview": { "type": "integer" } },
                "required": ["preview"]
            }
        },
        {
            "name": "refresh_preview_database",
            "description": "Copy the base database into a fresh preview branch.",
            "inputSchema": {
                "type": "object",
                "properties": { "preview": { "type": "integer" } },
                "required": ["preview"]
            }
        },
        {
            "name": "update_preview",
            "description": "Update a preview's branch, host, image, base environment, env vars, or scale settings.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "preview": { "type": "integer" },
                    "branch": { "type": "string" },
                    "host": { "type": "string" },
                    "image": { "type": "string" },
                    "environment": { "type": "string" },
                    "env": { "type": "object", "additionalProperties": { "type": "string" } },
                    "replicas": { "type": "integer" },
                    "scale_to_zero": { "type": "boolean" },
                    "sleep_timeout_seconds": { "type": "integer" }
                },
                "required": ["preview"]
            }
        },
        {
            "name": "prune_previews",
            "description": "List or delete previews older than N days.",            "inputSchema": {
                "type": "object",
                "properties": {
                    "older_than_days": { "type": "integer" },
                    "application": { "type": "string" },
                    "pull_request": { "type": "integer" },
                    "dry_run": { "type": "boolean", "default": true }
                },
                "required": ["older_than_days"]
            }
        },
        {
            "name": "deploy",
            "description": "Trigger a deployment for an environment.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "image": { "type": "string" },
                    "commit": { "type": "string", "description": "Build this commit instead of the branch head" },
                    "wait": { "type": "boolean", "default": false },
                    "idempotency_key": { "type": "string", "description": "Reuse the same deployment on retries" }
                },
                "required": ["environment"]
            }
        },
        {
            "name": "list_deployments",
            "description": "List deployments for an environment.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "limit": { "type": "integer", "default": 100 },
                    "offset": { "type": "integer", "default": 0 }
                },
                "required": ["environment"]
            }
        },
        {
            "name": "logs",
            "description": "Read container logs for an environment.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "tail": { "type": "integer", "default": 200 },
                    "container": { "type": "string", "default": "app" },
                    "grep": { "type": "string" },
                    "since_seconds": { "type": "integer" }
                },
                "required": ["environment"]
            }
        },
        {
            "name": "archive_logs",
            "description": "Copy an environment's current container logs into the retained archive.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" }
                },
                "required": ["environment"]
            }
        },
        {
            "name": "list_log_archives",
            "description": "List retained log chunks for an environment (metadata only).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "limit": { "type": "integer", "default": 20 }
                },
                "required": ["environment"]
            }
        },
        {
            "name": "export_log_archives",
            "description": "Download retained log chunks as newline-delimited JSON.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "limit": { "type": "integer", "default": 200 }
                },
                "required": ["environment"]
            }
        },
        {
            "name": "search_log_archives",
            "description": "Search retained log chunks for a case-insensitive substring.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "query": { "type": "string" },
                    "limit": { "type": "integer", "default": 20 }
                },
                "required": ["environment", "query"]
            }
        },
        {
            "name": "get_log_archive",
            "description": "Read one retained log chunk.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "archive": { "type": "integer" }
                },
                "required": ["environment", "archive"]
            }
        },
        {
            "name": "prune_log_archives",
            "description": "Delete retained log chunks older than N days for an environment.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "older_than_days": { "type": "integer", "default": 7 }
                },
                "required": ["environment"]
            }
        },
        {
            "name": "update_environment",
            "description": "Update an environment's branch, image, host, env, or scaling.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "branch": { "type": "string" },
                    "image": { "type": "string" },
                    "require_image_digest": { "type": "boolean", "description": "Reject images that are not pinned by digest" },
                    "host": { "type": "string" },
                    "replicas": { "type": "integer" },
                    "scale_to_zero": { "type": "boolean" },
                    "sleep_timeout_seconds": { "type": "integer" },
                    "resources": { "type": "array", "items": { "type": "string" } },
                    "scheduler": { "type": "boolean" },
                    "scheduler_command": { "type": "array", "items": { "type": "string" } },
                    "deploy_command": { "type": "string" },
                    "post_deploy_command": { "type": "string" },
                    "require_approval": { "type": "boolean" },
                    "security_headers": { "type": "boolean" },
                    "allowed_cidrs": { "type": "array", "items": { "type": "string" } },
                    "blocked_paths": { "type": "array", "items": { "type": "string" }, "description": "Path prefixes blocked at the edge" },
                    "max_body_bytes": { "type": "integer", "minimum": 0, "description": "Maximum request body in bytes" },
                    "rate_limit_per_second": { "type": "integer", "description": "Per-environment requests/second; only tightens the gateway global ceiling." },
                    "rate_limit_burst": { "type": "integer", "description": "Per-environment token bucket burst; only tightens the gateway global ceiling." },
                    "force_https": { "type": "boolean" },
                    "awake_start_utc": { "type": "string" },
                    "awake_end_utc": { "type": "string" },
                    "scheduled_replicas": { "type": "integer", "minimum": 0 },
                    "schedule_start_utc": { "type": "string" },
                    "schedule_end_utc": { "type": "string" },
                    "health_path": { "type": "string" },
                    "health_initial_delay_seconds": { "type": "integer" },
                    "health_period_seconds": { "type": "integer" },
                    "cpu_request": { "type": "string", "description": "Container CPU request, e.g. 250m." },
                    "cpu_limit": { "type": "string", "description": "Container CPU limit, e.g. 1." },
                    "memory_request": { "type": "string", "description": "Container memory request, e.g. 256Mi." },
                    "memory_limit": { "type": "string", "description": "Container memory limit, e.g. 512Mi." },
                    "env": { "type": "object", "additionalProperties": { "type": "string" } },
                    "secrets": { "type": "object", "additionalProperties": { "type": "string" } }
                },
                "required": ["environment"]
            }
        },
        {
            "name": "list_databases",
            "description": "List managed databases for an application.",
            "inputSchema": {
                "type": "object",
                "properties": { "application": { "type": "string" } },
                "required": ["application"]
            }
        },
        {
            "name": "create_database",
            "description": "Create a managed database.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "application": { "type": "string" },
                    "name": { "type": "string" },
                    "engine": { "type": "string", "enum": ["postgres", "mysql"], "default": "postgres", "description": "Bundled MySQL provisions the server and URL only; stats, users, and backups return 422." },
                    "version": { "type": "string", "description": "Postgres defaults to 17; MySQL accepts 8.0 or 8.4 and defaults to 8.4." },
                    "storage_gb": { "type": "integer", "default": 1 },
                    "extensions": { "type": "array", "items": { "type": "string" } },
                    "backup_schedule": { "type": "string" },
                    "sleep_after_seconds": { "type": "integer", "description": "Scale to zero after this many idle seconds; 0 disables." },
                    "pool_size": { "type": "integer", "description": "Enable PgBouncer with this server-pool size." },
                    "read_replicas": { "type": "integer", "description": "Streaming read replicas (0-5) exposed via <name>-replica." },
                    "external": { "type": "boolean", "description": "Attach an existing database instead of provisioning one." },
                    "url": { "type": "string", "description": "Connection URL for an external database (postgres:// or mysql://)." },
                    "provider": { "type": "string", "enum": ["generic", "aws-rds", "aws-aurora", "neon", "planetscale", "azure-flexible-server", "gcp-cloud-sql", "digitalocean"], "description": "External database provider preset; applies safe TLS defaults and validation." },
                    "idempotency_key": { "type": "string", "description": "Reuse the same database on retries." }
                },
                "required": ["application", "name"]
            }
        },
        {
            "name": "get_database",
            "description": "Show one managed database.",
            "inputSchema": {
                "type": "object",
                "properties": { "database": { "type": "string" } },
                "required": ["database"]
            }
        },
        {
            "name": "delete_database",
            "description": "Delete a managed database.",
            "inputSchema": {
                "type": "object",
                "properties": { "database": { "type": "string" } },
                "required": ["database"]
            }
        },
        {
            "name": "restart_database",
            "description": "Restart a managed database's pods.",
            "inputSchema": {
                "type": "object",
                "properties": { "database": { "type": "string" } },
                "required": ["database"]
            }
        },
        {
            "name": "promote_database_replica",
            "description": "Promote a read replica to primary (one-way, requires confirm).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "database": { "type": "string" },
                    "replica": { "type": "integer" },
                    "confirm": { "type": "boolean" }
                },
                "required": ["database", "replica", "confirm"]
            }
        },
        {
            "name": "pause_database",
            "description": "Stop a managed database, keeping its data.",
            "inputSchema": {
                "type": "object",
                "properties": { "database": { "type": "string" } },
                "required": ["database"]
            }
        },
        {
            "name": "resume_database",
            "description": "Start a paused database.",
            "inputSchema": {
                "type": "object",
                "properties": { "database": { "type": "string" } },
                "required": ["database"]
            }
        },
        {
            "name": "update_database",
            "description": "Update a database's storage, extensions, backup retention, or idle sleep.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "database": { "type": "string" },
                    "storage_gb": { "type": "integer" },
                    "extensions": { "type": "array", "items": { "type": "string" } },
                    "retention": { "type": "integer" },
                    "backup_schedule": { "type": "string" },
                    "sleep_after_seconds": { "type": "integer", "description": "Scale to zero after this many idle seconds; 0 disables." },
                    "pool_size": { "type": "integer", "description": "Enable PgBouncer with this server-pool size; null disables." },
                    "read_replicas": { "type": "integer", "description": "Streaming read replicas (0-5); null disables." }
                },
                "required": ["database"]
            }
        },
        {
            "name": "list_database_users",
            "description": "List extra database users and their connection URLs.",
            "inputSchema": {
                "type": "object",
                "properties": { "database": { "type": "string" } },
                "required": ["database"]
            }
        },
        {
            "name": "create_database_user",
            "description": "Create a read-only or read-write database user.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "database": { "type": "string" },
                    "name": { "type": "string" },
                    "privileges": { "type": "string", "enum": ["read-only", "read-write"] }
                },
                "required": ["database", "name"]
            }
        },
        {
            "name": "rotate_database_user",
            "description": "Rotate a database user's password and return the new URL.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "database": { "type": "string" },
                    "user": { "type": "string" }
                },
                "required": ["database", "user"]
            }
        },
        {
            "name": "delete_database_user",
            "description": "Drop a database user and its credentials.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "database": { "type": "string" },
                    "name": { "type": "string" }
                },
                "required": ["database", "name"]
            }
        },
        {
            "name": "upload_backup",
            "description": "Copy a finished backup dump to an attached S3 bucket.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "database": { "type": "string" },
                    "backup": { "type": "string" },
                    "bucket": { "type": "string" }
                },
                "required": ["database", "backup", "bucket"]
            }
        },
        {
            "name": "verify_backup",
            "description": "Restore a backup into a scratch database and verify it.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "database": { "type": "string" },
                    "backup": { "type": "string" }
                },
                "required": ["database", "backup"]
            }
        },
        {
            "name": "get_backup_schedule",
            "description": "Show the database's automatic backup schedule.",
            "inputSchema": {
                "type": "object",
                "properties": { "database": { "type": "string" } },
                "required": ["database"]
            }
        },
        {
            "name": "cleanup_backups",
            "description": "Apply the database's backup retention now.",
            "inputSchema": {
                "type": "object",
                "properties": { "database": { "type": "string" } },
                "required": ["database"]
            }
        },
        {
            "name": "retry_notification_delivery",
            "description": "Re-send a stored notification delivery.",
            "inputSchema": {
                "type": "object",
                "properties": { "delivery": { "type": "integer" } },
                "required": ["delivery"]
            }
        },
        {
            "name": "test_notification",
            "description": "Send a test webhook/email for an application's notification settings.",
            "inputSchema": {
                "type": "object",
                "properties": { "application": { "type": "string" } },
                "required": ["application"]
            }
        },
        {
            "name": "compare_deployments",
            "description": "Compare two deployments' image, digest, and commit.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "from": { "type": "integer" },
                    "to": { "type": "integer" }
                },
                "required": ["from", "to"]
            }
        },
        {
            "name": "prune_deployments",
            "description": "Delete terminal deployment history older than the retention window.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "older_than_days": { "type": "integer" },
                    "dry_run": { "type": "boolean", "default": false }
                }
            }
        },
        {
            "name": "list_buckets",
            "description": "List object storage buckets attached to an application.",
            "inputSchema": {
                "type": "object",
                "properties": { "application": { "type": "string" } },
                "required": ["application"]
            }
        },
        {
            "name": "create_bucket",
            "description": "Attach an external S3-compatible bucket.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "application": { "type": "string" },
                    "name": { "type": "string" },
                    "endpoint": { "type": "string" },
                    "bucket_name": { "type": "string" },
                    "region": { "type": "string", "default": "us-east-1" },
                    "access_key_id": { "type": "string" },
                    "secret_access_key": { "type": "string" },
                    "path_style": { "type": "boolean" },
                    "idempotency_key": { "type": "string", "description": "Reuse the same bucket on retries." }
                },
                "required": ["application", "name", "endpoint", "bucket_name", "access_key_id", "secret_access_key"]
            }
        },
        {
            "name": "delete_bucket",
            "description": "Detach an object storage bucket.",
            "inputSchema": {
                "type": "object",
                "properties": { "bucket": { "type": "string" } },
                "required": ["bucket"]
            }
        },
        {
            "name": "list_bucket_objects",
            "description": "List objects in an attached bucket, optionally by prefix.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "bucket": { "type": "string" },
                    "prefix": { "type": "string" },
                    "continuation_token": { "type": "string" },
                    "limit": { "type": "integer", "default": 100 }
                },
                "required": ["bucket"]
            }
        },
        {
            "name": "put_bucket_object",
            "description": "Upload a text object to an attached bucket.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "bucket": { "type": "string" },
                    "key": { "type": "string" },
                    "content": { "type": "string" },
                    "content_type": { "type": "string" }
                },
                "required": ["bucket", "key", "content"]
            }
        },
        {
            "name": "delete_bucket_object",
            "description": "Delete an object from an attached bucket.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "bucket": { "type": "string" },
                    "key": { "type": "string" }
                },
                "required": ["bucket", "key"]
            }
        },
        {
            "name": "update_bucket",
            "description": "Update a bucket's endpoint/region/name, path-style flag, or rotate credentials.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "bucket": { "type": "string" },
                    "endpoint": { "type": "string" },
                    "region": { "type": "string" },
                    "bucket_name": { "type": "string" },
                    "path_style": { "type": "boolean" },
                    "access_key_id": { "type": "string" },
                    "secret_access_key": { "type": "string" }
                },
                "required": ["bucket"]
            }
        },
        {
            "name": "presign_bucket_upload",
            "description": "Create a presigned PUT URL for uploading a bucket object, optionally bound to a Content-Type.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "bucket": { "type": "string" },
                    "key": { "type": "string" },
                    "expires": { "type": "integer", "minimum": 1, "maximum": 604800 },
                    "content_type": { "type": "string" }
                },
                "required": ["bucket", "key"]
            }
        },
        {
            "name": "presign_bucket_object",
            "description": "Create a presigned download URL for a bucket object.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "bucket": { "type": "string" },
                    "key": { "type": "string" },
                    "expires": { "type": "integer", "minimum": 1, "maximum": 604800 }
                },
                "required": ["bucket", "key"]
            }
        },
        {
            "name": "delete_bucket_prefix",
            "description": "Delete every object under a prefix (requires confirm).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "bucket": { "type": "string" },
                    "prefix": { "type": "string" },
                    "confirm": { "type": "boolean" }
                },
                "required": ["bucket", "prefix", "confirm"]
            }
        },
        {
            "name": "copy_bucket_object",
            "description": "Copy or move an object to another key.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "bucket": { "type": "string" },
                    "from": { "type": "string" },
                    "to": { "type": "string" },
                    "move_source": { "type": "boolean", "default": false }
                },
                "required": ["bucket", "from", "to"]
            }
        },
        {
            "name": "preview_bucket_object",
            "description": "Return a UTF-8 text preview of an object (up to 64 KiB).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "bucket": { "type": "string" },
                    "key": { "type": "string" }
                },
                "required": ["bucket", "key"]
            }
        },
        {
            "name": "get_bucket_object",
            "description": "Download an object's text content from an attached bucket.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "bucket": { "type": "string" },
                    "key": { "type": "string" }
                },
                "required": ["bucket", "key"]
            }
        },
        {
            "name": "list_caches",
            "description": "List managed caches for an application.",
            "inputSchema": {
                "type": "object",
                "properties": { "application": { "type": "string" } },
                "required": ["application"]
            }
        },
        {
            "name": "create_cache",
            "description": "Create a managed cache.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "application": { "type": "string" },
                    "name": { "type": "string" },
                    "size_mb": { "type": "integer", "default": 256 },
                    "eviction_policy": { "type": "string", "default": "allkeys-lru" },
                    "sleep_after_seconds": { "type": "integer", "description": "Scale to zero after this many idle seconds; 0 disables." },
                    "external": { "type": "boolean", "description": "Attach an existing Redis server instead of provisioning one." },
                    "url": { "type": "string", "description": "Connection URL for an external cache (redis:// or rediss://)." },
                    "provider": { "type": "string", "enum": ["generic", "aws-elasticache", "upstash", "azure-redis", "gcp-memorystore", "digitalocean"], "description": "External cache provider preset; applies TLS validation and defaults." },
                    "idempotency_key": { "type": "string", "description": "Reuse the same cache on retries." }
                },
                "required": ["application", "name"]
            }
        },
        {
            "name": "get_cache",
            "description": "Show one managed cache.",
            "inputSchema": {
                "type": "object",
                "properties": { "cache": { "type": "string" } },
                "required": ["cache"]
            }
        },
        {
            "name": "delete_cache",
            "description": "Delete a managed cache.",
            "inputSchema": {
                "type": "object",
                "properties": { "cache": { "type": "string" } },
                "required": ["cache"]
            }
        },
        {
            "name": "restart_cache",
            "description": "Restart a cache's pods.",
            "inputSchema": {
                "type": "object",
                "properties": { "cache": { "type": "string" } },
                "required": ["cache"]
            }
        },
        {
            "name": "list_cache_keys",
            "description": "Scan up to 50 cache keys matching a pattern with type and TTL.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "cache": { "type": "string" },
                    "pattern": { "type": "string", "default": "*" },
                    "limit": { "type": "integer", "default": 50 }
                },
                "required": ["cache"]
            }
        },
        {
            "name": "get_cache_key",
            "description": "Show a cache key's type, TTL, and value preview.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "cache": { "type": "string" },
                    "key": { "type": "string" }
                },
                "required": ["cache", "key"]
            }
        },
        {
            "name": "database_maintenance",
            "description": "Run VACUUM (ANALYZE) or ANALYZE on a database or table.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "database": { "type": "string" },
                    "operation": { "type": "string", "enum": ["vacuum", "analyze"], "default": "vacuum" },
                    "table": { "type": "string" }
                },
                "required": ["database"]
            }
        },
        {
            "name": "get_cache_history",
            "description": "Sampled memory/key/client history for a cache.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "cache": { "type": "string" },
                    "hours": { "type": "integer", "default": 24 }
                },
                "required": ["cache"]
            }
        },
        {
            "name": "sample_cache_stats",
            "description": "Record a stat sample for every cache now.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "delete_cache_key",
            "description": "Delete one key from a cache.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "cache": { "type": "string" },
                    "key": { "type": "string" }
                },
                "required": ["cache", "key"]
            }
        },
        {
            "name": "delete_cache_pattern",
            "description": "Delete up to a limit of keys matching a glob pattern (requires confirm).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "cache": { "type": "string" },
                    "pattern": { "type": "string" },
                    "limit": { "type": "integer" },
                    "confirm": { "type": "boolean" }
                },
                "required": ["cache", "pattern", "confirm"]
            }
        },
        {
            "name": "pause_cache",
            "description": "Stop a managed cache, keeping its volume.",
            "inputSchema": {
                "type": "object",
                "properties": { "cache": { "type": "string" } },
                "required": ["cache"]
            }
        },
        {
            "name": "resume_cache",
            "description": "Start a paused cache.",
            "inputSchema": {
                "type": "object",
                "properties": { "cache": { "type": "string" } },
                "required": ["cache"]
            }
        },
        {
            "name": "send_usage_alerts",
            "description": "Send usage threshold alerts now.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "list_audit_subscriptions",
            "description": "List an organization's audit webhook subscriptions.",
            "inputSchema": {
                "type": "object",
                "properties": { "organization": { "type": "string" } },
                "required": ["organization"]
            }
        },
        {
            "name": "create_audit_subscription",
            "description": "Create an audit webhook with per-action filters (for example deployment.*, token.rotated).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "organization": { "type": "string" },
                    "url": { "type": "string" },
                    "actions": { "type": "string", "default": "*" },
                    "actors": { "type": "string", "default": "*", "description": "Actor filters, for example system:*" },
                    "clients": { "type": "string", "default": "*", "description": "Client filters, for example stratus-mcp/*" },
                    "secret": { "type": "string" }
                },
                "required": ["organization", "url"]
            }
        },
        {
            "name": "update_audit_subscription",
            "description": "Update an audit webhook's URL, action filters, signing secret, or active state.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "organization": { "type": "string" },
                    "subscription": { "type": "integer" },
                    "url": { "type": "string" },
                    "actions": { "type": "string" },
                    "actors": { "type": "string" },
                    "clients": { "type": "string" },
                    "secret": { "type": "string" },
                    "active": { "type": "boolean" }
                },
                "required": ["organization", "subscription"]
            }
        },
        {
            "name": "delete_audit_subscription",
            "description": "Delete an audit webhook subscription.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "organization": { "type": "string" },
                    "subscription": { "type": "integer" }
                },
                "required": ["organization", "subscription"]
            }
        },
        {
            "name": "list_audit_subscription_deliveries",
            "description": "List recent delivery attempts for an audit webhook subscription.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "organization": { "type": "string" },
                    "subscription": { "type": "integer" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 200, "default": 20 }
                },
                "required": ["organization", "subscription"]
            }
        },
        {
            "name": "test_audit_subscription",
            "description": "Send a sample audit event to a subscription.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "organization": { "type": "string" },
                    "subscription": { "type": "integer" }
                },
                "required": ["organization", "subscription"]
            }
        },
        {
            "name": "dispatch_audit_subscription",
            "description": "Deliver pending audit events for a subscription now.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "organization": { "type": "string" },
                    "subscription": { "type": "integer" }
                },
                "required": ["organization", "subscription"]
            }
        },
        {
            "name": "export_organization_activity",
            "description": "Download an organization's audit stream as CSV.",
            "inputSchema": {
                "type": "object",
                "properties": { "organization": { "type": "string" } },
                "required": ["organization"]
            }
        },
        {
            "name": "redeliver_audit_subscription",
            "description": "Re-send the newest matching audit event (or one event) to a subscription.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "organization": { "type": "string" },
                    "subscription": { "type": "integer" },
                    "event_id": { "type": "integer" }
                },
                "required": ["organization", "subscription"]
            }
        },
        {
            "name": "test_organization_webhook",
            "description": "Send a sample event to an organization's notification URL and report delivery.",
            "inputSchema": {
                "type": "object",
                "properties": { "organization": { "type": "string" } },
                "required": ["organization"]
            }
        },
        {
            "name": "send_usage_digest",
            "description": "Email the 30-day usage digest to organizations with a notification email.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "send_backup_alerts",
            "description": "Email organizations whose databases have failed or stale backups.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "get_database_stats",
            "description": "Show a database's size, connections, tables, cache hit ratio, and replicas.",
            "inputSchema": {
                "type": "object",
                "properties": { "database": { "type": "string" } },
                "required": ["database"]
            }
        },
        {
            "name": "list_database_tables",
            "description": "List user tables with row counts and total sizes.",
            "inputSchema": {
                "type": "object",
                "properties": { "database": { "type": "string" } },
                "required": ["database"]
            }
        },
        {
            "name": "list_database_extensions",
            "description": "List installed PostgreSQL extensions and versions.",
            "inputSchema": {
                "type": "object",
                "properties": { "database": { "type": "string" } },
                "required": ["database"]
            }
        },
        {
            "name": "terminate_database_query",
            "description": "Terminate one active backend by PID (requires confirm).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "database": { "type": "string" },
                    "pid": { "type": "integer" },
                    "confirm": { "type": "boolean" }
                },
                "required": ["database", "pid", "confirm"]
            }
        },
        {
            "name": "reset_database_slow_queries",
            "description": "Clear pg_stat_statements for a managed database (requires confirm).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "database": { "type": "string" },
                    "confirm": { "type": "boolean" }
                },
                "required": ["database", "confirm"]
            }
        },
        {
            "name": "database_parameters",
            "description": "List editable PostgreSQL settings with their current values.",
            "inputSchema": {
                "type": "object",
                "properties": { "database": { "type": "string" } },
                "required": ["database"]
            }
        },
        {
            "name": "database_parameter_history",
            "description": "Show recent PostgreSQL parameter changes for a database.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "database": { "type": "string" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100 }
                },
                "required": ["database"]
            }
        },
        {
            "name": "set_database_parameter",
            "description": "Set an allowlisted PostgreSQL setting (some require a restart).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "database": { "type": "string" },
                    "name": { "type": "string" },
                    "value": { "type": "string" }
                },
                "required": ["database", "name", "value"]
            }
        },
        {
            "name": "database_slow_queries",
            "description": "Top statements by total execution time from pg_stat_statements.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "database": { "type": "string" },
                    "limit": { "type": "integer" }
                },
                "required": ["database"]
            }
        },
        {
            "name": "database_activity",
            "description": "List active database queries with state, wait event, and duration.",
            "inputSchema": {
                "type": "object",
                "properties": { "database": { "type": "string" } },
                "required": ["database"]
            }
        },
        {
            "name": "get_cache_stats",
            "description": "Show a cache's memory, keys, clients, and hit statistics.",
            "inputSchema": {
                "type": "object",
                "properties": { "cache": { "type": "string" } },
                "required": ["cache"]
            }
        },
        {
            "name": "auto_upsize_cache",
            "description": "Grow a cache when its last three samples are at or above 90% of its size.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "cache": { "type": "string" },
                    "dry_run": { "type": "boolean", "default": false }
                },
                "required": ["cache"]
            }
        },
        {
            "name": "flush_cache",
            "description": "Delete all keys in a cache.",
            "inputSchema": {
                "type": "object",
                "properties": { "cache": { "type": "string" } },
                "required": ["cache"]
            }
        },
        {
            "name": "update_cache",
            "description": "Update a cache's size, eviction policy, or idle sleep.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "cache": { "type": "string" },
                    "size_mb": { "type": "integer" },
                    "eviction_policy": { "type": "string" },
                    "sleep_after_seconds": { "type": "integer", "description": "Scale to zero after this many idle seconds; 0 disables." }
                },
                "required": ["cache"]
            }
        },
        {
            "name": "create_backup",
            "description": "Start an on-demand backup of a managed database.",
            "inputSchema": {
                "type": "object",
                "properties": { "database": { "type": "string" } },
                "required": ["database"]
            }
        },
        {
            "name": "list_backups",
            "description": "List backups for a managed database.",
            "inputSchema": {
                "type": "object",
                "properties": { "database": { "type": "string" } },
                "required": ["database"]
            }
        },
        {
            "name": "restore_database_to_time",
            "description": "Recover a copy of a database as of an RFC3339 time using the WAL archive.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "database": { "type": "string" },
                    "to_time": { "type": "string" },
                    "target": { "type": "string" }
                },
                "required": ["database", "to_time"]
            }
        },
        {
            "name": "clone_database_from_backup",
            "description": "Create a new managed database from a finished backup.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "database": { "type": "string" },
                    "backup": { "type": "string" },
                    "name": { "type": "string" },
                    "storage_gb": { "type": "integer" },
                    "confirm": { "type": "boolean" }
                },
                "required": ["database", "backup", "name", "confirm"]
            }
        },
        {
            "name": "delete_backup",
            "description": "Delete a backup Job.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "database": { "type": "string" },
                    "backup": { "type": "string" }
                },
                "required": ["database", "backup"]
            }
        },
        {
            "name": "get_deployment",
            "description": "Show one deployment.",
            "inputSchema": {
                "type": "object",
                "properties": { "deployment": { "type": "integer" } },
                "required": ["deployment"]
            }
        },
        {
            "name": "get_deployment_logs",
            "description": "Read build logs for a deployment.",
            "inputSchema": {
                "type": "object",
                "properties": { "deployment": { "type": "integer" } },
                "required": ["deployment"]
            }
        },
        {
            "name": "search_deployment_logs",
            "description": "Search a deployment's stored build logs and return matching lines with numbers.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "deployment": { "type": "integer" },
                    "query": { "type": "string" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 2000 },
                    "context": { "type": "integer", "minimum": 0, "maximum": 10 }
                },
                "required": ["deployment", "query"]
            }
        },
        {
            "name": "export_deployment_durations",
            "description": "Download per-deployment durations for an environment as CSV.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "days": { "type": "integer", "minimum": 1, "maximum": 90 }
                },
                "required": ["environment"]
            }
        },
        {
            "name": "deployment_durations",
            "description": "Summarize deployment durations for an environment.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "days": { "type": "integer", "minimum": 1, "maximum": 90 }
                },
                "required": ["environment"]
            }
        },
        {
            "name": "rollback_environment",
            "description": "Roll an environment back to its last succeeded image, or to a specific release.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "release": { "type": "integer" }
                },
                "required": ["environment"]
            }
        },
        {
            "name": "verify_domain",
            "description": "Check DNS resolution for a custom domain.",
            "inputSchema": {
                "type": "object",
                "properties": { "domain": { "type": "string" } },
                "required": ["domain"]
            }
        },
        {
            "name": "get_domain_certificate",
            "description": "Show the certificate issued for a custom domain.",
            "inputSchema": {
                "type": "object",
                "properties": { "domain": { "type": "string" } },
                "required": ["domain"]
            }
        },
        {
            "name": "issue_domain_certificate",
            "description": "Issue or renew a certificate for a custom domain.",
            "inputSchema": {
                "type": "object",
                "properties": { "domain": { "type": "string" } },
                "required": ["domain"]
            }
        },
        {
            "name": "update_application",
            "description": "Update an application's repository, branch, runtime, or deployment notification URL.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "application": { "type": "string" },
                    "repository": { "type": "string" },
                    "branch": { "type": "string" },
                    "notifications_url": { "type": "string" },
                    "notifications_email": { "type": "string" },
                    "notifications_secret": { "type": "string", "description": "HMAC-SHA256 secret; empty clears it" },
                    "approval_webhook_url": { "type": "string", "description": "Per-application approval webhook URL; empty falls back to the organization" },
                    "approval_webhook_secret": { "type": "string", "description": "HMAC-SHA256 secret for approval webhooks; empty clears it" },
                    "organization": { "type": "string" },
                    "root_directory": { "type": "string" },
                    "framework": { "type": "string" },
                    "build_commands": { "type": "string", "description": "Newline-separated commands" },
                    "traffic_alert_5xx": { "type": "integer", "minimum": 0 },
                    "wake_alert_ms": { "type": "integer", "minimum": 0 },
                    "preview_database_branch": { "type": "boolean", "description": "Branch the base database for each new preview" },
                    "buildkit_addr": { "type": "string", "description": "Remote BuildKit address for this application's builds" },
                    "cluster": { "type": "string", "description": "Registered cluster to deploy into; empty string returns to local" },
                    "runtime": { "type": "string", "enum": ["laravel-rust", "php-laravel", "laravel-go"], "description": "Runtime identifier" }
                },
                "required": ["application"]
            }
        },
        {
            "name": "test_route_alert",
            "description": "Send a sample route alert to the application's notification channels.",
            "inputSchema": {
                "type": "object",
                "properties": { "application": { "type": "string" } },
                "required": ["application"]
            }
        },
        {
            "name": "list_application_members",
            "description": "List explicit members for an application.",
            "inputSchema": {
                "type": "object",
                "properties": { "application": { "type": "string" } },
                "required": ["application"]
            }
        },
        {
            "name": "set_application_member",
            "description": "Add or update an application member role.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "application": { "type": "string" },
                    "user": { "type": "string" },
                    "role": { "type": "string", "enum": ["viewer", "developer", "admin"] }
                },
                "required": ["application", "user"]
            }
        },
        {
            "name": "remove_application_member",
            "description": "Remove an application member.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "application": { "type": "string" },
                    "member": { "type": "integer" }
                },
                "required": ["application", "member"]
            }
        },
        {
            "name": "list_notification_deliveries",
            "description": "List recent notification deliveries for an application.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "application": { "type": "string" },
                    "limit": { "type": "integer", "default": 100 },
                    "offset": { "type": "integer", "default": 0 }
                },
                "required": ["application"]
            }
        },
        {
            "name": "get_application_overview",
            "description": "Usage and deployment summary for an application.",
            "inputSchema": {
                "type": "object",
                "properties": { "application": { "type": "string" } },
                "required": ["application"]
            }
        },
        {
            "name": "import_application",
            "description": "Import an application manifest as an app with paused environments (requires confirm).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "organization_id": { "type": "integer" },
                    "manifest": { "type": "object" },
                    "slug": { "type": "string" },
                    "name": { "type": "string" },
                    "prefix": { "type": "string" },
                    "confirm": { "type": "boolean" },
                    "dry_run": { "type": "boolean" }
                },
                "required": ["organization_id", "manifest"]
            }
        },
        {
            "name": "export_application",
            "description": "Export an application manifest as JSON (credentials redacted by default).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "application": { "type": "string" },
                    "include_secrets": { "type": "boolean" }
                },
                "required": ["application"]
            }
        },
        {
            "name": "delete_application",
            "description": "Delete an application, its environments, and previews.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "application": { "type": "string" },
                    "confirm": { "type": "boolean" }
                },
                "required": ["application", "confirm"]
            }
        },
        {
            "name": "list_route_wakes",
            "description": "List recent scale-to-zero wakes recorded in traffic samples.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "hours": { "type": "integer", "minimum": 1, "maximum": 168 }
                }
            }
        },
        {
            "name": "export_route_traffic",
            "description": "Download sampled gateway traffic as CSV.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "hours": { "type": "integer", "minimum": 1, "maximum": 168 },
                    "host": { "type": "string" }
                }
            }
        },
        {
            "name": "clear_all_route_alert_states",
            "description": "Clear every route alert dedupe window (requires confirm).",
            "inputSchema": {
                "type": "object",
                "properties": { "confirm": { "type": "boolean" } },
                "required": ["confirm"]
            }
        },
        {
            "name": "clear_route_alert_state",
            "description": "Clear a host's route alert dedupe window (requires confirm).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "host": { "type": "string" },
                    "kind": { "type": "string" },
                    "confirm": { "type": "boolean" }
                },
                "required": ["host", "confirm"]
            }
        },
        {
            "name": "list_route_alert_states",
            "description": "Show current route alert dedupe windows.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "list_route_alerts",
            "description": "List recent route alert deliveries and failures.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100 }
                }
            }
        },
        {
            "name": "send_route_alerts",
            "description": "Send gateway 5xx/wake threshold alerts now.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "sample_route_traffic",
            "description": "Record a gateway traffic sample for every routed host now.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "send_environment_health_alerts",
            "description": "Alert application owners about environments with three unready samples.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "send_certificate_alerts",
            "description": "Email/webhook owners about certificates close to expiry.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "days": { "type": "integer", "minimum": 0, "maximum": 3650 }
                }
            }
        },
        {
            "name": "issue_route_certificate",
            "description": "Issue or renew the TLS certificate for a routed host.",
            "inputSchema": {
                "type": "object",
                "properties": { "host": { "type": "string" } },
                "required": ["host"]
            }
        },
        {
            "name": "remove_route_certificate",
            "description": "Remove a routed host's TLS certificate without deleting its domain.",
            "inputSchema": {
                "type": "object",
                "properties": { "host": { "type": "string" } },
                "required": ["host"]
            }
        },
        {
            "name": "run_scheduled_task",
            "description": "Run one scheduled maintenance task now (requires confirm).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "task": { "type": "string" },
                    "confirm": { "type": "boolean" }
                },
                "required": ["task", "confirm"]
            }
        },
        {
            "name": "preview_retention",
            "description": "Preview what audit, deployment, preview, and metric retention would delete without deleting.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "days": { "type": "integer", "minimum": 1, "maximum": 3650, "default": 30 }
                }
            }
        },
        {
            "name": "list_scheduled_runs",
            "description": "Show the last run of each scheduled maintenance task.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "search_resources",
            "description": "Search applications, environments, resources, buckets, and domains.",
            "inputSchema": {
                "type": "object",
                "properties": { "q": { "type": "string" } },
                "required": ["q"]
            }
        },
        {
            "name": "list_routes",
            "description": "List gateway hosts mapped to applications and environments.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "application": { "type": "string" },
                    "state": { "type": "string" },
                    "tls": { "type": "string" },
                    "page": { "type": "integer", "minimum": 1 },
                    "per_page": { "type": "integer", "minimum": 1, "maximum": 200 }
                }
            }
        },
        {
            "name": "prune_metric_samples",
            "description": "Prune old route, queue, cache, and health samples (dry run by default).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "older_than_days": { "type": "integer", "minimum": 1, "maximum": 365 },
                    "dry_run": { "type": "boolean" }
                }
            }
        },
        {
            "name": "get_metrics",
            "description": "Read Prometheus metrics.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "list_clusters",
            "description": "List Kubernetes clusters registered for multi-cluster deploys.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "create_cluster",
            "description": "Register a Kubernetes cluster from a kubeconfig (sealed at rest).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "api_url": { "type": "string" },
                    "namespace": { "type": "string", "default": "default" },
                    "gateway_url": { "type": "string", "description": "Public edge URL of a gateway in this cluster" },
                    "edge_namespace": { "type": "string", "description": "Namespace the edge gateway runs in (default stratus-edge)" },
                    "kubeconfig": { "type": "string", "description": "Kubeconfig YAML" }
                },
                "required": ["name", "api_url", "kubeconfig"]
            }
        },
        {
            "name": "delete_cluster",
            "description": "Remove a registered cluster.",
            "inputSchema": {
                "type": "object",
                "properties": { "name": { "type": "string" } },
                "required": ["name"]
            }
        },
        {
            "name": "cluster_health",
            "description": "Check a registered cluster's API server and namespace.",
            "inputSchema": {
                "type": "object",
                "properties": { "name": { "type": "string" } },
                "required": ["name"]
            }
        },
        {
            "name": "list_queues",
            "description": "List queue workers for an application.",
            "inputSchema": {
                "type": "object",
                "properties": { "application": { "type": "string" } },
                "required": ["application"]
            }
        },
        {
            "name": "create_queue",
            "description": "Create a queue worker.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "application": { "type": "string" },
                    "name": { "type": "string" },
                    "environment": { "type": "string" },
                    "queue_name": { "type": "string", "default": "default" },
                    "max_workers": { "type": "integer", "default": 1 },
                    "fifo": { "type": "boolean" },
                    "keep_awake": { "type": "boolean" },
                    "command": { "type": "array", "items": { "type": "string" } },
                    "backend": { "type": "string", "enum": ["redis", "sqs"], "description": "Backlog backend; SQS uses an external queue." },
                    "queue_url": { "type": "string", "description": "SQS queue URL (backend = sqs)" },
                    "region": { "type": "string", "description": "AWS region of the SQS queue" },
                    "endpoint": { "type": "string", "description": "Override the SQS API endpoint" },
                    "access_key_id": { "type": "string" },
                    "secret_access_key": { "type": "string" },
                    "idempotency_key": { "type": "string", "description": "Reuse the same queue worker on retries." }
                },
                "required": ["application", "name", "environment"]
            }
        },
        {
            "name": "get_queue_depth",
            "description": "Read the pending job depth from the queue's Redis or SQS backend.",
            "inputSchema": {
                "type": "object",
                "properties": { "queue": { "type": "string" } },
                "required": ["queue"]
            }
        },
        {
            "name": "export_queue_history",
            "description": "Download a queue's sampled backlog history as CSV.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "queue": { "type": "string" },
                    "hours": { "type": "integer", "minimum": 1, "maximum": 720 }
                },
                "required": ["queue"]
            }
        },
        {
            "name": "export_resource_activity",
            "description": "Download one resource's audit timeline as CSV.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["database", "cache", "queue", "bucket", "environment", "host"] },
                    "name": { "type": "string" }
                },
                "required": ["kind", "name"]
            }
        },
        {
            "name": "queue_scale_hint",
            "description": "Suggest a worker count from a queue's backlog and 24h history.",
            "inputSchema": {
                "type": "object",
                "properties": { "queue": { "type": "string" } },
                "required": ["queue"]
            }
        },
        {
            "name": "purge_queue",
            "description": "Delete every pending job in a queue (requires confirm).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "queue": { "type": "string" },
                    "confirm": { "type": "boolean" }
                },
                "required": ["queue", "confirm"]
            }
        },
        {
            "name": "send_queue_alerts",
            "description": "Send queue backlog alerts now.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "get_queue_history",
            "description": "Sampled backlog history for a queue (default 24 hours).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "queue": { "type": "string" },
                    "hours": { "type": "integer", "default": 24 }
                },
                "required": ["queue"]
            }
        },
        {
            "name": "list_queue_alert_states",
            "description": "List queue backlog alert dedupe windows.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "clear_queue_alert_state",
            "description": "Clear one queue's backlog alert dedupe window (requires confirm).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "queue": { "type": "string" },
                    "confirm": { "type": "boolean" }
                },
                "required": ["queue", "confirm"]
            }
        },
        {
            "name": "clear_all_queue_alert_states",
            "description": "Clear every queue backlog alert dedupe window (requires confirm).",
            "inputSchema": {
                "type": "object",
                "properties": { "confirm": { "type": "boolean" } },
                "required": ["confirm"]
            }
        },
        {
            "name": "sample_queue_depths",
            "description": "Record a backlog sample for every queue now.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "get_queue",
            "description": "Show one queue worker.",
            "inputSchema": {
                "type": "object",
                "properties": { "queue": { "type": "string" } },
                "required": ["queue"]
            }
        },
        {
            "name": "delete_queue",
            "description": "Delete a queue worker.",
            "inputSchema": {
                "type": "object",
                "properties": { "queue": { "type": "string" } },
                "required": ["queue"]
            }
        },
        {
            "name": "autoscale_queues",
            "description": "Recompute queue worker counts from backlog depth.",
            "inputSchema": {
                "type": "object",
                "properties": { "dry_run": { "type": "boolean" } }
            }
        },
        {
            "name": "pause_queue",
            "description": "Stop a queue's workers without deleting the queue.",
            "inputSchema": {
                "type": "object",
                "properties": { "queue": { "type": "string" } },
                "required": ["queue"]
            }
        },
        {
            "name": "list_failed_jobs",
            "description": "List failed jobs from an environment's failed_jobs table.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "limit": { "type": "integer" }
                },
                "required": ["environment"]
            }
        },
        {
            "name": "retry_failed_job",
            "description": "Push a failed job's payload back onto its queue.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "job": { "type": "integer" }
                },
                "required": ["environment", "job"]
            }
        },
        {
            "name": "purge_failed_jobs",
            "description": "Delete the oldest failed jobs without retrying (requires confirm).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "limit": { "type": "integer" },
                    "confirm": { "type": "boolean" }
                },
                "required": ["environment", "confirm"]
            }
        },
        {
            "name": "retry_all_failed_jobs",
            "description": "Retry the oldest failed jobs in an environment (requires confirm).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "limit": { "type": "integer" },
                    "confirm": { "type": "boolean" }
                },
                "required": ["environment", "confirm"]
            }
        },
        {
            "name": "forget_failed_job",
            "description": "Delete a failed job without retrying it (requires confirm).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "job": { "type": "integer" },
                    "confirm": { "type": "boolean" }
                },
                "required": ["environment", "job", "confirm"]
            }
        },
        {
            "name": "resume_queue",
            "description": "Resume a paused queue's workers.",
            "inputSchema": {
                "type": "object",
                "properties": { "queue": { "type": "string" } },
                "required": ["queue"]
            }
        },
        {
            "name": "update_queue",
            "description": "Update a queue worker's replicas, queue, command, FIFO, or keep-awake setting.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "queue": { "type": "string" },
                    "queue_name": { "type": "string" },
                    "max_workers": { "type": "integer" },
                    "min_workers": { "type": "integer" },
                    "alert_depth": { "type": "integer" },
                    "fifo": { "type": "boolean" },
                    "keep_awake": { "type": "boolean" },
                    "command": { "type": "array", "items": { "type": "string" } }
                },
                "required": ["queue"]
            }
        },
        {
            "name": "prune_audit_logs",
            "description": "List or delete audit events older than N days.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "older_than_days": { "type": "integer" },
                    "dry_run": { "type": "boolean", "default": true }
                },
                "required": ["older_than_days"]
            }
        },
        {
            "name": "audit_checkpoint",
            "description": "Hash and store the audit rows since the newest integrity checkpoint.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "audit_verify",
            "description": "Recompute the newest audit integrity checkpoint and report whether it matches.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "list_audit_logs",            "description": "List recent audit events, optionally filtered.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "default": 50 },
                    "action": { "type": "string" },
                    "subject_type": { "type": "string" },
                    "subject_id": { "type": "string" },
                    "actor": { "type": "string" },
                    "ip": { "type": "string", "description": "Client address (exact or trailing *)" },
                    "user_agent": { "type": "string", "description": "User agent (exact or trailing *)" },
                    "client": { "type": "string", "description": "Self-reported client (exact or trailing *)" },
                    "before_id": { "type": "integer" },
                    "days": { "type": "integer" }
                }
            }
        },
        {
            "name": "cancel_deployment",
            "description": "Cancel a queued or running deployment.",
            "inputSchema": {
                "type": "object",
                "properties": { "deployment": { "type": "integer" } },
                "required": ["deployment"]
            }
        },
        {
            "name": "retry_deployment",
            "description": "Retry a deployment using its stored image.",
            "inputSchema": {
                "type": "object",
                "properties": { "deployment": { "type": "integer" } },
                "required": ["deployment"]
            }
        },
        {
            "name": "list_releases",
            "description": "List succeeded releases for an environment.",
            "inputSchema": {
                "type": "object",
                "properties": { "environment": { "type": "string" } },
                "required": ["environment"]
            }
        },
        {
            "name": "clone_environment",
            "description": "Clone an environment.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "name": { "type": "string" },
                    "slug": { "type": "string" },
                    "host": { "type": "string" },
                    "copy_secrets": { "type": "boolean", "default": false }
                },
                "required": ["environment", "name", "slug"]
            }
        },
        {
            "name": "list_resource_grants",
            "description": "List explicit grants on a database, cache, or queue.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["database", "cache", "queue"] },
                    "name": { "type": "string" }
                },
                "required": ["kind", "name"]
            }
        },
        {
            "name": "set_resource_grant",
            "description": "Grant or update a user's access to one managed resource.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["database", "cache", "queue"] },
                    "name": { "type": "string" },
                    "user": { "type": "string" },
                    "role": { "type": "string", "enum": ["viewer", "developer", "admin"] }
                },
                "required": ["kind", "name", "user"]
            }
        },
        {
            "name": "remove_resource_grant",
            "description": "Remove a managed-resource grant.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["database", "cache", "queue"] },
                    "name": { "type": "string" },
                    "grant": { "type": "integer" }
                },
                "required": ["kind", "name", "grant"]
            }
        },
        {
            "name": "export_usage",
            "description": "Download the usage report as CSV.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "days": { "type": "integer", "default": 7 },
                    "organization": { "type": "string" }
                }
            }
        },
        {
            "name": "get_usage",
            "description": "Show hourly usage totals over the last N days.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "days": { "type": "integer", "default": 7 },
                    "organization": { "type": "string" },
                    "application": { "type": "string" },
                    "environment": { "type": "string" },
                    "actor": { "type": "string", "enum": ["human", "agent"] }
                }
            }
        },
        {
            "name": "get_api_usage",
            "description": "Show API requests attributed to each token and client, with shares and cost.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "days": { "type": "integer", "default": 30 },
                    "organization": { "type": "string" },
                    "application": { "type": "string" },
                    "environment": { "type": "string" },
                    "actor": { "type": "string", "enum": ["human", "agent"] }
                }
            }
        },
        {
            "name": "get_environment_usage",
            "description": "Show compute (replica-seconds) and API requests attributed per environment, including unattributed API requests.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "days": { "type": "integer", "default": 30, "minimum": 1, "maximum": 365 },
                    "organization": { "type": "string" },
                    "application": { "type": "string" },
                    "environment": { "type": "string" }
                }
            }
        },
        {
            "name": "get_api_usage_series",
            "description": "Daily API request totals for charts, optionally filtered by token or client.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "days": { "type": "integer", "default": 30, "minimum": 1, "maximum": 365 },
                    "organization": { "type": "string" },
                    "token": { "type": "integer" },
                    "client": { "type": "string" },
                    "application": { "type": "string" },
                    "environment": { "type": "string" },
                    "actor": { "type": "string", "enum": ["human", "agent"] }
                }
            }
        },
        {
            "name": "get_api_usage_spikes",
            "description": "Show tokens whose last 24 hours dwarf their prior weekly API volume.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "organization": { "type": "string" },
                    "application": { "type": "string" },
                    "environment": { "type": "string" },
                    "actor": { "type": "string", "enum": ["human", "agent"] }
                }
            }
        },
        {
            "name": "get_environment_metrics",
            "description": "Pod/restart/deployment metrics summary for an environment.",
            "inputSchema": {
                "type": "object",
                "properties": { "environment": { "type": "string" } },
                "required": ["environment"]
            }
        },
        {
            "name": "list_environment_members",
            "description": "List explicit grants for an environment.",
            "inputSchema": {
                "type": "object",
                "properties": { "environment": { "type": "string" } },
                "required": ["environment"]
            }
        },
        {
            "name": "set_environment_member",
            "description": "Grant or update a user's access to one environment.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "user": { "type": "string" },
                    "role": { "type": "string", "enum": ["viewer", "developer", "admin"] }
                },
                "required": ["environment", "user"]
            }
        },
        {
            "name": "remove_environment_member",
            "description": "Remove an environment grant.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "member": { "type": "integer" }
                },
                "required": ["environment", "member"]
            }
        },
        {
            "name": "list_environment_pods",
            "description": "List pods, readiness, and restart counts for an environment.",
            "inputSchema": {
                "type": "object",
                "properties": { "environment": { "type": "string" } },
                "required": ["environment"]
            }
        },
        {
            "name": "list_env_vars",
            "description": "List an environment's variables; sensitive values are masked unless reveal is set.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "reveal": { "type": "boolean", "description": "Show real values for sensitive keys (needs manage access)." }
                },
                "required": ["environment"]
            }
        },
        {
            "name": "diff_env_vars",
            "description": "Compare an environment's non-secret variables with another environment.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "with": { "type": "string" }
                },
                "required": ["environment", "with"]
            }
        },
        {
            "name": "set_env_var",
            "description": "Set one non-secret environment variable.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "key": { "type": "string" },
                    "value": { "type": "string" }
                },
                "required": ["environment", "key", "value"]
            }
        },
        {
            "name": "unset_env_var",
            "description": "Remove one non-secret environment variable.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "key": { "type": "string" }
                },
                "required": ["environment", "key"]
            }
        },
        {
            "name": "protect_environment",
            "description": "Require HTTP Basic auth for an environment's hosts.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "username": { "type": "string" },
                    "password": { "type": "string" }
                },
                "required": ["environment", "username", "password"]
            }
        },
        {
            "name": "unprotect_environment",
            "description": "Remove HTTP Basic auth from an environment.",
            "inputSchema": {
                "type": "object",
                "properties": { "environment": { "type": "string" } },
                "required": ["environment"]
            }
        },
        {
            "name": "set_environment_registry",
            "description": "Attach private registry credentials used to pull an environment's image.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "server": { "type": "string", "description": "Registry host or host:port" },
                    "username": { "type": "string" },
                    "password": { "type": "string" }
                },
                "required": ["environment", "server", "username", "password"]
            }
        },
        {
            "name": "set_environment_registry_ecr",
            "description": "Attach AWS ECR registry credentials; temporary tokens refresh automatically before they expire.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "region": { "type": "string", "description": "AWS region, e.g. us-east-1" },
                    "server": { "type": "string", "description": "Registry host, e.g. 123456789012.dkr.ecr.us-east-1.amazonaws.com" },
                    "access_key_id": { "type": "string" },
                    "secret_access_key": { "type": "string" },
                    "session_token": { "type": "string", "description": "Temporary session token, for assumed roles" }
                },
                "required": ["environment", "region", "server", "access_key_id", "secret_access_key"]
            }
        },
        {
            "name": "clear_environment_registry",
            "description": "Remove an environment's private registry credentials.",
            "inputSchema": {
                "type": "object",
                "properties": { "environment": { "type": "string" } },
                "required": ["environment"]
            }
        },
        {
            "name": "prune_registry",
            "description": "Report or delete old image tags from the registry, keeping environment and recent deployment images.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "application": { "type": "string", "description": "Restrict to one application slug" },
                    "keep": { "type": "integer", "description": "Deployments per environment whose image survives" },
                    "apply": { "type": "boolean", "description": "Delete the tags; default false (dry run)" }
                }
            }
        },
        {
            "name": "list_org_secrets",
            "description": "List the organization-wide secrets injected into every environment.",
            "inputSchema": {
                "type": "object",
                "properties": { "organization": { "type": "string" } },
                "required": ["organization"]
            }
        },
        {
            "name": "set_org_secret",
            "description": "Set an organization-wide secret (applied to new or restarted pods).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "organization": { "type": "string" },
                    "key": { "type": "string" },
                    "value": { "type": "string" }
                },
                "required": ["organization", "key", "value"]
            }
        },
        {
            "name": "unset_org_secret",
            "description": "Remove an organization-wide secret.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "organization": { "type": "string" },
                    "key": { "type": "string" }
                },
                "required": ["organization", "key"]
            }
        },
        {
            "name": "promote_environment_secrets",
            "description": "Move sensitive variables from the environment spec into its Kubernetes Secret (applied on the next deploy).",
            "inputSchema": {
                "type": "object",
                "properties": { "environment": { "type": "string" } },
                "required": ["environment"]
            }
        },
        {
            "name": "environment_doctor",
            "description": "Check an environment's configuration against its runtime's doctor rules and return the effective runtime summary (PHP/Go version, server mode, workers, schedule/queue/deploy commands).",
            "inputSchema": {
                "type": "object",
                "properties": { "environment": { "type": "string" } },
                "required": ["environment"]
            }
        },
        {
            "name": "purge_environment_cache",
            "description": "Purge the gateway's cached responses for an environment, one cache tag, or one URL path.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "tag": { "type": "string", "description": "Purge only responses carrying this Cache-Tag." },
                    "path": { "type": "string", "description": "Purge only this URL path and query, e.g. /blog?page=2." }
                },
                "required": ["environment"]
            }
        },
        {
            "name": "get_deploy_hook",
            "description": "Show an environment's public deploy hook URL.",
            "inputSchema": {
                "type": "object",
                "properties": { "environment": { "type": "string" } },
                "required": ["environment"]
            }
        },
        {
            "name": "rotate_deploy_hook",
            "description": "Create or replace an environment's public deploy hook.",
            "inputSchema": {
                "type": "object",
                "properties": { "environment": { "type": "string" } },
                "required": ["environment"]
            }
        },
        {
            "name": "revoke_deploy_hook",
            "description": "Delete an environment's public deploy hook.",
            "inputSchema": {
                "type": "object",
                "properties": { "environment": { "type": "string" } },
                "required": ["environment"]
            }
        },
        {
            "name": "prune_reverbs",
            "description": "Delete Reverb resources whose environment no longer exists.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "get_reverb",
            "description": "Show managed Reverb state for an environment.",
            "inputSchema": {
                "type": "object",
                "properties": { "environment": { "type": "string" } },
                "required": ["environment"]
            }
        },
        {
            "name": "enable_reverb",
            "description": "Create the environment's Reverb resource and inject REVERB_* variables.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "host": { "type": "string" },
                    "replicas": { "type": "integer", "minimum": 1, "maximum": 10 },
                    "allowed_origins": { "type": "string" }
                },
                "required": ["environment"]
            }
        },
        {
            "name": "disable_reverb",
            "description": "Delete the environment's Reverb resource and remove its variables.",
            "inputSchema": {
                "type": "object",
                "properties": { "environment": { "type": "string" } },
                "required": ["environment"]
            }
        },
        {
            "name": "list_environment_events",
            "description": "List recent Kubernetes events for an environment.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "limit": { "type": "integer", "default": 100 }
                },
                "required": ["environment"]
            }
        },
        {
            "name": "get_environment_status",
            "description": "Deployment and linked-resource readiness plus captured scheduled wake times for an environment.",
            "inputSchema": {
                "type": "object",
                "properties": { "environment": { "type": "string" } },
                "required": ["environment"]
            }
        },
        {
            "name": "get_environment_health",
            "description": "Readiness samples and uptime percentage for an environment.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "hours": { "type": "integer", "default": 24 }
                },
                "required": ["environment"]
            }
        },
        {
            "name": "sample_environment_health",
            "description": "Record readiness samples for every environment now.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "run_scheduler",
            "description": "Run an environment's scheduler command once as a Job.",
            "inputSchema": {
                "type": "object",
                "properties": { "environment": { "type": "string" } },
                "required": ["environment"]
            }
        },
        {
            "name": "lock_environment",
            "description": "Refuse deploys, rollbacks, retries, and canary promotes.",
            "inputSchema": {
                "type": "object",
                "properties": { "environment": { "type": "string" } },
                "required": ["environment"]
            }
        },
        {
            "name": "unlock_environment",
            "description": "Allow deployments again.",
            "inputSchema": {
                "type": "object",
                "properties": { "environment": { "type": "string" } },
                "required": ["environment"]
            }
        },
        {
            "name": "pause_environment",
            "description": "Scale an environment to zero and serve a paused page.",
            "inputSchema": {
                "type": "object",
                "properties": { "environment": { "type": "string" } },
                "required": ["environment"]
            }
        },
        {
            "name": "resume_environment",
            "description": "Resume a paused environment.",
            "inputSchema": {
                "type": "object",
                "properties": { "environment": { "type": "string" } },
                "required": ["environment"]
            }
        },
        {
            "name": "get_maintenance",
            "description": "Show maintenance mode for an environment.",
            "inputSchema": {
                "type": "object",
                "properties": { "environment": { "type": "string" } },
                "required": ["environment"]
            }
        },
        {
            "name": "enable_maintenance",
            "description": "Serve a maintenance page from the gateway.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "message": { "type": "string" }
                },
                "required": ["environment"]
            }
        },
        {
            "name": "disable_maintenance",
            "description": "Disable maintenance mode.",
            "inputSchema": {
                "type": "object",
                "properties": { "environment": { "type": "string" } },
                "required": ["environment"]
            }
        },
        {
            "name": "list_approvals",
            "description": "List decision requests. Decisions are bound to the artifact digest shown on each row.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "status": { "type": "string", "enum": ["pending", "approved", "rejected", "amended", "expired"] },
                    "subject": { "type": "string" },
                    "kind": { "type": "string", "enum": ["deployment", "action"] },
                    "application": { "type": "string" },
                    "limit": { "type": "integer", "default": 50, "maximum": 200 },
                    "offset": { "type": "integer", "default": 0 }
                }
            }
        },
        {
            "name": "get_approval",
            "description": "Show one approval, its digest, expiry, and signed decision link.",
            "inputSchema": {
                "type": "object",
                "properties": { "approval": { "type": "integer" } },
                "required": ["approval"]
            }
        },
        {
            "name": "decide_approval",
            "description": "Decide an approval: approve, reject, amend (request changes), or ask a question. Approve requires the digest to still match the deployment.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "approval": { "type": "integer" },
                    "decision": { "type": "string", "enum": ["approve", "reject", "amend", "ask"] },
                    "note": { "type": "string", "description": "Required for amend and ask" }
                },
                "required": ["approval", "decision"]
            }
        },
        {
            "name": "bulk_decide_approvals",
            "description": "Approve or reject several pending approvals in one call; per-id failures are reported, not fatal.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "ids": { "type": "array", "items": { "type": "integer" } },
                    "decision": { "type": "string", "enum": ["approve", "reject"] },
                    "note": { "type": "string" }
                },
                "required": ["ids", "decision"]
            }
        },
        {
            "name": "approve_deployment",
            "description": "Release a deployment that is awaiting approval.",
            "inputSchema": {
                "type": "object",
                "properties": { "deployment": { "type": "integer" } },
                "required": ["deployment"]
            }
        },
        {
            "name": "reject_deployment",
            "description": "Reject a deployment that is awaiting approval.",
            "inputSchema": {
                "type": "object",
                "properties": { "deployment": { "type": "integer" } },
                "required": ["deployment"]
            }
        },
        {
            "name": "get_canary",
            "description": "Show the canary image and readiness for an environment.",
            "inputSchema": {
                "type": "object",
                "properties": { "environment": { "type": "string" } },
                "required": ["environment"]
            }
        },
        {
            "name": "start_canary",
            "description": "Start a canary Deployment with a candidate image.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "image": { "type": "string" },
                    "replicas": { "type": "integer", "default": 1 },
                    "weight": { "type": "integer", "default": 0, "description": "Percentage of ordinary traffic" }
                },
                "required": ["environment", "image"]
            }
        },
        {
            "name": "promote_canary",
            "description": "Promote the canary image to the environment.",
            "inputSchema": {
                "type": "object",
                "properties": { "environment": { "type": "string" } },
                "required": ["environment"]
            }
        },
        {
            "name": "abort_canary",
            "description": "Discard the canary Deployment.",
            "inputSchema": {
                "type": "object",
                "properties": { "environment": { "type": "string" } },
                "required": ["environment"]
            }
        },
        {
            "name": "run_command",
            "description": "Run a one-off shell command in an environment's image.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "command": { "type": "string", "description": "e.g. ./app migrate --force" }
                },
                "required": ["environment", "command"]
            }
        },
        {
            "name": "list_commands",
            "description": "List recent one-off commands for an environment.",
            "inputSchema": {
                "type": "object",
                "properties": { "environment": { "type": "string" } },
                "required": ["environment"]
            }
        },
        {
            "name": "command_logs",
            "description": "Fetch logs for a one-off command Job.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "name": { "type": "string" }
                },
                "required": ["environment", "name"]
            }
        },
        {
            "name": "delete_command",
            "description": "Delete a one-off command Job.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "name": { "type": "string" }
                },
                "required": ["environment", "name"]
            }
        },
        {
            "name": "list_env_secrets",            "description": "List an environment's secret keys. Values are never returned.",
            "inputSchema": {
                "type": "object",
                "properties": { "environment": { "type": "string" } },
                "required": ["environment"]
            }
        },
        {
            "name": "set_env_secret",
            "description": "Set one environment secret and restart the environment.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "key": { "type": "string" },
                    "value": { "type": "string" }
                },
                "required": ["environment", "key", "value"]
            }
        },
        {
            "name": "unset_env_secret",
            "description": "Remove one environment secret and restart the environment.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment": { "type": "string" },
                    "key": { "type": "string" }
                },
                "required": ["environment", "key"]
            }
        }
    ]);

    let mut confirm_tools = HashSet::new();
    let mut dry_run_tools = HashSet::new();
    if let Some(tools) = list.as_array_mut() {
        for tool in tools {
            let name = tool.get("name").and_then(Value::as_str).unwrap_or("").to_string();
            let (read_only, destructive) = tool_effect(&name);

            if tool.pointer("/inputSchema/properties/confirm").is_some() {
                confirm_tools.insert(name.clone());
            }
            if tool.pointer("/inputSchema/properties/dry_run").is_some() {
                dry_run_tools.insert(name.clone());
            }
            tool["annotations"] = json!({
                "readOnlyHint": read_only,
                "destructiveHint": destructive,
                "openWorldHint": false
            });

            if destructive
                && let Some(properties) = tool
                    .pointer_mut("/inputSchema/properties")
                    .and_then(Value::as_object_mut)
            {
                properties.entry("confirm").or_insert(json!({
                    "type": "boolean",
                    "description": "Must be true to execute this destructive action."
                }));
                properties.entry("dry_run").or_insert(json!({
                    "type": "boolean",
                    "description": "Describe the action without executing it."
                }));
            }
        }
    }

    let _ = CONFIRM_TOOLS.set(confirm_tools);
    let _ = DRY_RUN_TOOLS.set(dry_run_tools);

    list
}

async fn list_resources(api: &Api) -> Result<Value, String> {
    let applications: Value = api.get("/applications").await?;
    let approvals: Value = api.get("/approvals?status=pending").await.unwrap_or(json!([]));
    let mut resources = vec![
        json!({
            "uri": "stratus://applications",
            "name": "applications",
            "description": "All Stratus applications",
            "mimeType": "application/json",
        }),
        json!({
            "uri": "stratus://environments",
            "name": "environments",
            "description": "All environments with app, replicas, and scale-to-zero settings",
            "mimeType": "application/json",
        }),
        json!({
            "uri": "stratus://deployments",
            "name": "deployments",
            "description": "The 50 most recent deployments across applications",
            "mimeType": "application/json",
        }),
        json!({
            "uri": "stratus://usage",
            "name": "usage",
            "description": "Usage totals for the last 7 days",
            "mimeType": "application/json",
        }),
        json!({
            "uri": "stratus://usage/current",
            "name": "usage-current",
            "description": "Live resource usage",
            "mimeType": "application/json",
        }),
        json!({
            "uri": "stratus://usage/api",
            "name": "usage-api",
            "description": "API requests attributed to each token and client over 7 days",
            "mimeType": "application/json",
        }),
        json!({
            "uri": "stratus://usage/environments",
            "name": "usage-environments",
            "description": "Compute and API requests attributed per environment over 7 days",
            "mimeType": "application/json",
        }),
        json!({
            "uri": "stratus://usage/api/spikes",
            "name": "usage-api-spikes",
            "description": "Tokens whose last 24 hours dwarf their prior week",
            "mimeType": "application/json",
        }),
        json!({
            "uri": "stratus://usage/api/series",
            "name": "usage-api-series",
            "description": "Daily API request totals for the last 7 days",
            "mimeType": "application/json",
        }),
        json!({
            "uri": "stratus://tokens",
            "name": "tokens",
            "description": "API token inventory with scopes, budgets, and 24h/30d request counts",
            "mimeType": "application/json",
        }),
        json!({
            "uri": "stratus://audit",
            "name": "audit",
            "description": "The 50 most recent audit events",
            "mimeType": "application/json",
        }),
        json!({
            "uri": "stratus://notifications",
            "name": "notifications",
            "description": "The 50 most recent webhook deliveries across applications",
            "mimeType": "application/json",
        }),
        json!({
            "uri": "stratus://organizations",
            "name": "organizations",
            "description": "All organizations",
            "mimeType": "application/json",
        }),
        json!({
            "uri": "stratus://approvals",
            "name": "approvals",
            "description": "Pending decision requests, each bound to an artifact digest",
            "mimeType": "application/json",
        }),
    ];

    if let Some(items) = approvals.as_array() {
        for approval in items {
            if let Some(id) = approval.get("id").and_then(Value::as_i64) {
                resources.push(json!({
                    "uri": format!("stratus://approvals/{id}"),
                    "name": format!("approval-{id}"),
                    "description": approval
                        .get("summary")
                        .and_then(Value::as_str)
                        .unwrap_or("Pending approval"),
                    "mimeType": "application/json",
                }));
            }
        }
    }

    if let Some(items) = applications.as_array() {
        for application in items {
            if let Some(slug) = application.get("slug").and_then(Value::as_str) {
                resources.push(json!({
                    "uri": format!("stratus://applications/{slug}/environments"),
                    "name": format!("{slug}-environments"),
                    "description": format!("Environments for {slug}"),
                    "mimeType": "application/json",
                }));
                resources.push(json!({
                    "uri": format!("stratus://applications/{slug}/previews"),
                    "name": format!("{slug}-previews"),
                    "description": format!("Pull-request previews for {slug}"),
                    "mimeType": "application/json",
                }));
                resources.push(json!({
                    "uri": format!("stratus://applications/{slug}/buckets"),
                    "name": format!("{slug}-buckets"),
                    "description": format!("Object storage buckets for {slug}"),
                    "mimeType": "application/json",
                }));
                resources.push(json!({
                    "uri": format!("stratus://applications/{slug}/databases"),
                    "name": format!("{slug}-databases"),
                    "description": format!("Managed databases for {slug}"),
                    "mimeType": "application/json",
                }));
                resources.push(json!({
                    "uri": format!("stratus://applications/{slug}/caches"),
                    "name": format!("{slug}-caches"),
                    "description": format!("Managed caches for {slug}"),
                    "mimeType": "application/json",
                }));
                resources.push(json!({
                    "uri": format!("stratus://applications/{slug}/queues"),
                    "name": format!("{slug}-queues"),
                    "description": format!("Queue workers for {slug}"),
                    "mimeType": "application/json",
                }));
                resources.push(json!({
                    "uri": format!("stratus://applications/{slug}/members"),
                    "name": format!("{slug}-members"),
                    "description": format!("Explicit members for {slug}"),
                    "mimeType": "application/json",
                }));

                if let Ok(Value::Array(environments)) =
                    api.get::<Value>(&format!("/applications/{slug}/environments")).await
                {
                    for environment in environments {
                        if let Some(environment_slug) = environment.get("slug").and_then(Value::as_str) {
                            resources.push(json!({
                                "uri": format!("stratus://environments/{environment_slug}/events"),
                                "name": format!("{environment_slug}-events"),
                                "description": format!("Recent Kubernetes events for {environment_slug}"),
                                "mimeType": "application/json",
                            }));
                            resources.push(json!({
                                "uri": format!("stratus://environments/{environment_slug}/logs"),
                                "name": format!("{environment_slug}-logs"),
                                "description": format!("Recent logs for {environment_slug}"),
                                "mimeType": "text/plain",
                            }));
                            resources.push(json!({
                                "uri": format!("stratus://environments/{environment_slug}/deployments"),
                                "name": format!("{environment_slug}-deployments"),
                                "description": format!("Recent deployments for {environment_slug}"),
                                "mimeType": "application/json",
                            }));
                            resources.push(json!({
                                "uri": format!("stratus://environments/{environment_slug}/releases"),
                                "name": format!("{environment_slug}-releases"),
                                "description": format!("Succeeded releases for {environment_slug}"),
                                "mimeType": "application/json",
                            }));
                        }
                    }
                }
            }
        }
    }

    if let Ok(Value::Array(organizations)) = api.get::<Value>("/organizations").await {
        for organization in organizations {
            if let Some(slug) = organization.get("slug").and_then(Value::as_str) {
                resources.push(json!({
                    "uri": format!("stratus://organizations/{slug}/members"),
                    "name": format!("{slug}-members"),
                    "description": format!("Members of {slug}"),
                    "mimeType": "application/json",
                }));
                resources.push(json!({
                    "uri": format!("stratus://organizations/{slug}/invitations"),
                    "name": format!("{slug}-invitations"),
                    "description": format!("Pending invitations for {slug}"),
                    "mimeType": "application/json",
                }));
            }
        }
    }

    Ok(Value::Array(resources))
}

async fn read_resource(api: &Api, uri: &str) -> Result<String, String> {
    if uri == "stratus://applications" {
        let applications: Value = api.get("/applications").await?;
        return Ok(pretty(applications));
    }
    if uri == "stratus://deployments" {
        let deployments: Value = api.get("/deployments?limit=50").await?;
        return Ok(pretty(deployments));
    }
    if uri == "stratus://environments" {
        let applications: Value = api.get("/applications").await?;
        let mut environments = Vec::new();
        for application in applications.as_array().cloned().unwrap_or_default() {
            let Some(slug) = application.get("slug").and_then(Value::as_str) else {
                continue;
            };
            if let Ok(rows) = api
                .get::<Value>(&format!("/applications/{}/environments", urlencode(slug)))
                .await
            {
                environments.extend(rows.as_array().cloned().unwrap_or_default());
            }
        }
        return Ok(pretty(Value::Array(environments)));
    }
    if uri == "stratus://usage" {
        let usage: Value = api.get("/usage?days=7").await?;
        return Ok(pretty(usage));
    }
    if uri == "stratus://usage/current" {
        let usage: Value = api.get("/usage/current").await?;
        return Ok(pretty(usage));
    }
    if uri == "stratus://usage/api" {
        let usage: Value = api.get("/usage/api?days=7").await?;
        return Ok(pretty(usage));
    }
    if uri == "stratus://usage/environments" {
        let usage: Value = api.get("/usage/environments?days=7").await?;
        return Ok(pretty(usage));
    }
    if uri == "stratus://usage/api/spikes" {
        let spikes: Value = api.get("/usage/api/spikes").await?;
        return Ok(pretty(spikes));
    }
    if uri == "stratus://usage/api/series" {
        let series: Value = api.get("/usage/api/series?days=7").await?;
        return Ok(pretty(series));
    }
    if uri == "stratus://tokens" {
        let tokens: Value = api.get("/tokens").await?;
        return Ok(pretty(tokens));
    }
    if uri == "stratus://audit" {
        let audit: Value = api.get("/audit-logs?limit=50").await?;
        return Ok(pretty(audit));
    }
    if uri == "stratus://notifications" {
        let deliveries: Value = api.get("/notifications?limit=50").await?;
        return Ok(pretty(deliveries));
    }
    if uri == "stratus://organizations" {
        let organizations: Value = api.get("/organizations").await?;
        return Ok(pretty(organizations));
    }
    if uri == "stratus://approvals" {
        let approvals: Value = api.get("/approvals?status=pending").await?;
        return Ok(pretty(approvals));
    }
    if let Some(id) = uri.strip_prefix("stratus://approvals/") {
        let id: i64 = id.parse().map_err(|_| format!("unknown resource: {uri}"))?;
        let approval: Value = api.get(&format!("/approvals/{id}")).await?;
        return Ok(pretty(approval));
    }

    if let Some(path) = uri.strip_prefix("stratus://organizations/") {
        let (organization, kind) = path.split_once('/').ok_or_else(|| format!("unknown resource: {uri}"))?;
        return match kind {
            "members" => Ok(pretty(
                api.get(&format!("/organizations/{organization}/members")).await?,
            )),
            "invitations" => Ok(pretty(
                api.get(&format!("/organizations/{organization}/invitations")).await?,
            )),
            other => Err(format!("unknown resource kind: {other}")),
        };
    }

    if let Some(path) = uri.strip_prefix("stratus://environments/") {
        let (environment, kind) = path.split_once('/').ok_or_else(|| format!("unknown resource: {uri}"))?;
        return match kind {
            "events" => Ok(pretty(
                api.get(&format!("/environments/{environment}/events?limit=100"))
                    .await?,
            )),
            "logs" => Ok(api
                .get_text(&format!("/environments/{environment}/logs?tail=200"))
                .await?),
            "deployments" => Ok(pretty(
                api.get(&format!("/environments/{environment}/deployments?limit=20"))
                    .await?,
            )),
            "releases" => Ok(pretty(api.get(&format!("/environments/{environment}/releases")).await?)),
            other => Err(format!("unknown resource kind: {other}")),
        };
    }

    let path = uri
        .strip_prefix("stratus://applications/")
        .ok_or_else(|| format!("unknown resource: {uri}"))?;
    let (application, kind) = path.split_once('/').ok_or_else(|| format!("unknown resource: {uri}"))?;

    let value: Value = match kind {
        "environments" => api.get(&format!("/applications/{application}/environments")).await?,
        "previews" => api.get(&format!("/applications/{application}/previews")).await?,
        "buckets" => api.get(&format!("/applications/{application}/buckets")).await?,
        "databases" => api.get(&format!("/applications/{application}/databases")).await?,
        "caches" => api.get(&format!("/applications/{application}/caches")).await?,
        "queues" => api.get(&format!("/applications/{application}/queues")).await?,
        "members" => api.get(&format!("/applications/{application}/members")).await?,
        other => return Err(format!("unknown resource kind: {other}")),
    };

    Ok(pretty(value))
}

fn prompts() -> Value {
    json!([
        {
            "name": "deploy_environment",
            "description": "Deploy an environment and follow the result.",
            "arguments": [{ "name": "environment", "required": true }]
        },
        {
            "name": "create_preview",
            "description": "Create a pull-request preview.",
            "arguments": [
                { "name": "application", "required": true },
                { "name": "pull_request", "required": true },
                { "name": "branch", "required": true }
            ]
        },
        {
            "name": "inspect_usage",
            "description": "Summarize usage over the last N days and compare quotas.",
            "arguments": [{ "name": "days", "required": false }]
        },
        {
            "name": "review_deployments",
            "description": "Summarize recent deployments across applications, focusing on queued and failed ones.",
            "arguments": []
        },
        {
            "name": "review_environments",
            "description": "Summarize environments, scale-to-zero state, and any paused or unhealthy ones without changing them.",
            "arguments": []
        },
        {
            "name": "troubleshoot_environment",
            "description": "Inspect deployments and logs for an environment.",
            "arguments": [{ "name": "environment", "required": true }]
        },
        {
            "name": "review_approvals",
            "description": "Summarize pending approvals and their digests without deciding.",
            "arguments": []
        },
        {
            "name": "review_webhook_failures",
            "description": "Summarize failed webhook deliveries and suggest redelivery without retrying automatically.",
            "arguments": []
        },
        {
            "name": "review_audit",
            "description": "Summarize recent audit events, focusing on denials, failures, and approval activity without changing anything.",
            "arguments": [{ "name": "limit", "required": false }]
        },
        {
            "name": "review_token_hygiene",
            "description": "Review the token inventory for unused, stale, or expiring credentials without revoking them.",
            "arguments": []
        },
        {
            "name": "review_fleet_usage",
            "description": "Summarize API usage per token and client, including spikes, without changing budgets.",
            "arguments": [{ "name": "days", "required": false }]
        }
    ])
}

/// Prompt arguments are strings per the MCP schema; accept numbers too.
fn arg_i64(arguments: &Value, key: &str, fallback: i64) -> i64 {
    arguments
        .get(key)
        .and_then(|value| {
            value
                .as_i64()
                .or_else(|| value.as_str().and_then(|text| text.trim().parse::<i64>().ok()))
        })
        .unwrap_or(fallback)
}

fn prompt(name: &str, arguments: &Value) -> Result<Value, String> {
    let environment = arguments
        .get("environment")
        .and_then(Value::as_str)
        .unwrap_or("production");
    let application = arguments.get("application").and_then(Value::as_str).unwrap_or("siren");
    let pull_request = arg_i64(arguments, "pull_request", 1);
    let branch = arguments.get("branch").and_then(Value::as_str).unwrap_or("main");

    let text = match name {
        "deploy_environment" => format!(
            "Call deploy with environment={environment}, then list_deployments and get_deployment until the status is terminal. Report the image, digest, and any failure_reason."
        ),
        "create_preview" => format!(
            "Call create_preview with application={application}, pull_request={pull_request}, branch={branch}. Then list_previews and report the host and status."
        ),
        "inspect_usage" => format!(
            "Call get_usage with days={} and organization when relevant, then summarize totals and any limits above 80%.",
            arg_i64(arguments, "days", 7)
        ),
        "review_deployments" => "Read the stratus://deployments resource. Report recent deployments by application/environment, status, commit/image, and failure reason. Flag queued or failed deployments and stale queued rows; do not cancel or retry anything without a human request.".to_string(),
        "review_environments" => "Read the stratus://environments resource. For each environment report application, replicas, scale-to-zero, paused state, and scheduler. Flag paused environments, zero-replica non-scaled environments, and anything that looks stale. Do not change replicas or pause state.".to_string(),
        "troubleshoot_environment" => format!(
            "For environment={environment}: call list_deployments, get_deployment for the latest, then logs with tail=200. Summarize the failure and the most relevant log lines."
        ),
        "review_approvals" => "Read the stratus://approvals resource. For each pending approval report the id, subject, summary, digest, requester, and expiry. Do not call decide_approval until the human names a decision; approvals are digest-bound and a different artifact needs a new request.".to_string(),
        "review_webhook_failures" => "Read the stratus://notifications resource. List failed deliveries with application, event, attempts, response code/error, and created_at. Group repeats by application/event, and suggest the application notification retry endpoint for the chosen delivery. Do not retry automatically.".to_string(),
        "review_audit" => format!(
            "Read the stratus://audit resource (limit={}). Summarize denials and failures (insufficient_scope, client_not_allowed, token_ip_not_allowed, agent_cannot_decide, approval.*, *.failed), and note the actors and clients involved. Do not mutate anything.",
            arg_i64(arguments, "limit", 50)
        ),
        "review_token_hygiene" => "Read the stratus://tokens resource. For each token report name, actor, scopes, budget use, 24h/30d requests, last client, and expiry. Flag tokens with zero requests in 30 days, idle >= 30 days, or expiry within 7 days, and note client pins or approval requirements. Do not revoke, rotate, or change scopes; ask the human first.".to_string(),
        "review_fleet_usage" => format!(
            "Read the stratus://usage/api resource (days={}), stratus://usage/api/spikes, and stratus://usage/environments. Report total requests, the top tokens and clients with shares, agent versus human split, any spike above 3x baseline, and compute (replica-seconds) per environment plus unattributed API requests. Do not change budgets, scopes, or approvals; this is a read-only review.",
            arg_i64(arguments, "days", 7)
        ),
        other => return Err(format!("unknown prompt: {other}")),
    };

    Ok(json!({
        "description": format!("Stratus prompt: {name}"),
        "messages": [{
            "role": "user",
            "content": { "type": "text", "text": text }
        }]
    }))
}

async fn call_tool(api: &Api, name: &str, arguments: Value) -> Result<String, String> {
    if !profile_allows(profile(), name) {
        return Err(format!(
            "`{name}` is not available in the `{}` profile",
            profile().as_str()
        ));
    }

    let gate = gate(name, arguments)?;
    let arguments = gate.arguments;
    // The control plane owns the effect policy; forward the decision.
    let api = api.effect(gate.confirm, gate.dry_run);
    // `_approval` lets an agent retry a 202 with a human-approved request.
    let api = match arguments.get("_approval").and_then(Value::as_i64) {
        Some(approval) => api.with_approval(approval),
        None => api,
    };

    let text = match name {
        "status" => pretty(api.health().await?),
        "list_users" => {
            let users: Value = api.get("/users").await?;
            pretty(users)
        }
        "create_user" => {
            let name = required_string(&arguments, "name")?;
            let email = required_string(&arguments, "email")?;
            let user: Value = api.post("/users", &json!({ "name": name, "email": email })).await?;
            pretty(user)
        }
        "delete_user" => {
            let user = required_i64(&arguments, "user")?;
            let result = api.delete(&format!("/users/{user}")).await?;
            pretty(result)
        }
        "list_members" => {
            let organization = required_string(&arguments, "organization")?;
            let members: Value = api.get(&format!("/organizations/{organization}/members")).await?;
            pretty(members)
        }
        "add_member" => {
            let organization = required_string(&arguments, "organization")?;
            let user = required_string(&arguments, "user")?;
            let role = arguments.get("role").and_then(Value::as_str).unwrap_or("member");
            let member: Value = api
                .post(
                    &format!("/organizations/{organization}/members"),
                    &json!({ "user": user, "role": role }),
                )
                .await?;
            pretty(member)
        }
        "remove_member" => {
            let organization = required_string(&arguments, "organization")?;
            let membership = required_i64(&arguments, "membership")?;
            let result = api
                .delete(&format!("/organizations/{organization}/members/{membership}"))
                .await?;
            pretty(result)
        }
        "list_roles" => {
            let organization = required_string(&arguments, "organization")?;
            let roles: Value = api.get(&format!("/organizations/{organization}/roles")).await?;
            pretty(roles)
        }
        "create_role" => {
            let organization = required_string(&arguments, "organization")?;
            let name = required_string(&arguments, "name")?;
            let base_role = arguments
                .get("base_role")
                .and_then(Value::as_str)
                .unwrap_or("developer");
            let permissions: Vec<&str> = arguments
                .get("permissions")
                .and_then(Value::as_array)
                .map(|items| items.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let mut body = json!({ "name": name, "base_role": base_role });
            if !permissions.is_empty() {
                body["permissions"] = json!(permissions);
            }
            let role: Value = api.post(&format!("/organizations/{organization}/roles"), &body).await?;
            pretty(role)
        }
        "update_role" => {
            let organization = required_string(&arguments, "organization")?;
            let role = required_string(&arguments, "role")?;
            let permissions: Vec<&str> = arguments
                .get("permissions")
                .and_then(Value::as_array)
                .map(|items| items.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let updated: Value = api
                .patch(
                    &format!("/organizations/{organization}/roles/{role}"),
                    &json!({ "permissions": permissions }),
                )
                .await?;
            pretty(updated)
        }
        "delete_role" => {
            let organization = required_string(&arguments, "organization")?;
            let role = required_string(&arguments, "role")?;
            let result = api
                .delete(&format!("/organizations/{organization}/roles/{role}"))
                .await?;
            pretty(result)
        }
        "invite_member" => {
            let organization = required_string(&arguments, "organization")?;
            let email = required_string(&arguments, "email")?;
            let role = arguments.get("role").and_then(Value::as_str).unwrap_or("member");
            let invitation: Value = api
                .post(
                    &format!("/organizations/{organization}/invitations"),
                    &json!({ "email": email, "role": role }),
                )
                .await?;
            pretty(invitation)
        }
        "list_invitations" => {
            let organization = required_string(&arguments, "organization")?;
            let invitations: Value = api.get(&format!("/organizations/{organization}/invitations")).await?;
            pretty(invitations)
        }
        "resend_invitation" => {
            let organization = required_string(&arguments, "organization")?;
            let invitation = required_i64(&arguments, "invitation")?;
            let result: Value = api
                .post(
                    &format!("/organizations/{organization}/invitations/{invitation}/resend"),
                    &json!({}),
                )
                .await?;
            pretty(result)
        }
        "revoke_invitation" => {
            let organization = required_string(&arguments, "organization")?;
            let invitation = required_i64(&arguments, "invitation")?;
            let result = api
                .delete(&format!("/organizations/{organization}/invitations/{invitation}"))
                .await?;
            pretty(result)
        }
        "list_organizations" => {
            let organizations: Value = api.get(&format!("/organizations{}", page_suffix(&arguments))).await?;
            pretty(organizations)
        }
        "get_organization_overview" => {
            let organization = required_string(&arguments, "organization")?;
            let overview: Value = api
                .get(&format!(
                    "/organizations/{organization}/overview{}",
                    page_suffix(&arguments)
                ))
                .await?;
            pretty(overview)
        }
        "create_organization" => {
            let mut body = json!({
                "name": required_string(&arguments, "name")?,
                "slug": required_string(&arguments, "slug")?,
            });
            for field in [
                "max_applications",
                "max_environments",
                "max_databases",
                "max_caches",
                "max_queues",
                "max_previews",
                "max_compute_seconds",
                "max_database_gib_seconds",
                "max_cache_mib_seconds",
                "max_queue_worker_seconds",
                "notification_url",
                "notification_email",
                "usage_alert_threshold",
                "retention_tier",
                "audit_retention_days",
                "usage_retention_days",
            ] {
                if let Some(value) = arguments.get(field) {
                    body[field] = value.clone();
                }
            }
            let organization: Value = api.post("/organizations", &body).await?;
            pretty(organization)
        }
        "update_organization" => {
            let organization = required_string(&arguments, "organization")?;
            let mut body = json!({});
            for field in [
                "name",
                "slug",
                "max_applications",
                "max_environments",
                "max_databases",
                "max_caches",
                "max_queues",
                "max_previews",
                "max_compute_seconds",
                "max_database_gib_seconds",
                "max_cache_mib_seconds",
                "max_queue_worker_seconds",
                "notification_url",
                "notification_email",
                "usage_alert_threshold",
                "audit_retention_days",
                "retention_tier",
                "usage_retention_days",
                "api_ip_allowlist",
                "api_request_budget",
                "webhook_secret",
            ] {
                if let Some(value) = arguments.get(field) {
                    body[field] = value.clone();
                }
            }
            let updated: Value = api.patch(&format!("/organizations/{organization}"), &body).await?;
            pretty(updated)
        }
        "delete_organization" => {
            let organization = required_string(&arguments, "organization")?;
            let force = arguments.get("force").and_then(Value::as_bool).unwrap_or(false);
            let path = if force {
                format!("/organizations/{organization}?force=true")
            } else {
                format!("/organizations/{organization}")
            };
            let result = api.delete(&path).await?;
            pretty(result)
        }
        "get_github_connection" => {
            let organization = required_string(&arguments, "organization")?;
            let result: Value = api.get(&format!("/organizations/{organization}/github")).await?;
            pretty(result)
        }
        "connect_github" => {
            let organization = required_string(&arguments, "organization")?;
            let token = required_string(&arguments, "token")?;
            let result: Value = api
                .put(
                    &format!("/organizations/{organization}/github"),
                    &json!({ "token": token }),
                )
                .await?;
            pretty(result)
        }
        "disconnect_github" => {
            let organization = required_string(&arguments, "organization")?;
            let result = api.delete(&format!("/organizations/{organization}/github")).await?;
            pretty(result)
        }
        "list_github_repositories" => {
            let organization = required_string(&arguments, "organization")?;
            let result: Value = api
                .get(&format!("/organizations/{organization}/github/repositories"))
                .await?;
            pretty(result)
        }
        "list_github_branches" => {
            let organization = required_string(&arguments, "organization")?;
            let repository = required_string(&arguments, "repository")?;
            let result: Value = api
                .get(&format!(
                    "/organizations/{organization}/github/branches?repository={repository}"
                ))
                .await?;
            pretty(result)
        }
        "detect_github_repository" => {
            let organization = required_string(&arguments, "organization")?;
            let repository = required_string(&arguments, "repository")?;
            let result: Value = api
                .get(&format!(
                    "/organizations/{organization}/github/detection?repository={repository}"
                ))
                .await?;
            pretty(result)
        }
        "preview_forge_import" => {
            let organization = required_string(&arguments, "organization")?;
            let token = required_string(&arguments, "token")?;
            let server = required_string(&arguments, "server")?;
            let result: Value = api
                .post(
                    &format!("/organizations/{organization}/importers/forge/preview"),
                    &json!({ "token": token, "server": server }),
                )
                .await?;
            pretty(result)
        }
        "import_forge_site" => {
            let organization = required_string(&arguments, "organization")?;
            let token = required_string(&arguments, "token")?;
            let server = required_string(&arguments, "server")?;
            let site = arguments
                .get("site")
                .and_then(Value::as_i64)
                .ok_or_else(|| "missing integer `site`".to_string())?;
            let result: Value = api
                .post(
                    &format!("/organizations/{organization}/importers/forge/import"),
                    &json!({ "token": token, "server": server, "site": site }),
                )
                .await?;
            pretty(result)
        }
        "preview_heroku_import" => {
            let organization = required_string(&arguments, "organization")?;
            let token = required_string(&arguments, "token")?;
            let result: Value = api
                .post(
                    &format!("/organizations/{organization}/importers/heroku/preview"),
                    &json!({ "token": token }),
                )
                .await?;
            pretty(result)
        }
        "import_heroku_app" => {
            let organization = required_string(&arguments, "organization")?;
            let token = required_string(&arguments, "token")?;
            let app = required_string(&arguments, "app")?;
            let result: Value = api
                .post(
                    &format!("/organizations/{organization}/importers/heroku/import"),
                    &json!({ "token": token, "app": app }),
                )
                .await?;
            pretty(result)
        }
        "preview_laravel_cloud_import" => {
            let organization = required_string(&arguments, "organization")?;
            let token = required_string(&arguments, "token")?;
            let result: Value = api
                .post(
                    &format!("/organizations/{organization}/importers/laravel-cloud/preview"),
                    &json!({ "token": token }),
                )
                .await?;
            pretty(result)
        }
        "import_laravel_cloud_application" => {
            let organization = required_string(&arguments, "organization")?;
            let token = required_string(&arguments, "token")?;
            let application = required_string(&arguments, "application")?;
            let result: Value = api
                .post(
                    &format!("/organizations/{organization}/importers/laravel-cloud/import"),
                    &json!({ "token": token, "application": application }),
                )
                .await?;
            pretty(result)
        }
        "duplicate_application" => {
            let application = required_string(&arguments, "application")?;
            let name = required_string(&arguments, "name")?;
            let slug = required_string(&arguments, "slug")?;
            let result: Value = api
                .post(
                    &format!("/applications/{application}/duplicate"),
                    &json!({ "name": name, "slug": slug }),
                )
                .await?;
            pretty(result)
        }
        "create_api_token" => {
            let name = required_string(&arguments, "name")?;
            let mut body = json!({ "name": name });
            for field in [
                "scopes",
                "organization",
                "application",
                "user",
                "expires_in_days",
                "actor",
                "budget_requests",
                "require_approval",
            ] {
                if let Some(value) = arguments.get(field) {
                    body[field] = value.clone();
                }
            }
            let result: Value = api.post("/tokens", &body).await?;
            pretty(result)
        }
        "set_resource_preview" => {
            let application = required_string(&arguments, "application")?;
            let kind = required_string(&arguments, "kind")?;
            let name = required_string(&arguments, "name")?;
            let preview = arguments.get("preview").and_then(Value::as_bool).unwrap_or(true);
            let resource: Value = api
                .post(
                    &format!("/applications/{application}/resources/{kind}/{name}/preview"),
                    &json!({ "preview": preview }),
                )
                .await?;
            pretty(resource)
        }
        "delete_api_token" => {
            let token = arguments
                .get("token")
                .and_then(Value::as_i64)
                .ok_or_else(|| "missing integer `token`".to_string())?;
            let result = api.delete(&format!("/tokens/{token}")).await?;
            pretty(result)
        }
        "update_token" => {
            let token = required_i64(&arguments, "token")?;
            let mut body = json!({});
            for field in [
                "name",
                "scopes",
                "budget_requests",
                "require_approval",
                "allowed_clients",
                "allowed_ips",
                "rate_limit_override",
                "expires_in_days",
            ] {
                if let Some(value) = arguments.get(field) {
                    body[field] = value.clone();
                }
            }
            let result: Value = api.patch(&format!("/tokens/{token}"), &body).await?;
            pretty(result)
        }
        "rotate_api_token" => {
            let token = arguments
                .get("token")
                .and_then(Value::as_i64)
                .ok_or_else(|| "missing integer `token`".to_string())?;
            let result: Value = api.post(&format!("/tokens/{token}/rotate"), &json!({})).await?;
            pretty(result)
        }
        "get_maintenance_status" => {
            let result: Value = api.get("/maintenance").await?;
            pretty(result)
        }
        "run_log_sink" => {
            let dry_run = arguments.get("dry_run").and_then(Value::as_bool).unwrap_or(false);
            let result: Value = api
                .post("/maintenance/log-sink", &json!({ "dry_run": dry_run }))
                .await?;
            pretty(result)
        }
        "prune_log_sink" => {
            let dry_run = arguments.get("dry_run").and_then(Value::as_bool).unwrap_or(false);
            let older = arguments.get("older_than_days").and_then(Value::as_u64);
            let result: Value = api
                .post(
                    "/maintenance/log-sink/prune",
                    &json!({ "dry_run": dry_run, "older_than_days": older }),
                )
                .await?;
            pretty(result)
        }
        "prune_build_cache" => {
            let dry_run = arguments.get("dry_run").and_then(Value::as_bool).unwrap_or(false);
            let result: Value = api
                .post("/maintenance/build-cache/prune", &json!({ "dry_run": dry_run }))
                .await?;
            pretty(result)
        }
        "reseal_secrets" => {
            let dry_run = arguments.get("dry_run").and_then(Value::as_bool).unwrap_or(false);
            let result: Value = api
                .post("/maintenance/secrets/reseal", &json!({ "dry_run": dry_run }))
                .await?;
            pretty(result)
        }
        "get_gitlab_connection" => {
            let organization = required_string(&arguments, "organization")?;
            let result: Value = api.get(&format!("/organizations/{organization}/gitlab")).await?;
            pretty(result)
        }
        "connect_gitlab" => {
            let organization = required_string(&arguments, "organization")?;
            let token = required_string(&arguments, "token")?;
            let result: Value = api
                .put(
                    &format!("/organizations/{organization}/gitlab"),
                    &json!({ "token": token }),
                )
                .await?;
            pretty(result)
        }
        "disconnect_gitlab" => {
            let organization = required_string(&arguments, "organization")?;
            let result = api.delete(&format!("/organizations/{organization}/gitlab")).await?;
            pretty(result)
        }
        "list_gitlab_projects" => {
            let organization = required_string(&arguments, "organization")?;
            let result: Value = api
                .get(&format!("/organizations/{organization}/gitlab/projects"))
                .await?;
            pretty(result)
        }
        "list_gitlab_branches" => {
            let organization = required_string(&arguments, "organization")?;
            let project = required_string(&arguments, "project")?;
            let result: Value = api
                .get(&format!(
                    "/organizations/{organization}/gitlab/branches?project={project}"
                ))
                .await?;
            pretty(result)
        }
        "get_bitbucket_connection" => {
            let organization = required_string(&arguments, "organization")?;
            let result: Value = api.get(&format!("/organizations/{organization}/bitbucket")).await?;
            pretty(result)
        }
        "connect_bitbucket" => {
            let organization = required_string(&arguments, "organization")?;
            let token = required_string(&arguments, "token")?;
            let result: Value = api
                .put(
                    &format!("/organizations/{organization}/bitbucket"),
                    &json!({ "token": token }),
                )
                .await?;
            pretty(result)
        }
        "disconnect_bitbucket" => {
            let organization = required_string(&arguments, "organization")?;
            let result = api.delete(&format!("/organizations/{organization}/bitbucket")).await?;
            pretty(result)
        }
        "list_bitbucket_repositories" => {
            let organization = required_string(&arguments, "organization")?;
            let result: Value = api
                .get(&format!("/organizations/{organization}/bitbucket/repositories"))
                .await?;
            pretty(result)
        }
        "list_bitbucket_branches" => {
            let organization = required_string(&arguments, "organization")?;
            let repository = required_string(&arguments, "repository")?;
            let result: Value = api
                .get(&format!(
                    "/organizations/{organization}/bitbucket/branches?repository={repository}"
                ))
                .await?;
            pretty(result)
        }
        "list_applications" => {
            let applications: Value = api.get(&format!("/applications{}", page_suffix(&arguments))).await?;
            pretty(applications)
        }
        "list_environments" => {
            let application = required_string(&arguments, "application")?;
            let environments: Value = api
                .get(&format!(
                    "/applications/{application}/environments{}",
                    page_suffix(&arguments)
                ))
                .await?;
            pretty(environments)
        }
        "list_previews" => {
            let application = required_string(&arguments, "application")?;
            let previews: Value = api
                .get(&format!(
                    "/applications/{application}/previews{}",
                    page_suffix(&arguments)
                ))
                .await?;
            pretty(previews)
        }
        "create_preview" => {
            let application = required_string(&arguments, "application")?;
            let body = json!({
                "pull_request": required_i64(&arguments, "pull_request")?,
                "branch": required_string(&arguments, "branch")?,
                "host": arguments.get("host").cloned().unwrap_or(Value::Null),
                "image": arguments.get("image").cloned().unwrap_or(Value::Null),
                "environment": arguments.get("environment").cloned().unwrap_or(Value::Null),
                "database_branch": arguments.get("database_branch").cloned().unwrap_or(Value::Bool(false)),
                "env": arguments.get("env").cloned().unwrap_or(Value::Null),
            });
            let preview: Value = api
                .post(&format!("/applications/{application}/previews"), &body)
                .await?;
            pretty(preview)
        }
        "delete_preview" => {
            let preview = required_i64(&arguments, "preview")?;
            let result = api.delete(&format!("/previews/{preview}")).await?;
            pretty(result)
        }
        "refresh_preview_database" => {
            let preview = required_i64(&arguments, "preview")?;
            let result: Value = api
                .post(&format!("/previews/{preview}/database/refresh"), &json!({}))
                .await?;
            pretty(result)
        }
        "update_preview" => {
            let preview = required_i64(&arguments, "preview")?;
            let mut body = json!({});
            for field in [
                "branch",
                "host",
                "image",
                "environment",
                "env",
                "replicas",
                "scale_to_zero",
                "sleep_timeout_seconds",
                "min_replicas",
                "max_replicas",
                "target_cpu_percent",
                "autoscaling",
            ] {
                if let Some(value) = arguments.get(field) {
                    body[field] = value.clone();
                }
            }
            let updated: Value = api.patch(&format!("/previews/{preview}"), &body).await?;
            pretty(updated)
        }
        "prune_previews" => {
            let mut body = json!({
                "older_than_days": required_i64(&arguments, "older_than_days")?,
                "dry_run": arguments.get("dry_run").and_then(Value::as_bool).unwrap_or(true),
            });
            if let Some(application) = arguments.get("application") {
                body["application"] = application.clone();
            }
            if let Some(pull_request) = arguments.get("pull_request") {
                body["pull_request"] = pull_request.clone();
            }
            let result: Value = api.post("/previews/prune", &body).await?;
            pretty(result)
        }
        "deploy" => {
            let environment = required_string(&arguments, "environment")?;
            let key = arguments.get("idempotency_key").and_then(Value::as_str);
            let body = json!({
                "image": arguments.get("image").cloned().unwrap_or(Value::Null),
                "commit": arguments.get("commit").cloned().unwrap_or(Value::Null),
            });
            let deployment: Value = api
                .post_with_key(&format!("/environments/{environment}/deploy"), &body, key)
                .await?;
            pretty(deployment)
        }
        "list_deployments" => {
            let environment = required_string(&arguments, "environment")?;
            let deployments: Value = api
                .get(&format!(
                    "/environments/{environment}/deployments{}",
                    page_suffix(&arguments)
                ))
                .await?;
            pretty(deployments)
        }
        "get_deployment" => {
            let deployment = arguments
                .get("deployment")
                .and_then(Value::as_i64)
                .ok_or_else(|| "missing required field: deployment".to_string())?;
            let deployment: Value = api.get(&format!("/deployments/{deployment}")).await?;
            pretty(deployment)
        }
        "get_deployment_logs" => {
            let deployment = required_i64(&arguments, "deployment")?;
            api.get_text(&format!("/deployments/{deployment}/logs")).await?
        }
        "search_deployment_logs" => {
            let deployment = required_i64(&arguments, "deployment")?;
            let query = required_string(&arguments, "query")?;
            let mut path = format!("/deployments/{deployment}/logs/search?q={}", url_encode(query.trim()));
            if let Some(limit) = arguments.get("limit").and_then(Value::as_u64) {
                path.push_str(&format!("&limit={limit}"));
            }
            if let Some(context) = arguments.get("context").and_then(Value::as_u64) {
                path.push_str(&format!("&context={context}"));
            }
            let result: Value = api.get(&path).await?;
            pretty(result)
        }
        "export_deployment_durations" => {
            let environment = required_string(&arguments, "environment")?;
            let days = arguments.get("days").and_then(Value::as_u64).unwrap_or(7);
            api.get_text(&format!(
                "/environments/{environment}/deployments/durations/export?days={days}"
            ))
            .await?
        }
        "deployment_durations" => {
            let environment = required_string(&arguments, "environment")?;
            let days = arguments.get("days").and_then(Value::as_u64).unwrap_or(7);
            let result: Value = api
                .get(&format!(
                    "/environments/{environment}/deployments/durations?days={days}"
                ))
                .await?;
            pretty(result)
        }
        "rollback_environment" => {
            let environment = required_string(&arguments, "environment")?;
            let mut body = json!({});
            if let Some(release) = arguments.get("release") {
                body["release"] = release.clone();
            }
            let result: Value = api
                .post(&format!("/environments/{environment}/rollback"), &body)
                .await?;
            pretty(result)
        }
        "verify_domain" => {
            let domain = required_string(&arguments, "domain")?;
            let result: Value = api.post(&format!("/domains/{domain}/verify"), &json!({})).await?;
            pretty(result)
        }
        "get_domain_certificate" => {
            let domain = required_string(&arguments, "domain")?;
            let result: Value = api.get(&format!("/domains/{domain}/certificate")).await?;
            pretty(result)
        }
        "issue_domain_certificate" => {
            let domain = required_string(&arguments, "domain")?;
            let result: Value = api.post(&format!("/domains/{domain}/certificate"), &json!({})).await?;
            pretty(result)
        }
        "update_application" => {
            let application = required_string(&arguments, "application")?;
            let mut body = json!({});
            for field in [
                "repository",
                "branch",
                "notifications_url",
                "notifications_email",
                "notifications_secret",
                "approval_webhook_url",
                "approval_webhook_secret",
                "organization",
                "root_directory",
                "framework",
                "build_commands",
                "traffic_alert_5xx",
                "wake_alert_ms",
                "preview_database_branch",
                "buildkit_addr",
                "cluster",
                "runtime",
            ] {
                if let Some(value) = arguments.get(field) {
                    body[field] = value.clone();
                }
            }
            let updated: Value = api.patch(&format!("/applications/{application}"), &body).await?;
            pretty(updated)
        }
        "test_route_alert" => {
            let application = required_string(&arguments, "application")?;
            let result: Value = api
                .post(&format!("/applications/{application}/route-alerts/test"), &json!({}))
                .await?;
            pretty(result)
        }
        "list_application_members" => {
            let application = required_string(&arguments, "application")?;
            let members: Value = api.get(&format!("/applications/{application}/members")).await?;
            pretty(members)
        }
        "set_application_member" => {
            let application = required_string(&arguments, "application")?;
            let user = required_string(&arguments, "user")?;
            let role = arguments
                .get("role")
                .and_then(Value::as_str)
                .unwrap_or("developer")
                .to_string();
            let member: Value = api
                .post(
                    &format!("/applications/{application}/members"),
                    &json!({ "user": user, "role": role }),
                )
                .await?;
            pretty(member)
        }
        "remove_application_member" => {
            let application = required_string(&arguments, "application")?;
            let member = arguments
                .get("member")
                .and_then(Value::as_i64)
                .ok_or_else(|| "missing required field: member".to_string())?;
            let result = api
                .delete(&format!("/applications/{application}/members/{member}"))
                .await?;
            pretty(result)
        }
        "list_notification_deliveries" => {
            let application = required_string(&arguments, "application")?;
            let deliveries: Value = api
                .get(&format!(
                    "/applications/{application}/notifications{}",
                    notification_suffix(&arguments)
                ))
                .await?;
            pretty(deliveries)
        }
        "get_application_overview" => {
            let application = required_string(&arguments, "application")?;
            let overview: Value = api.get(&format!("/applications/{application}/overview")).await?;
            pretty(overview)
        }
        "import_application" => {
            let organization_id = required_i64(&arguments, "organization_id")?;
            let manifest = arguments
                .get("manifest")
                .cloned()
                .ok_or_else(|| "missing required field: manifest".to_string())?;
            let dry_run = arguments.get("dry_run").and_then(Value::as_bool).unwrap_or(false);
            let path = if dry_run {
                "/applications/import/preview"
            } else {
                "/applications/import"
            };
            let result: Value = api
                .post(
                    path,
                    &json!({
                        "organization_id": organization_id,
                        "manifest": manifest,
                        "slug": arguments.get("slug").cloned().unwrap_or(Value::Null),
                        "name": arguments.get("name").cloned().unwrap_or(Value::Null),
                        "prefix": arguments.get("prefix").cloned().unwrap_or(Value::Null),
                        "confirm": arguments.get("confirm").and_then(Value::as_bool).unwrap_or(false),
                    }),
                )
                .await?;
            pretty(result)
        }
        "export_application" => {
            let application = required_string(&arguments, "application")?;
            let suffix = if arguments
                .get("include_secrets")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                "?include_secrets=true"
            } else {
                ""
            };
            let manifest: Value = api.get(&format!("/applications/{application}/export{suffix}")).await?;
            pretty(manifest)
        }
        "delete_application" => {
            let application = required_string(&arguments, "application")?;
            let result = api.delete(&format!("/applications/{application}")).await?;
            pretty(result)
        }
        "get_metrics" => api.get_text("/metrics").await?,
        "prune_metric_samples" => {
            let days = arguments.get("older_than_days").and_then(Value::as_u64).unwrap_or(7);
            let dry_run = arguments.get("dry_run").and_then(Value::as_bool).unwrap_or(true);
            let result: Value = api
                .post(
                    "/metrics/prune",
                    &json!({ "older_than_days": days, "dry_run": dry_run }),
                )
                .await?;
            pretty(result)
        }
        "list_route_wakes" => {
            let hours = arguments.get("hours").and_then(Value::as_u64).unwrap_or(24);
            let result: Value = api.get(&format!("/routes/wakes?hours={hours}")).await?;
            pretty(result)
        }
        "export_route_traffic" => {
            let hours = arguments.get("hours").and_then(Value::as_u64).unwrap_or(24);
            let mut path = format!("/routes/traffic/export?hours={hours}");
            if let Some(host) = arguments
                .get("host")
                .and_then(Value::as_str)
                .filter(|host| !host.is_empty())
            {
                path.push_str(&format!("&host={}", url_encode(host)));
            }
            api.get_text(&path).await?
        }
        "clear_all_route_alert_states" => {
            let confirm = arguments.get("confirm").and_then(Value::as_bool).unwrap_or(false);
            let result: Value = api.delete(&format!("/routes/alerts/states?confirm={confirm}")).await?;
            pretty(result)
        }
        "clear_route_alert_state" => {
            let host = required_string(&arguments, "host")?;
            let confirm = arguments.get("confirm").and_then(Value::as_bool).unwrap_or(false);
            let mut path = format!("/routes/alerts/states/{}?confirm={confirm}", url_encode(&host));
            if let Some(kind) = arguments
                .get("kind")
                .and_then(Value::as_str)
                .filter(|kind| !kind.is_empty())
            {
                path.push_str(&format!("&kind={}", url_encode(kind)));
            }
            let result: Value = api.delete(&path).await?;
            pretty(result)
        }
        "list_route_alert_states" => {
            let result: Value = api.get("/routes/alerts/states").await?;
            pretty(result)
        }
        "list_route_alerts" => {
            let limit = arguments.get("limit").and_then(Value::as_u64).unwrap_or(20);
            let result: Value = api.get(&format!("/routes/alerts/history?limit={limit}")).await?;
            pretty(result)
        }
        "send_route_alerts" => {
            let result: Value = api.post("/routes/alerts", &json!({})).await?;
            pretty(result)
        }
        "sample_route_traffic" => {
            let result: Value = api.post("/routes/sample", &json!({})).await?;
            pretty(result)
        }
        "send_environment_health_alerts" => {
            let result: Value = api.post("/health/alerts", &json!({})).await?;
            pretty(result)
        }
        "send_certificate_alerts" => {
            let mut path = String::from("/certificates/alerts");
            if let Some(days) = arguments.get("days").and_then(Value::as_u64) {
                path.push_str(&format!("?days={days}"));
            }
            let result: Value = api.post(&path, &json!({})).await?;
            pretty(result)
        }
        "issue_route_certificate" => {
            let host = required_string(&arguments, "host")?;
            let result: Value = api
                .post(&format!("/routes/{}/issue", url_encode(&host)), &json!({}))
                .await?;
            pretty(result)
        }
        "remove_route_certificate" => {
            let host = required_string(&arguments, "host")?;
            let result: Value = api
                .delete(&format!("/routes/{}/certificate", url_encode(&host)))
                .await?;
            pretty(result)
        }
        "run_scheduled_task" => {
            let task = required_string(&arguments, "task")?;
            let result: Value = api
                .post(
                    &format!("/scheduled-runs/{}/run", url_encode(&task)),
                    &json!({ "confirm": arguments.get("confirm").and_then(Value::as_bool).unwrap_or(false) }),
                )
                .await?;
            pretty(result)
        }
        "preview_retention" => {
            let days = arguments.get("days").and_then(Value::as_u64).unwrap_or(30);
            let result: Value = api
                .get(&format!("/scheduled-runs/retention-preview?days={days}"))
                .await?;
            pretty(result)
        }
        "list_scheduled_runs" => {
            let result: Value = api.get("/scheduled-runs").await?;
            pretty(result)
        }
        "search_resources" => {
            let query = required_string(&arguments, "q")?;
            let result: Value = api.get(&format!("/search?q={}", url_encode(query.trim()))).await?;
            pretty(result)
        }
        "list_routes" => {
            let mut parts = Vec::new();
            for field in ["application", "state", "tls"] {
                if let Some(value) = arguments
                    .get(field)
                    .and_then(Value::as_str)
                    .filter(|value| !value.is_empty())
                {
                    parts.push(format!("{field}={}", url_encode(value)));
                }
            }
            if let Some(page) = arguments.get("page").and_then(Value::as_u64) {
                parts.push(format!("page={page}"));
            }
            if let Some(per_page) = arguments.get("per_page").and_then(Value::as_u64) {
                parts.push(format!("per_page={per_page}"));
            }
            let path = if parts.is_empty() {
                "/routes".to_string()
            } else {
                format!("/routes?{}", parts.join("&"))
            };
            let result: Value = api.get(&path).await?;
            pretty(result)
        }
        "list_clusters" => {
            let payload: Value = api.get("/clusters").await?;
            pretty(payload["data"].clone())
        }
        "create_cluster" => {
            let body = json!({
                "name": required_string(&arguments, "name")?,
                "api_url": required_string(&arguments, "api_url")?,
                "namespace": arguments.get("namespace").and_then(Value::as_str).unwrap_or("default"),
                "gateway_url": arguments.get("gateway_url").and_then(Value::as_str),
                "edge_namespace": arguments.get("edge_namespace").and_then(Value::as_str),
                "kubeconfig": required_string(&arguments, "kubeconfig")?,
            });
            let cluster: Value = api.post("/clusters", &body).await?;
            pretty(cluster)
        }
        "delete_cluster" => {
            let name = required_string(&arguments, "name")?;
            api.delete(&format!("/clusters/{name}")).await?;
            pretty(json!({ "removed": name }))
        }
        "cluster_health" => {
            let name = required_string(&arguments, "name")?;
            let health: Value = api.get(&format!("/clusters/{name}/health")).await?;
            pretty(health)
        }
        "list_queues" => {
            let application = required_string(&arguments, "application")?;
            let queues: Value = api
                .get(&format!(
                    "/applications/{application}/queues{}",
                    page_suffix(&arguments)
                ))
                .await?;
            pretty(queues)
        }
        "create_queue" => {
            let application = required_string(&arguments, "application")?;
            let mut body = json!({
                "name": required_string(&arguments, "name")?,
                "environment": required_string(&arguments, "environment")?,
            });
            for field in [
                "queue_name",
                "max_workers",
                "min_workers",
                "alert_depth",
                "fifo",
                "keep_awake",
                "command",
                "backend",
                "queue_url",
                "region",
                "endpoint",
                "access_key_id",
                "secret_access_key",
            ] {
                if let Some(value) = arguments.get(field) {
                    body[field] = value.clone();
                }
            }
            let key = arguments.get("idempotency_key").and_then(Value::as_str);
            let queue: Value = api
                .post_with_key(&format!("/applications/{application}/queues"), &body, key)
                .await?;
            pretty(queue)
        }
        "get_queue_depth" => {
            let queue = required_string(&arguments, "queue")?;
            let depth: Value = api.get(&format!("/queues/{queue}/depth")).await?;
            pretty(depth)
        }
        "export_queue_history" => {
            let queue = required_string(&arguments, "queue")?;
            let hours = arguments.get("hours").and_then(Value::as_u64).unwrap_or(24);
            api.get_text(&format!("/queues/{queue}/history/export?hours={hours}"))
                .await?
        }
        "export_resource_activity" => {
            let kind = required_string(&arguments, "kind")?;
            let name = required_string(&arguments, "name")?;
            let path = match kind.as_str() {
                "database" => format!("/databases/{name}/activity.csv"),
                "cache" => format!("/caches/{name}/activity.csv"),
                "queue" => format!("/queues/{name}/activity.csv"),
                "bucket" => format!("/buckets/{name}/activity.csv"),
                "environment" => format!("/environments/{name}/activity.csv"),
                "host" => format!("/routes/{name}/activity.csv"),
                _ => return Err("kind must be database, cache, queue, bucket, environment, or host".to_string()),
            };
            api.get_text(&path).await?
        }
        "queue_scale_hint" => {
            let queue = required_string(&arguments, "queue")?;
            let hint: Value = api.get(&format!("/queues/{queue}/scale-hint")).await?;
            pretty(hint)
        }
        "purge_queue" => {
            let queue = required_string(&arguments, "queue")?;
            let confirm = arguments.get("confirm").and_then(Value::as_bool).unwrap_or(false);
            let result: Value = api
                .post(&format!("/queues/{queue}/purge"), &json!({ "confirm": confirm }))
                .await?;
            pretty(result)
        }
        "send_queue_alerts" => {
            let result: Value = api.post("/queues/alerts", &json!({})).await?;
            pretty(result)
        }
        "get_queue_history" => {
            let queue = required_string(&arguments, "queue")?;
            let hours = arguments.get("hours").and_then(Value::as_u64).unwrap_or(24);
            let history: Value = api.get(&format!("/queues/{queue}/history?hours={hours}")).await?;
            pretty(history)
        }
        "list_queue_alert_states" => {
            let result: Value = api.get("/queues/alerts/states").await?;
            pretty(result)
        }
        "clear_queue_alert_state" => {
            let queue = required_string(&arguments, "queue")?;
            let confirm = arguments.get("confirm").and_then(Value::as_bool).unwrap_or(false);
            let result: Value = api
                .delete(&format!(
                    "/queues/alerts/states/{}?confirm={confirm}",
                    url_encode(&queue)
                ))
                .await?;
            pretty(result)
        }
        "clear_all_queue_alert_states" => {
            let confirm = arguments.get("confirm").and_then(Value::as_bool).unwrap_or(false);
            let result: Value = api.delete(&format!("/queues/alerts/states?confirm={confirm}")).await?;
            pretty(result)
        }
        "sample_queue_depths" => {
            let result: Value = api.post("/queues/history/sample", &json!({})).await?;
            pretty(result)
        }
        "get_queue" => {
            let queue = required_string(&arguments, "queue")?;
            let queue: Value = api.get(&format!("/queues/{queue}")).await?;
            pretty(queue)
        }
        "delete_queue" => {
            let queue = required_string(&arguments, "queue")?;
            let result = api.delete(&format!("/queues/{queue}")).await?;
            pretty(result)
        }
        "autoscale_queues" => {
            let dry_run = arguments.get("dry_run").and_then(Value::as_bool).unwrap_or(false);
            let result: Value = api.post("/queues/autoscale", &json!({ "dry_run": dry_run })).await?;
            pretty(result)
        }
        "pause_queue" => {
            let queue = required_string(&arguments, "queue")?;
            let result: Value = api.post(&format!("/queues/{queue}/pause"), &json!({})).await?;
            pretty(result)
        }
        "list_failed_jobs" => {
            let environment = required_string(&arguments, "environment")?;
            let limit = arguments
                .get("limit")
                .and_then(Value::as_i64)
                .unwrap_or(50)
                .clamp(1, 200);
            let result: Value = api
                .get(&format!("/environments/{environment}/failed-jobs?limit={limit}"))
                .await?;
            pretty(result)
        }
        "retry_failed_job" => {
            let environment = required_string(&arguments, "environment")?;
            let job = required_i64(&arguments, "job")?;
            let result: Value = api
                .post(
                    &format!("/environments/{environment}/failed-jobs/{job}/retry"),
                    &json!({}),
                )
                .await?;
            pretty(result)
        }
        "purge_failed_jobs" => {
            let environment = required_string(&arguments, "environment")?;
            let result: Value = api
                .post(
                    &format!("/environments/{environment}/failed-jobs/purge"),
                    &json!({
                        "limit": arguments.get("limit").and_then(Value::as_i64).unwrap_or(50),
                        "confirm": arguments.get("confirm").and_then(Value::as_bool).unwrap_or(false),
                    }),
                )
                .await?;
            pretty(result)
        }
        "retry_all_failed_jobs" => {
            let environment = required_string(&arguments, "environment")?;
            let result: Value = api
                .post(
                    &format!("/environments/{environment}/failed-jobs/retry-all"),
                    &json!({
                        "limit": arguments.get("limit").and_then(Value::as_i64).unwrap_or(50),
                        "confirm": arguments.get("confirm").and_then(Value::as_bool).unwrap_or(false),
                    }),
                )
                .await?;
            pretty(result)
        }
        "forget_failed_job" => {
            let environment = required_string(&arguments, "environment")?;
            let job = required_i64(&arguments, "job")?;
            let result: Value = api
                .post(
                    &format!("/environments/{environment}/failed-jobs/{job}/forget"),
                    &json!({ "confirm": arguments.get("confirm").and_then(Value::as_bool).unwrap_or(false) }),
                )
                .await?;
            pretty(result)
        }
        "resume_queue" => {
            let queue = required_string(&arguments, "queue")?;
            let result: Value = api.post(&format!("/queues/{queue}/resume"), &json!({})).await?;
            pretty(result)
        }
        "update_queue" => {
            let queue = required_string(&arguments, "queue")?;
            let mut body = json!({});
            for field in ["queue_name", "max_workers", "fifo", "keep_awake", "command"] {
                if let Some(value) = arguments.get(field) {
                    body[field] = value.clone();
                }
            }
            let updated: Value = api.patch(&format!("/queues/{queue}"), &body).await?;
            pretty(updated)
        }
        "prune_audit_logs" => {
            let body = json!({
                "older_than_days": required_i64(&arguments, "older_than_days")?,
                "dry_run": arguments.get("dry_run").and_then(Value::as_bool).unwrap_or(true),
            });
            let result: Value = api.post("/audit-logs/prune", &body).await?;
            pretty(result)
        }
        "audit_checkpoint" => {
            let report: Value = api.post("/audit-logs/checkpoint", &json!({})).await?;
            pretty(report)
        }
        "audit_verify" => {
            let report: Value = api.get("/audit-logs/verify").await?;
            pretty(report)
        }
        "list_audit_logs" => {
            let limit = arguments.get("limit").and_then(Value::as_i64).unwrap_or(50);
            let mut path = format!("/audit-logs?limit={limit}");
            for field in [
                "action",
                "subject_type",
                "subject_id",
                "actor",
                "ip",
                "user_agent",
                "client",
            ] {
                if let Some(value) = arguments.get(field).and_then(Value::as_str) {
                    path.push_str(&format!("&{field}={}", url_encode(value)));
                }
            }
            if let Some(before_id) = arguments.get("before_id").and_then(Value::as_i64) {
                path.push_str(&format!("&before_id={before_id}"));
            }
            if let Some(days) = arguments.get("days").and_then(Value::as_i64) {
                path.push_str(&format!("&days={days}"));
            }
            let events: Value = api.get(&path).await?;
            pretty(events)
        }
        "cancel_deployment" => {
            let deployment = arguments
                .get("deployment")
                .and_then(Value::as_i64)
                .ok_or_else(|| "missing required field: deployment".to_string())?;
            let cancelled: Value = api
                .post(&format!("/deployments/{deployment}/cancel"), &json!({}))
                .await?;
            pretty(cancelled)
        }
        "retry_deployment" => {
            let deployment = required_i64(&arguments, "deployment")?;
            let retried: Value = api
                .post(&format!("/deployments/{deployment}/retry"), &json!({}))
                .await?;
            pretty(retried)
        }
        "list_releases" => {
            let environment = required_string(&arguments, "environment")?;
            let releases: Value = api.get(&format!("/environments/{environment}/releases")).await?;
            pretty(releases)
        }
        "clone_environment" => {
            let environment = required_string(&arguments, "environment")?;
            let mut body = json!({
                "name": required_string(&arguments, "name")?,
                "slug": required_string(&arguments, "slug")?,
            });
            if let Some(host) = arguments.get("host") {
                body["host"] = host.clone();
            }
            if let Some(copy_secrets) = arguments.get("copy_secrets") {
                body["copy_secrets"] = copy_secrets.clone();
            }
            let cloned: Value = api.post(&format!("/environments/{environment}/clone"), &body).await?;
            pretty(cloned)
        }
        "list_resource_grants" => {
            let kind = required_string(&arguments, "kind")?;
            let name = required_string(&arguments, "name")?;
            let grants: Value = api.get(&format!("/resources/{kind}/{name}/grants")).await?;
            pretty(grants)
        }
        "set_resource_grant" => {
            let kind = required_string(&arguments, "kind")?;
            let name = required_string(&arguments, "name")?;
            let user = required_string(&arguments, "user")?;
            let role = arguments
                .get("role")
                .and_then(Value::as_str)
                .unwrap_or("developer")
                .to_string();
            let grant: Value = api
                .post(
                    &format!("/resources/{kind}/{name}/grants"),
                    &json!({ "user": user, "role": role }),
                )
                .await?;
            pretty(grant)
        }
        "remove_resource_grant" => {
            let kind = required_string(&arguments, "kind")?;
            let name = required_string(&arguments, "name")?;
            let grant = arguments
                .get("grant")
                .and_then(Value::as_i64)
                .ok_or_else(|| "missing required field: grant".to_string())?;
            let result = api.delete(&format!("/resources/{kind}/{name}/grants/{grant}")).await?;
            pretty(result)
        }
        "export_usage" => {
            let days = arguments.get("days").and_then(Value::as_u64).unwrap_or(7);
            let mut path = format!("/usage/export?days={days}");
            if let Some(organization) = arguments.get("organization").and_then(Value::as_str) {
                path.push_str(&format!("&organization={organization}"));
            }
            api.get_text(&path).await?
        }
        "get_usage" => {
            let days = arguments.get("days").and_then(Value::as_u64).unwrap_or(7);
            let mut path = format!("/usage?days={days}");
            if let Some(organization) = arguments.get("organization").and_then(Value::as_str) {
                path.push_str(&format!("&organization={organization}"));
            }
            if let Some(application) = arguments.get("application").and_then(Value::as_str) {
                path.push_str(&format!("&application={application}"));
            }
            if let Some(environment) = arguments.get("environment").and_then(Value::as_str) {
                path.push_str(&format!("&environment={environment}"));
            }
            if let Some(actor) = arguments.get("actor").and_then(Value::as_str) {
                path.push_str(&format!("&actor={actor}"));
            }
            let report: Value = api.get(&path).await?;
            pretty(report)
        }
        "get_api_usage" => {
            let days = arguments.get("days").and_then(Value::as_u64).unwrap_or(30);
            let mut path = format!("/usage/api?days={days}");
            if let Some(organization) = arguments.get("organization").and_then(Value::as_str) {
                path.push_str(&format!("&organization={organization}"));
            }
            if let Some(application) = arguments.get("application").and_then(Value::as_str) {
                path.push_str(&format!("&application={application}"));
            }
            if let Some(environment) = arguments.get("environment").and_then(Value::as_str) {
                path.push_str(&format!("&environment={environment}"));
            }
            if let Some(actor) = arguments.get("actor").and_then(Value::as_str) {
                path.push_str(&format!("&actor={actor}"));
            }
            let report: Value = api.get(&path).await?;
            pretty(report)
        }
        "get_environment_usage" => {
            let days = arguments.get("days").and_then(Value::as_u64).unwrap_or(30);
            let mut path = format!("/usage/environments?days={days}");
            if let Some(organization) = arguments.get("organization").and_then(Value::as_str) {
                path.push_str(&format!("&organization={}", urlencode(organization)));
            }
            if let Some(application) = arguments.get("application").and_then(Value::as_str) {
                path.push_str(&format!("&application={}", urlencode(application)));
            }
            if let Some(environment) = arguments.get("environment").and_then(Value::as_str) {
                path.push_str(&format!("&environment={}", urlencode(environment)));
            }
            let report: Value = api.get(&path).await?;
            pretty(report)
        }
        "get_api_usage_series" => {
            let days = arguments.get("days").and_then(Value::as_u64).unwrap_or(30);
            let mut path = format!("/usage/api/series?days={days}");
            if let Some(organization) = arguments.get("organization").and_then(Value::as_str) {
                path.push_str(&format!("&organization={}", urlencode(organization)));
            }
            if let Some(token) = arguments.get("token").and_then(Value::as_i64) {
                path.push_str(&format!("&token={token}"));
            }
            if let Some(client) = arguments.get("client").and_then(Value::as_str) {
                path.push_str(&format!("&client={}", urlencode(client)));
            }
            if let Some(application) = arguments.get("application").and_then(Value::as_str) {
                path.push_str(&format!("&application={}", urlencode(application)));
            }
            if let Some(environment) = arguments.get("environment").and_then(Value::as_str) {
                path.push_str(&format!("&environment={}", urlencode(environment)));
            }
            if let Some(actor) = arguments.get("actor").and_then(Value::as_str) {
                path.push_str(&format!("&actor={}", urlencode(actor)));
            }
            let points: Value = api.get(&path).await?;
            pretty(points)
        }
        "get_api_usage_spikes" => {
            let mut path = "/usage/api/spikes".to_string();
            let mut query = Vec::new();
            if let Some(organization) = arguments.get("organization").and_then(Value::as_str) {
                query.push(format!("organization={organization}"));
            }
            if let Some(application) = arguments.get("application").and_then(Value::as_str) {
                query.push(format!("application={}", urlencode(application)));
            }
            if let Some(environment) = arguments.get("environment").and_then(Value::as_str) {
                query.push(format!("environment={}", urlencode(environment)));
            }
            if let Some(actor) = arguments.get("actor").and_then(Value::as_str) {
                query.push(format!("actor={}", urlencode(actor)));
            }
            if !query.is_empty() {
                path.push('?');
                path.push_str(&query.join("&"));
            }
            let spikes: Value = api.get(&path).await?;
            pretty(spikes)
        }
        "get_environment_metrics" => {
            let environment = required_string(&arguments, "environment")?;
            let metrics: Value = api.get(&format!("/environments/{environment}/metrics")).await?;
            pretty(metrics)
        }
        "list_environment_pods" => {
            let environment = required_string(&arguments, "environment")?;
            let pods: Value = api.get(&format!("/environments/{environment}/pods")).await?;
            pretty(pods)
        }
        "list_env_vars" => {
            let environment = required_string(&arguments, "environment")?;
            let query = if arguments.get("reveal").and_then(Value::as_bool).unwrap_or(false) {
                "?reveal=true"
            } else {
                ""
            };
            let variables: Value = api
                .get(&format!("/environments/{environment}/variables{query}"))
                .await?;
            pretty(variables)
        }
        "diff_env_vars" => {
            let environment = required_string(&arguments, "environment")?;
            let with = required_string(&arguments, "with")?;
            let result: Value = api
                .get(&format!(
                    "/environments/{environment}/variables/diff?with={}",
                    url_encode(&with)
                ))
                .await?;
            pretty(result)
        }
        "set_env_var" => {
            let environment = required_string(&arguments, "environment")?;
            let mut variables = serde_json::Map::new();
            variables.insert(
                required_string(&arguments, "key")?,
                Value::String(required_string(&arguments, "value")?),
            );
            let body = json!({ "variables": variables });
            let variables: Value = api
                .put(&format!("/environments/{environment}/variables"), &body)
                .await?;
            pretty(variables)
        }
        "unset_env_var" => {
            let environment = required_string(&arguments, "environment")?;
            let key = required_string(&arguments, "key")?;
            let result = api
                .delete(&format!("/environments/{environment}/variables/{key}"))
                .await?;
            pretty(result)
        }
        "list_org_secrets" => {
            let organization = required_string(&arguments, "organization")?;
            let result: Value = api.get(&format!("/organizations/{organization}/secrets")).await?;
            pretty(result)
        }
        "set_org_secret" => {
            let organization = required_string(&arguments, "organization")?;
            let key = required_string(&arguments, "key")?;
            let value = required_string(&arguments, "value")?;
            let mut secrets = serde_json::Map::new();
            secrets.insert(key, Value::String(value));
            let result: Value = api
                .put(
                    &format!("/organizations/{organization}/secrets"),
                    &json!({ "secrets": secrets }),
                )
                .await?;
            pretty(result)
        }
        "unset_org_secret" => {
            let organization = required_string(&arguments, "organization")?;
            let key = required_string(&arguments, "key")?;
            let result: Value = api
                .delete(&format!("/organizations/{organization}/secrets/{key}"))
                .await?;
            pretty(result)
        }
        "promote_environment_secrets" => {
            let environment = required_string(&arguments, "environment")?;
            let result: Value = api
                .post(&format!("/environments/{environment}/secrets/promote"), &json!({}))
                .await?;
            pretty(result)
        }
        "environment_doctor" => {
            let environment = required_string(&arguments, "environment")?;
            let result: Value = api.get(&format!("/environments/{environment}/doctor")).await?;
            pretty(result)
        }
        "purge_environment_cache" => {
            let environment = required_string(&arguments, "environment")?;
            let query = match (
                arguments.get("tag").and_then(Value::as_str),
                arguments.get("path").and_then(Value::as_str),
            ) {
                (Some(tag), _) if !tag.is_empty() => format!("?tag={}", url_encode(tag)),
                (None, Some(path)) if !path.is_empty() => format!("?path={}", url_encode(path)),
                _ => String::new(),
            };
            let result: Value = api
                .post(&format!("/environments/{environment}/purge-cache{query}"), &json!({}))
                .await?;
            pretty(result)
        }
        "get_deploy_hook" => {
            let environment = required_string(&arguments, "environment")?;
            let result: Value = api.get(&format!("/environments/{environment}/deploy-hook")).await?;
            pretty(result)
        }
        "rotate_deploy_hook" => {
            let environment = required_string(&arguments, "environment")?;
            let result: Value = api
                .post(&format!("/environments/{environment}/deploy-hook"), &json!({}))
                .await?;
            pretty(result)
        }
        "revoke_deploy_hook" => {
            let environment = required_string(&arguments, "environment")?;
            let result = api.delete(&format!("/environments/{environment}/deploy-hook")).await?;
            pretty(result)
        }
        "prune_reverbs" => {
            let result: Value = api.post("/reverbs/prune", &json!({})).await?;
            pretty(result)
        }
        "get_reverb" => {
            let environment = required_string(&arguments, "environment")?;
            let result: Value = api.get(&format!("/environments/{environment}/reverb")).await?;
            pretty(result)
        }
        "enable_reverb" => {
            let environment = required_string(&arguments, "environment")?;
            let mut body = json!({});
            if let Some(host) = arguments.get("host").and_then(Value::as_str) {
                body["host"] = json!(host);
            }
            if let Some(replicas) = arguments.get("replicas").and_then(Value::as_i64) {
                body["replicas"] = json!(replicas);
            }
            if let Some(origins) = arguments.get("allowed_origins").and_then(Value::as_str) {
                body["allowed_origins"] = json!(origins);
            }
            let result: Value = api.post(&format!("/environments/{environment}/reverb"), &body).await?;
            pretty(result)
        }
        "disable_reverb" => {
            let environment = required_string(&arguments, "environment")?;
            let result = api.delete(&format!("/environments/{environment}/reverb")).await?;
            pretty(result)
        }
        "protect_environment" => {
            let environment = required_string(&arguments, "environment")?;
            let username = required_string(&arguments, "username")?;
            let password = required_string(&arguments, "password")?;
            let result: Value = api
                .post(
                    &format!("/environments/{environment}/protection"),
                    &json!({ "username": username, "password": password }),
                )
                .await?;
            pretty(result)
        }
        "unprotect_environment" => {
            let environment = required_string(&arguments, "environment")?;
            let result = api.delete(&format!("/environments/{environment}/protection")).await?;
            pretty(result)
        }
        "set_environment_registry" => {
            let environment = required_string(&arguments, "environment")?;
            let server = required_string(&arguments, "server")?;
            let username = required_string(&arguments, "username")?;
            let password = required_string(&arguments, "password")?;
            let result: Value = api
                .put(
                    &format!("/environments/{environment}/registry"),
                    &json!({ "server": server, "username": username, "password": password }),
                )
                .await?;
            pretty(result)
        }
        "set_environment_registry_ecr" => {
            let environment = required_string(&arguments, "environment")?;
            let region = required_string(&arguments, "region")?;
            let server = required_string(&arguments, "server")?;
            let access_key_id = required_string(&arguments, "access_key_id")?;
            let secret_access_key = required_string(&arguments, "secret_access_key")?;
            let result: Value = api
                .put(
                    &format!("/environments/{environment}/registry/ecr"),
                    &json!({
                        "region": region,
                        "server": server,
                        "access_key_id": access_key_id,
                        "secret_access_key": secret_access_key,
                        "session_token": arguments.get("session_token").cloned().unwrap_or(Value::Null),
                    }),
                )
                .await?;
            pretty(result)
        }
        "clear_environment_registry" => {
            let environment = required_string(&arguments, "environment")?;
            let result = api.delete(&format!("/environments/{environment}/registry")).await?;
            pretty(result)
        }
        "prune_registry" => {
            let body = json!({
                "application": arguments.get("application").cloned().unwrap_or(Value::Null),
                "keep": arguments.get("keep").cloned().unwrap_or(Value::Null),
                "dry_run": !arguments.get("apply").and_then(Value::as_bool).unwrap_or(false),
            });
            let result: Value = api.post("/registry/prune", &body).await?;
            pretty(result)
        }
        "list_environment_members" => {
            let environment = required_string(&arguments, "environment")?;
            let members: Value = api.get(&format!("/environments/{environment}/members")).await?;
            pretty(members)
        }
        "set_environment_member" => {
            let environment = required_string(&arguments, "environment")?;
            let user = required_string(&arguments, "user")?;
            let role = arguments
                .get("role")
                .and_then(Value::as_str)
                .unwrap_or("developer")
                .to_string();
            let member: Value = api
                .post(
                    &format!("/environments/{environment}/members"),
                    &json!({ "user": user, "role": role }),
                )
                .await?;
            pretty(member)
        }
        "remove_environment_member" => {
            let environment = required_string(&arguments, "environment")?;
            let member = arguments
                .get("member")
                .and_then(Value::as_i64)
                .ok_or_else(|| "missing required field: member".to_string())?;
            let result = api
                .delete(&format!("/environments/{environment}/members/{member}"))
                .await?;
            pretty(result)
        }
        "list_environment_events" => {
            let environment = required_string(&arguments, "environment")?;
            let limit = arguments.get("limit").and_then(Value::as_u64).unwrap_or(100);
            let events: Value = api
                .get(&format!("/environments/{environment}/events?limit={limit}"))
                .await?;
            pretty(events)
        }
        "get_environment_status" => {
            let environment = required_string(&arguments, "environment")?;
            let status: Value = api.get(&format!("/environments/{environment}/status")).await?;
            pretty(status)
        }
        "get_environment_health" => {
            let environment = required_string(&arguments, "environment")?;
            let hours = arguments.get("hours").and_then(Value::as_u64).unwrap_or(24);
            let health: Value = api
                .get(&format!("/environments/{environment}/health-history?hours={hours}"))
                .await?;
            pretty(health)
        }
        "sample_environment_health" => {
            let result: Value = api.post("/environments/health/sample", &json!({})).await?;
            pretty(result)
        }
        "run_scheduler" => {
            let environment = required_string(&arguments, "environment")?;
            let result: Value = api
                .post(&format!("/environments/{environment}/scheduler/run"), &json!({}))
                .await?;
            pretty(result)
        }
        "lock_environment" => {
            let environment = required_string(&arguments, "environment")?;
            let result: Value = api
                .post(&format!("/environments/{environment}/lock"), &json!({}))
                .await?;
            pretty(result)
        }
        "unlock_environment" => {
            let environment = required_string(&arguments, "environment")?;
            let result: Value = api
                .post(&format!("/environments/{environment}/unlock"), &json!({}))
                .await?;
            pretty(result)
        }
        "pause_environment" => {
            let environment = required_string(&arguments, "environment")?;
            let result: Value = api
                .post(&format!("/environments/{environment}/pause"), &json!({}))
                .await?;
            pretty(result)
        }
        "resume_environment" => {
            let environment = required_string(&arguments, "environment")?;
            let result: Value = api
                .post(&format!("/environments/{environment}/resume"), &json!({}))
                .await?;
            pretty(result)
        }
        "get_maintenance" => {
            let environment = required_string(&arguments, "environment")?;
            let status: Value = api.get(&format!("/environments/{environment}/maintenance")).await?;
            pretty(status)
        }
        "enable_maintenance" => {
            let environment = required_string(&arguments, "environment")?;
            let message = arguments.get("message").and_then(Value::as_str);
            let result: Value = api
                .post(
                    &format!("/environments/{environment}/maintenance"),
                    &json!({ "message": message }),
                )
                .await?;
            pretty(result)
        }
        "disable_maintenance" => {
            let environment = required_string(&arguments, "environment")?;
            let result = api.delete(&format!("/environments/{environment}/maintenance")).await?;
            pretty(result)
        }
        "list_approvals" => {
            let mut path = "/approvals".to_string();
            let mut query = Vec::new();
            for field in ["status", "subject", "kind", "application"] {
                if let Some(value) = arguments.get(field).and_then(Value::as_str) {
                    query.push(format!("{field}={}", urlencode(value)));
                }
            }
            for field in ["limit", "offset"] {
                if let Some(value) = arguments.get(field).and_then(Value::as_i64) {
                    query.push(format!("{field}={value}"));
                }
            }
            if !query.is_empty() {
                path.push('?');
                path.push_str(&query.join("&"));
            }
            let approvals: Value = api.get(&path).await?;
            pretty(approvals)
        }
        "get_approval" => {
            let approval = required_i64(&arguments, "approval")?;
            let result: Value = api.get(&format!("/approvals/{approval}")).await?;
            pretty(result)
        }
        "decide_approval" => {
            let approval = required_i64(&arguments, "approval")?;
            let decision = required_string(&arguments, "decision")?;
            let note = arguments.get("note").and_then(Value::as_str).map(str::to_string);
            let detail: Value = api.get(&format!("/approvals/{approval}")).await?;
            let deployment = detail
                .get("approval")
                .and_then(|approval| approval.get("deployment_id"))
                .and_then(Value::as_i64);
            let kind = detail
                .get("approval")
                .and_then(|approval| approval.get("kind"))
                .and_then(Value::as_str)
                .unwrap_or("deployment");
            let result: Value = match decision.as_str() {
                "approve" | "reject" => {
                    let action = if decision == "approve" { "approve" } else { "reject" };
                    match (kind, deployment) {
                        ("deployment", Some(deployment)) => {
                            api.post(&format!("/deployments/{deployment}/{action}"), &json!({}))
                                .await?
                        }
                        _ => api.post(&format!("/approvals/{approval}/{action}"), &json!({})).await?,
                    }
                }
                "amend" | "ask" => {
                    let note = note.ok_or_else(|| format!("`{decision}` needs a note"))?;
                    api.post(&format!("/approvals/{approval}/{decision}"), &json!({ "note": note }))
                        .await?
                }
                other => return Err(format!("unknown decision `{other}`")),
            };
            pretty(result)
        }
        "approve_deployment" => {
            let deployment = required_i64(&arguments, "deployment")?;
            let result: Value = api
                .post(&format!("/deployments/{deployment}/approve"), &json!({}))
                .await?;
            pretty(result)
        }
        "bulk_decide_approvals" => {
            let ids = arguments
                .get("ids")
                .and_then(Value::as_array)
                .ok_or_else(|| "missing required field: ids".to_string())?
                .iter()
                .filter_map(Value::as_i64)
                .collect::<Vec<_>>();
            let decision = required_string(&arguments, "decision")?;
            let result: Value = api
                .post(
                    "/approvals/bulk",
                    &json!({
                        "ids": ids,
                        "decision": decision,
                        "note": arguments.get("note").cloned().unwrap_or(Value::Null),
                    }),
                )
                .await?;
            pretty(result)
        }
        "reject_deployment" => {
            let deployment = required_i64(&arguments, "deployment")?;
            let result: Value = api
                .post(&format!("/deployments/{deployment}/reject"), &json!({}))
                .await?;
            pretty(result)
        }
        "get_canary" => {
            let environment = required_string(&arguments, "environment")?;
            let status: Value = api.get(&format!("/environments/{environment}/canary")).await?;
            pretty(status)
        }
        "start_canary" => {
            let environment = required_string(&arguments, "environment")?;
            let image = required_string(&arguments, "image")?;
            let replicas = arguments.get("replicas").and_then(Value::as_u64).unwrap_or(1);
            let weight = arguments.get("weight").and_then(Value::as_u64).unwrap_or(0);
            let result: Value = api
                .post(
                    &format!("/environments/{environment}/canary"),
                    &json!({ "image": image, "replicas": replicas, "weight": weight }),
                )
                .await?;
            pretty(result)
        }
        "promote_canary" => {
            let environment = required_string(&arguments, "environment")?;
            let result: Value = api
                .post(&format!("/environments/{environment}/canary/promote"), &json!({}))
                .await?;
            pretty(result)
        }
        "abort_canary" => {
            let environment = required_string(&arguments, "environment")?;
            let result = api.delete(&format!("/environments/{environment}/canary")).await?;
            pretty(result)
        }
        "run_command" => {
            let environment = required_string(&arguments, "environment")?;
            let command = required_string(&arguments, "command")?;
            let result: Value = api
                .post(
                    &format!("/environments/{environment}/commands"),
                    &json!({ "command": command }),
                )
                .await?;
            pretty(result)
        }
        "list_commands" => {
            let environment = required_string(&arguments, "environment")?;
            let commands: Value = api.get(&format!("/environments/{environment}/commands")).await?;
            pretty(commands)
        }
        "command_logs" => {
            let environment = required_string(&arguments, "environment")?;
            let name = required_string(&arguments, "name")?;
            api.get_text(&format!("/environments/{environment}/commands/{name}/logs"))
                .await?
        }
        "delete_command" => {
            let environment = required_string(&arguments, "environment")?;
            let name = required_string(&arguments, "name")?;
            let result = api
                .delete(&format!("/environments/{environment}/commands/{name}"))
                .await?;
            pretty(result)
        }
        "list_env_secrets" => {
            let environment = required_string(&arguments, "environment")?;
            let keys: Value = api.get(&format!("/environments/{environment}/secrets")).await?;
            pretty(keys)
        }
        "set_env_secret" => {
            let environment = required_string(&arguments, "environment")?;
            let mut secrets = serde_json::Map::new();
            secrets.insert(
                required_string(&arguments, "key")?,
                Value::String(required_string(&arguments, "value")?),
            );
            let body = json!({ "secrets": secrets });
            let keys: Value = api.put(&format!("/environments/{environment}/secrets"), &body).await?;
            pretty(keys)
        }
        "unset_env_secret" => {
            let environment = required_string(&arguments, "environment")?;
            let key = required_string(&arguments, "key")?;
            let result = api
                .delete(&format!("/environments/{environment}/secrets/{key}"))
                .await?;
            pretty(result)
        }
        "logs" => {
            let environment = required_string(&arguments, "environment")?;
            let tail = arguments.get("tail").and_then(Value::as_i64).unwrap_or(200);
            let container = arguments.get("container").and_then(Value::as_str).unwrap_or("app");
            let mut path = format!("/environments/{environment}/logs?tail={tail}&container={container}");
            if let Some(grep) = arguments.get("grep").and_then(Value::as_str) {
                path.push_str(&format!("&grep={}", urlencode(grep)));
            }
            if let Some(seconds) = arguments.get("since_seconds").and_then(Value::as_i64) {
                path.push_str(&format!("&since_seconds={seconds}"));
            }
            api.get_text(&path).await?
        }
        "archive_logs" => {
            let environment = required_string(&arguments, "environment")?;
            let result: Value = api
                .post(&format!("/environments/{environment}/logs/archive"), &json!({}))
                .await?;
            pretty(result)
        }
        "list_log_archives" => {
            let environment = required_string(&arguments, "environment")?;
            let limit = arguments.get("limit").and_then(Value::as_i64).unwrap_or(20);
            let result: Value = api
                .get(&format!("/environments/{environment}/logs/archive?limit={limit}"))
                .await?;
            pretty(result)
        }
        "export_log_archives" => {
            let environment = required_string(&arguments, "environment")?;
            let limit = arguments.get("limit").and_then(Value::as_i64).unwrap_or(200);
            api.get_text(&format!(
                "/environments/{environment}/logs/archive/export?limit={limit}"
            ))
            .await?
        }
        "search_log_archives" => {
            let environment = required_string(&arguments, "environment")?;
            let query = required_string(&arguments, "query")?;
            let limit = arguments.get("limit").and_then(Value::as_i64).unwrap_or(20);
            let result: Value = api
                .get(&format!(
                    "/environments/{environment}/logs/archive/search?q={}&limit={limit}",
                    urlencode(&query)
                ))
                .await?;
            pretty(result)
        }
        "get_log_archive" => {
            let environment = required_string(&arguments, "environment")?;
            let archive = required_i64(&arguments, "archive")?;
            let result: Value = api
                .get(&format!("/environments/{environment}/logs/archive/{archive}"))
                .await?;
            pretty(result)
        }
        "prune_log_archives" => {
            let environment = required_string(&arguments, "environment")?;
            let days = arguments.get("older_than_days").and_then(Value::as_i64).unwrap_or(7);
            let result: Value = api
                .delete(&format!(
                    "/environments/{environment}/logs/archive?older_than_days={days}"
                ))
                .await?;
            pretty(result)
        }
        "update_environment" => {
            let environment = required_string(&arguments, "environment")?;
            let mut body = json!({});

            for field in [
                "branch",
                "image",
                "require_image_digest",
                "host",
                "replicas",
                "scale_to_zero",
                "sleep_timeout_seconds",
                "min_replicas",
                "max_replicas",
                "target_cpu_percent",
                "autoscaling",
                "resources",
                "scheduler",
                "scheduler_command",
                "deploy_command",
                "post_deploy_command",
                "require_approval",
                "security_headers",
                "allowed_cidrs",
                "rate_limit_per_second",
                "rate_limit_burst",
                "force_https",
                "awake_start_utc",
                "awake_end_utc",
                "scheduled_replicas",
                "schedule_start_utc",
                "schedule_end_utc",
                "health_path",
                "health_initial_delay_seconds",
                "health_period_seconds",
                "cpu_request",
                "cpu_limit",
                "memory_request",
                "memory_limit",
                "env",
                "secrets",
            ] {
                if let Some(value) = arguments.get(field) {
                    body[field] = value.clone();
                }
            }

            let updated: Value = api.patch(&format!("/environments/{environment}"), &body).await?;
            pretty(updated)
        }
        "list_databases" => {
            let application = required_string(&arguments, "application")?;
            let databases: Value = api
                .get(&format!(
                    "/applications/{application}/databases{}",
                    page_suffix(&arguments)
                ))
                .await?;
            pretty(databases)
        }
        "create_database" => {
            let application = required_string(&arguments, "application")?;
            let mut body = json!({ "name": required_string(&arguments, "name")? });
            for field in [
                "engine",
                "version",
                "storage_gb",
                "extensions",
                "backup_schedule",
                "sleep_after_seconds",
                "pool_size",
                "read_replicas",
                "external",
                "url",
                "provider",
            ] {
                if let Some(value) = arguments.get(field) {
                    body[field] = value.clone();
                }
            }
            let key = arguments.get("idempotency_key").and_then(Value::as_str);
            let database: Value = api
                .post_with_key(&format!("/applications/{application}/databases"), &body, key)
                .await?;
            pretty(database)
        }
        "get_database" => {
            let database = required_string(&arguments, "database")?;
            let database: Value = api.get(&format!("/databases/{database}")).await?;
            pretty(database)
        }
        "delete_database" => {
            let database = required_string(&arguments, "database")?;
            let result = api.delete(&format!("/databases/{database}")).await?;
            pretty(result)
        }
        "restart_database" => {
            let database = required_string(&arguments, "database")?;
            let result: Value = api.post(&format!("/databases/{database}/restart"), &json!({})).await?;
            pretty(result)
        }
        "promote_database_replica" => {
            let database = required_string(&arguments, "database")?;
            let result: Value = api
                .post(
                    &format!("/databases/{database}/promote-replica"),
                    &json!({
                        "replica": required_i64(&arguments, "replica")?,
                        "confirm": arguments.get("confirm").and_then(Value::as_bool).unwrap_or(false),
                    }),
                )
                .await?;
            pretty(result)
        }
        "pause_database" => {
            let database = required_string(&arguments, "database")?;
            let result: Value = api.post(&format!("/databases/{database}/pause"), &json!({})).await?;
            pretty(result)
        }
        "resume_database" => {
            let database = required_string(&arguments, "database")?;
            let result: Value = api.post(&format!("/databases/{database}/resume"), &json!({})).await?;
            pretty(result)
        }
        "update_database" => {
            let database = required_string(&arguments, "database")?;
            let mut body = json!({});
            for field in [
                "storage_gb",
                "extensions",
                "retention",
                "backup_schedule",
                "sleep_after_seconds",
                "pool_size",
                "read_replicas",
            ] {
                if let Some(value) = arguments.get(field) {
                    body[field] = value.clone();
                }
            }
            let updated: Value = api.patch(&format!("/databases/{database}"), &body).await?;
            pretty(updated)
        }
        "list_database_users" => {
            let database = required_string(&arguments, "database")?;
            let users: Value = api.get(&format!("/databases/{database}/users")).await?;
            pretty(users)
        }
        "create_database_user" => {
            let database = required_string(&arguments, "database")?;
            let name = required_string(&arguments, "name")?;
            let privileges = arguments
                .get("privileges")
                .and_then(Value::as_str)
                .unwrap_or("read-only");
            let user: Value = api
                .post(
                    &format!("/databases/{database}/users"),
                    &json!({ "name": name, "privileges": privileges }),
                )
                .await?;
            pretty(user)
        }
        "rotate_database_user" => {
            let database = required_string(&arguments, "database")?;
            let user = required_string(&arguments, "user")?;
            let result: Value = api
                .post(
                    &format!(
                        "/databases/{}/users/{}/rotate",
                        url_encode(&database),
                        url_encode(&user)
                    ),
                    &json!({}),
                )
                .await?;
            pretty(result)
        }
        "delete_database_user" => {
            let database = required_string(&arguments, "database")?;
            let name = required_string(&arguments, "name")?;
            let result = api.delete(&format!("/databases/{database}/users/{name}")).await?;
            pretty(result)
        }
        "upload_backup" => {
            let database = required_string(&arguments, "database")?;
            let backup = required_string(&arguments, "backup")?;
            let bucket = required_string(&arguments, "bucket")?;
            let result: Value = api
                .post(
                    &format!("/databases/{database}/backups/{backup}/upload"),
                    &json!({ "bucket": bucket }),
                )
                .await?;
            pretty(result)
        }
        "verify_backup" => {
            let database = required_string(&arguments, "database")?;
            let backup = required_string(&arguments, "backup")?;
            let result: Value = api
                .post(&format!("/databases/{database}/backups/{backup}/verify"), &json!({}))
                .await?;
            pretty(result)
        }
        "get_backup_schedule" => {
            let database = required_string(&arguments, "database")?;
            let schedule: Value = api.get(&format!("/databases/{database}/backups/schedule")).await?;
            pretty(schedule)
        }
        "cleanup_backups" => {
            let database = required_string(&arguments, "database")?;
            let result: Value = api
                .post(&format!("/databases/{database}/backups/cleanup"), &json!({}))
                .await?;
            pretty(result)
        }
        "retry_notification_delivery" => {
            let delivery = required_i64(&arguments, "delivery")?;
            let result: Value = api
                .post(&format!("/notification-deliveries/{delivery}/retry"), &json!({}))
                .await?;
            pretty(result)
        }
        "test_notification" => {
            let application = required_string(&arguments, "application")?;
            let result: Value = api
                .post(&format!("/applications/{application}/notifications/test"), &json!({}))
                .await?;
            pretty(result)
        }
        "compare_deployments" => {
            let from = required_i64(&arguments, "from")?;
            let to = required_i64(&arguments, "to")?;
            let diff: Value = api.get(&format!("/deployments/compare?from={from}&to={to}")).await?;
            pretty(diff)
        }
        "prune_deployments" => {
            let mut body = json!({
                "dry_run": arguments.get("dry_run").and_then(Value::as_bool).unwrap_or(false),
            });
            if let Some(days) = arguments.get("older_than_days") {
                body["older_than_days"] = days.clone();
            }
            let result: Value = api.post("/deployments/prune", &body).await?;
            pretty(result)
        }
        "list_buckets" => {
            let application = required_string(&arguments, "application")?;
            let buckets: Value = api.get(&format!("/applications/{application}/buckets")).await?;
            pretty(buckets)
        }
        "create_bucket" => {
            let application = required_string(&arguments, "application")?;
            let mut body = json!({
                "name": required_string(&arguments, "name")?,
                "endpoint": required_string(&arguments, "endpoint")?,
                "bucket_name": required_string(&arguments, "bucket_name")?,
                "access_key_id": required_string(&arguments, "access_key_id")?,
                "secret_access_key": required_string(&arguments, "secret_access_key")?,
            });
            for field in ["region", "path_style"] {
                if let Some(value) = arguments.get(field) {
                    body[field] = value.clone();
                }
            }
            let key = arguments.get("idempotency_key").and_then(Value::as_str);
            let bucket: Value = api
                .post_with_key(&format!("/applications/{application}/buckets"), &body, key)
                .await?;
            pretty(bucket)
        }
        "delete_bucket" => {
            let bucket = required_string(&arguments, "bucket")?;
            let result = api.delete(&format!("/buckets/{bucket}")).await?;
            pretty(result)
        }
        "list_bucket_objects" => {
            let bucket = required_string(&arguments, "bucket")?;
            let mut params = Vec::new();
            if let Some(prefix) = arguments.get("prefix").and_then(Value::as_str) {
                params.push(format!("prefix={}", url_encode(prefix)));
            }
            if let Some(token) = arguments.get("continuation_token").and_then(Value::as_str) {
                params.push(format!("continuation_token={}", url_encode(token)));
            }
            if let Some(limit) = arguments.get("limit").and_then(Value::as_u64) {
                params.push(format!("limit={limit}"));
            }
            let query = if params.is_empty() {
                String::new()
            } else {
                format!("?{}", params.join("&"))
            };
            let listing: Value = api.get(&format!("/buckets/{bucket}/objects{query}")).await?;
            pretty(listing)
        }
        "put_bucket_object" => {
            let bucket = required_string(&arguments, "bucket")?;
            let key = required_string(&arguments, "key")?;
            let content = required_string(&arguments, "content")?;
            let content_type = arguments
                .get("content_type")
                .and_then(Value::as_str)
                .unwrap_or("text/plain");
            let result: Value = api
                .put(
                    &format!("/buckets/{bucket}/objects"),
                    &json!({ "key": key, "content": content, "content_type": content_type }),
                )
                .await?;
            pretty(result)
        }
        "delete_bucket_object" => {
            let bucket = required_string(&arguments, "bucket")?;
            let key = required_string(&arguments, "key")?;
            let result = api
                .delete(&format!("/buckets/{bucket}/objects?key={}", url_encode(&key)))
                .await?;
            pretty(result)
        }
        "get_bucket_object" => {
            let bucket = required_string(&arguments, "bucket")?;
            let key = required_string(&arguments, "key")?;
            api.get_text(&format!("/buckets/{bucket}/objects/download?key={}", url_encode(&key)))
                .await?
        }
        "update_bucket" => {
            let bucket = required_string(&arguments, "bucket")?;
            let mut body = json!({});
            for field in [
                "endpoint",
                "region",
                "bucket_name",
                "path_style",
                "access_key_id",
                "secret_access_key",
            ] {
                if let Some(value) = arguments.get(field) {
                    body[field] = value.clone();
                }
            }
            let updated: Value = api.patch(&format!("/buckets/{bucket}"), &body).await?;
            pretty(updated)
        }
        "presign_bucket_upload" => {
            let bucket = required_string(&arguments, "bucket")?;
            let key = required_string(&arguments, "key")?;
            let expires = arguments.get("expires").and_then(Value::as_u64).unwrap_or(900);
            let mut path = format!(
                "/buckets/{bucket}/objects/presign-upload?key={}&expires={expires}",
                url_encode(&key)
            );
            if let Some(content_type) = arguments
                .get("content_type")
                .and_then(Value::as_str)
                .filter(|value| !value.trim().is_empty())
            {
                path.push_str(&format!("&content_type={}", url_encode(content_type.trim())));
            }
            let result: Value = api.get(&path).await?;
            pretty(result)
        }
        "presign_bucket_object" => {
            let bucket = required_string(&arguments, "bucket")?;
            let key = required_string(&arguments, "key")?;
            let expires = arguments.get("expires").and_then(Value::as_u64).unwrap_or(900);
            let result: Value = api
                .get(&format!(
                    "/buckets/{bucket}/objects/presign?key={}&expires={expires}",
                    url_encode(&key)
                ))
                .await?;
            pretty(result)
        }
        "delete_bucket_prefix" => {
            let bucket = required_string(&arguments, "bucket")?;
            let result: Value = api
                .post(
                    &format!("/buckets/{bucket}/objects/delete-prefix"),
                    &json!({
                        "prefix": required_string(&arguments, "prefix")?,
                        "confirm": arguments.get("confirm").and_then(Value::as_bool).unwrap_or(false),
                    }),
                )
                .await?;
            pretty(result)
        }
        "copy_bucket_object" => {
            let bucket = required_string(&arguments, "bucket")?;
            let result: Value = api
                .post(
                    &format!("/buckets/{bucket}/objects/copy"),
                    &json!({
                        "from": required_string(&arguments, "from")?,
                        "to": required_string(&arguments, "to")?,
                        "move_source": arguments.get("move_source").and_then(Value::as_bool).unwrap_or(false),
                    }),
                )
                .await?;
            pretty(result)
        }
        "preview_bucket_object" => {
            let bucket = required_string(&arguments, "bucket")?;
            let key = required_string(&arguments, "key")?;
            let result: Value = api
                .get(&format!("/buckets/{bucket}/objects/preview?key={}", url_encode(&key)))
                .await?;
            pretty(result)
        }
        "list_caches" => {
            let application = required_string(&arguments, "application")?;
            let caches: Value = api
                .get(&format!(
                    "/applications/{application}/caches{}",
                    page_suffix(&arguments)
                ))
                .await?;
            pretty(caches)
        }
        "create_cache" => {
            let application = required_string(&arguments, "application")?;
            let mut body = json!({ "name": required_string(&arguments, "name")? });
            for field in [
                "size_mb",
                "eviction_policy",
                "sleep_after_seconds",
                "external",
                "url",
                "provider",
            ] {
                if let Some(value) = arguments.get(field) {
                    body[field] = value.clone();
                }
            }
            let key = arguments.get("idempotency_key").and_then(Value::as_str);
            let cache: Value = api
                .post_with_key(&format!("/applications/{application}/caches"), &body, key)
                .await?;
            pretty(cache)
        }
        "get_cache" => {
            let cache = required_string(&arguments, "cache")?;
            let cache: Value = api.get(&format!("/caches/{cache}")).await?;
            pretty(cache)
        }
        "delete_cache" => {
            let cache = required_string(&arguments, "cache")?;
            let result = api.delete(&format!("/caches/{cache}")).await?;
            pretty(result)
        }
        "restart_cache" => {
            let cache = required_string(&arguments, "cache")?;
            let result: Value = api.post(&format!("/caches/{cache}/restart"), &json!({})).await?;
            pretty(result)
        }
        "list_cache_keys" => {
            let cache = required_string(&arguments, "cache")?;
            let pattern = arguments.get("pattern").and_then(Value::as_str).unwrap_or("*");
            let limit = arguments.get("limit").and_then(Value::as_u64).unwrap_or(50);
            let keys: Value = api
                .get(&format!(
                    "/caches/{cache}/keys?pattern={}&limit={limit}",
                    url_encode(pattern)
                ))
                .await?;
            pretty(keys)
        }
        "get_cache_key" => {
            let cache = required_string(&arguments, "cache")?;
            let key = required_string(&arguments, "key")?;
            let result: Value = api
                .get(&format!("/caches/{cache}/keys/value?key={}", url_encode(&key)))
                .await?;
            pretty(result)
        }
        "database_maintenance" => {
            let database = required_string(&arguments, "database")?;
            let operation = arguments.get("operation").and_then(Value::as_str).unwrap_or("vacuum");
            let mut body = json!({ "operation": operation });
            if let Some(table) = arguments.get("table") {
                body["table"] = table.clone();
            }
            let result: Value = api.post(&format!("/databases/{database}/maintenance"), &body).await?;
            pretty(result)
        }
        "get_cache_history" => {
            let cache = required_string(&arguments, "cache")?;
            let hours = arguments.get("hours").and_then(Value::as_u64).unwrap_or(24);
            let history: Value = api.get(&format!("/caches/{cache}/history?hours={hours}")).await?;
            pretty(history)
        }
        "sample_cache_stats" => {
            let result: Value = api.post("/caches/history/sample", &json!({})).await?;
            pretty(result)
        }
        "delete_cache_key" => {
            let cache = required_string(&arguments, "cache")?;
            let key = required_string(&arguments, "key")?;
            let result: Value = api
                .delete(&format!("/caches/{cache}/keys?key={}", url_encode(&key)))
                .await?;
            pretty(result)
        }
        "delete_cache_pattern" => {
            let cache = required_string(&arguments, "cache")?;
            let result: Value = api
                .post(
                    &format!("/caches/{cache}/keys/delete-pattern"),
                    &json!({
                        "pattern": required_string(&arguments, "pattern")?,
                        "limit": arguments.get("limit").and_then(Value::as_i64).unwrap_or(500),
                        "confirm": arguments.get("confirm").and_then(Value::as_bool).unwrap_or(false),
                    }),
                )
                .await?;
            pretty(result)
        }
        "pause_cache" => {
            let cache = required_string(&arguments, "cache")?;
            let result: Value = api.post(&format!("/caches/{cache}/pause"), &json!({})).await?;
            pretty(result)
        }
        "resume_cache" => {
            let cache = required_string(&arguments, "cache")?;
            let result: Value = api.post(&format!("/caches/{cache}/resume"), &json!({})).await?;
            pretty(result)
        }
        "send_usage_alerts" => {
            let result: Value = api.post("/usage/alerts", &json!({})).await?;
            pretty(result)
        }
        "list_audit_subscriptions" => {
            let organization = required_string(&arguments, "organization")?;
            let result: Value = api
                .get(&format!(
                    "/organizations/{}/audit-subscriptions",
                    url_encode(&organization)
                ))
                .await?;
            pretty(result)
        }
        "create_audit_subscription" => {
            let organization = required_string(&arguments, "organization")?;
            let mut body = json!({
                "url": required_string(&arguments, "url")?,
                "actions": arguments.get("actions").and_then(Value::as_str).unwrap_or("*"),
                "actors": arguments.get("actors").and_then(Value::as_str).unwrap_or("*"),
                "clients": arguments.get("clients").and_then(Value::as_str).unwrap_or("*"),
            });
            if let Some(secret) = arguments
                .get("secret")
                .and_then(Value::as_str)
                .filter(|secret| !secret.is_empty())
            {
                body["secret"] = json!(secret);
            }
            let result: Value = api
                .post(
                    &format!("/organizations/{}/audit-subscriptions", url_encode(&organization)),
                    &body,
                )
                .await?;
            pretty(result)
        }
        "update_audit_subscription" => {
            let organization = required_string(&arguments, "organization")?;
            let subscription = required_i64(&arguments, "subscription")?;
            let mut body = serde_json::Map::new();
            for field in ["url", "actions", "actors", "clients", "secret"] {
                if let Some(value) = arguments.get(field).and_then(Value::as_str) {
                    body.insert(field.to_string(), json!(value));
                }
            }
            if let Some(active) = arguments.get("active").and_then(Value::as_bool) {
                body.insert("active".to_string(), json!(active));
            }
            if body.is_empty() {
                return Err("pass url, actions, actors, secret, or active".to_string());
            }
            let result: Value = api
                .patch(
                    &format!(
                        "/organizations/{}/audit-subscriptions/{}",
                        url_encode(&organization),
                        subscription
                    ),
                    &Value::Object(body),
                )
                .await?;
            pretty(result)
        }
        "delete_audit_subscription" => {
            let organization = required_string(&arguments, "organization")?;
            let subscription = required_i64(&arguments, "subscription")?;
            let result: Value = api
                .delete(&format!(
                    "/organizations/{}/audit-subscriptions/{}",
                    url_encode(&organization),
                    subscription
                ))
                .await?;
            pretty(result)
        }
        "list_audit_subscription_deliveries" => {
            let organization = required_string(&arguments, "organization")?;
            let subscription = required_i64(&arguments, "subscription")?;
            let limit = arguments.get("limit").and_then(Value::as_u64).unwrap_or(20);
            let result: Value = api
                .get(&format!(
                    "/organizations/{}/audit-subscriptions/{}/deliveries?limit={limit}",
                    url_encode(&organization),
                    subscription
                ))
                .await?;
            pretty(result)
        }
        "test_audit_subscription" => {
            let organization = required_string(&arguments, "organization")?;
            let subscription = required_i64(&arguments, "subscription")?;
            let result: Value = api
                .post(
                    &format!(
                        "/organizations/{}/audit-subscriptions/{}/test",
                        url_encode(&organization),
                        subscription
                    ),
                    &json!({}),
                )
                .await?;
            pretty(result)
        }
        "dispatch_audit_subscription" => {
            let organization = required_string(&arguments, "organization")?;
            let subscription = required_i64(&arguments, "subscription")?;
            let result: Value = api
                .post(
                    &format!(
                        "/organizations/{}/audit-subscriptions/{}/dispatch",
                        url_encode(&organization),
                        subscription
                    ),
                    &json!({}),
                )
                .await?;
            pretty(result)
        }
        "export_organization_activity" => {
            let organization = required_string(&arguments, "organization")?;
            api.get_text(&format!("/organizations/{}/activity.csv", url_encode(&organization)))
                .await?
        }
        "redeliver_audit_subscription" => {
            let organization = required_string(&arguments, "organization")?;
            let subscription = required_i64(&arguments, "subscription")?;
            let mut body = json!({});
            if let Some(event_id) = arguments.get("event_id") {
                body["event_id"] = event_id.clone();
            }
            let result: Value = api
                .post(
                    &format!(
                        "/organizations/{}/audit-subscriptions/{}/redeliver",
                        url_encode(&organization),
                        subscription
                    ),
                    &body,
                )
                .await?;
            pretty(result)
        }
        "test_organization_webhook" => {
            let organization = required_string(&arguments, "organization")?;
            let result: Value = api
                .post(&format!("/organizations/{organization}/webhook-test"), &json!({}))
                .await?;
            pretty(result)
        }
        "send_usage_digest" => {
            let result: Value = api.post("/usage/digest", &json!({})).await?;
            pretty(result)
        }
        "send_backup_alerts" => {
            let result: Value = api.post("/backups/alert", &json!({})).await?;
            pretty(result)
        }
        "get_database_stats" => {
            let database = required_string(&arguments, "database")?;
            let stats: Value = api.get(&format!("/databases/{database}/stats")).await?;
            pretty(stats)
        }
        "list_database_tables" => {
            let database = required_string(&arguments, "database")?;
            let tables: Value = api.get(&format!("/databases/{database}/tables")).await?;
            pretty(tables)
        }
        "list_database_extensions" => {
            let database = required_string(&arguments, "database")?;
            let rows: Value = api.get(&format!("/databases/{database}/extensions")).await?;
            pretty(rows)
        }
        "terminate_database_query" => {
            let database = required_string(&arguments, "database")?;
            let pid = required_i64(&arguments, "pid")?;
            let result: Value = api
                .post(
                    &format!("/databases/{database}/activity/{pid}/terminate"),
                    &json!({ "confirm": arguments.get("confirm").and_then(Value::as_bool).unwrap_or(false) }),
                )
                .await?;
            pretty(result)
        }
        "reset_database_slow_queries" => {
            let database = required_string(&arguments, "database")?;
            let result: Value = api
                .post(
                    &format!("/databases/{database}/slow-queries/reset"),
                    &json!({ "confirm": arguments.get("confirm").and_then(Value::as_bool).unwrap_or(false) }),
                )
                .await?;
            pretty(result)
        }
        "database_parameters" => {
            let database = required_string(&arguments, "database")?;
            let result: Value = api.get(&format!("/databases/{database}/parameters")).await?;
            pretty(result)
        }
        "database_parameter_history" => {
            let database = required_string(&arguments, "database")?;
            let limit = arguments.get("limit").and_then(Value::as_u64).unwrap_or(20);
            let result: Value = api
                .get(&format!("/databases/{database}/parameters/history?limit={limit}"))
                .await?;
            pretty(result)
        }
        "set_database_parameter" => {
            let database = required_string(&arguments, "database")?;
            let name = required_string(&arguments, "name")?;
            let value = required_string(&arguments, "value")?;
            let result: Value = api
                .put(
                    &format!("/databases/{database}/parameters/{name}"),
                    &json!({ "value": value }),
                )
                .await?;
            pretty(result)
        }
        "database_slow_queries" => {
            let database = required_string(&arguments, "database")?;
            let limit = arguments
                .get("limit")
                .and_then(Value::as_i64)
                .unwrap_or(20)
                .clamp(1, 100);
            let result: Value = api
                .get(&format!("/databases/{database}/slow-queries?limit={limit}"))
                .await?;
            pretty(result)
        }
        "database_activity" => {
            let database = required_string(&arguments, "database")?;
            let rows: Value = api.get(&format!("/databases/{database}/activity")).await?;
            pretty(rows)
        }
        "get_cache_stats" => {
            let cache = required_string(&arguments, "cache")?;
            let stats: Value = api.get(&format!("/caches/{cache}/stats")).await?;
            pretty(stats)
        }
        "auto_upsize_cache" => {
            let cache = required_string(&arguments, "cache")?;
            let dry_run = arguments.get("dry_run").and_then(Value::as_bool).unwrap_or(false);
            let result: Value = api
                .post(
                    &format!("/caches/{}/auto-upsize", url_encode(&cache)),
                    &json!({ "dry_run": dry_run }),
                )
                .await?;
            pretty(result)
        }
        "flush_cache" => {
            let cache = required_string(&arguments, "cache")?;
            let result: Value = api.post(&format!("/caches/{cache}/flush"), &json!({})).await?;
            pretty(result)
        }
        "update_cache" => {
            let cache = required_string(&arguments, "cache")?;
            let mut body = json!({});
            for field in ["size_mb", "eviction_policy", "sleep_after_seconds"] {
                if let Some(value) = arguments.get(field) {
                    body[field] = value.clone();
                }
            }
            let updated: Value = api.patch(&format!("/caches/{cache}"), &body).await?;
            pretty(updated)
        }
        "create_backup" => {
            let database = required_string(&arguments, "database")?;
            let result: Value = api.post(&format!("/databases/{database}/backups"), &json!({})).await?;
            pretty(result)
        }
        "list_backups" => {
            let database = required_string(&arguments, "database")?;
            let backups: Value = api.get(&format!("/databases/{database}/backups")).await?;
            pretty(backups)
        }
        "restore_database_to_time" => {
            let database = required_string(&arguments, "database")?;
            let to_time = required_string(&arguments, "to_time")?;
            let mut body = json!({ "to_time": to_time });
            if let Some(target) = arguments.get("target") {
                body["target"] = target.clone();
            }
            let result: Value = api
                .post(&format!("/databases/{database}/restore-to-time"), &body)
                .await?;
            pretty(result)
        }
        "clone_database_from_backup" => {
            let database = required_string(&arguments, "database")?;
            let backup = required_string(&arguments, "backup")?;
            let result: Value = api
                .post(
                    &format!("/databases/{database}/backups/{backup}/clone"),
                    &json!({
                        "name": required_string(&arguments, "name")?,
                        "storage_gb": arguments.get("storage_gb").and_then(Value::as_i64),
                        "confirm": arguments.get("confirm").and_then(Value::as_bool).unwrap_or(false),
                    }),
                )
                .await?;
            pretty(result)
        }
        "delete_backup" => {
            let database = required_string(&arguments, "database")?;
            let backup = required_string(&arguments, "backup")?;
            let result = api.delete(&format!("/databases/{database}/backups/{backup}")).await?;
            pretty(result)
        }
        other => return Err(format!("unknown tool: {other}")),
    };

    Ok(text)
}

fn page_suffix(arguments: &Value) -> String {
    let mut parts = Vec::new();

    if let Some(limit) = arguments.get("limit").and_then(Value::as_u64) {
        parts.push(format!("limit={limit}"));
    }
    if let Some(offset) = arguments.get("offset").and_then(Value::as_u64) {
        parts.push(format!("offset={offset}"));
    }

    if parts.is_empty() {
        String::new()
    } else {
        format!("?{}", parts.join("&"))
    }
}

fn notification_suffix(arguments: &Value) -> String {
    let mut parts = Vec::new();

    if let Some(limit) = arguments.get("limit").and_then(Value::as_u64) {
        parts.push(format!("limit={limit}"));
    }
    if let Some(offset) = arguments.get("offset").and_then(Value::as_u64) {
        parts.push(format!("offset={offset}"));
    }
    if let Some(status) = arguments
        .get("status")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
    {
        parts.push(format!("status={}", url_encode(status)));
    }
    if let Some(event) = arguments
        .get("event")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
    {
        parts.push(format!("event={}", url_encode(event)));
    }
    if let Some(days) = arguments.get("days").and_then(Value::as_i64) {
        parts.push(format!("days={days}"));
    }

    if parts.is_empty() {
        String::new()
    } else {
        format!("?{}", parts.join("&"))
    }
}

fn url_encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
                (byte as char).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

fn required_string(arguments: &Value, field: &str) -> Result<String, String> {
    arguments
        .get(field)
        .and_then(Value::as_str)
        .map(ToString::to_string)
        .ok_or_else(|| format!("missing required field: {field}"))
}

fn required_i64(arguments: &Value, field: &str) -> Result<i64, String> {
    arguments
        .get(field)
        .and_then(Value::as_i64)
        .ok_or_else(|| format!("missing required field: {field}"))
}

fn pretty(value: Value) -> String {
    serde_json::to_string_pretty(&value).unwrap_or_else(|_| value.to_string())
}

fn urlencode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (byte as char).to_string(),
            b' ' => "+".to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_the_expected_tools() {
        let tools = tools();
        let names = tools
            .as_array()
            .expect("tools array")
            .iter()
            .filter_map(|tool| tool.get("name").and_then(Value::as_str))
            .collect::<Vec<_>>();

        for expected in [
            "status",
            "list_applications",
            "list_environments",
            "list_previews",
            "create_preview",
            "delete_preview",
            "deploy",
            "list_deployments",
            "logs",
            "archive_logs",
            "list_log_archives",
            "export_log_archives",
            "search_log_archives",
            "get_log_archive",
            "prune_log_archives",
            "update_environment",
            "list_databases",
            "create_database",
            "delete_database",
            "restart_database",
            "pause_database",
            "promote_database_replica",
            "resume_database",
            "list_caches",
            "list_buckets",
            "create_bucket",
            "delete_bucket",
            "list_bucket_objects",
            "put_bucket_object",
            "delete_bucket_object",
            "get_bucket_object",
            "preview_bucket_object",
            "copy_bucket_object",
            "delete_bucket_prefix",
            "presign_bucket_object",
            "presign_bucket_upload",
            "update_bucket",
            "create_cache",
            "delete_cache",
            "restart_cache",
            "pause_cache",
            "list_cache_keys",
            "delete_cache_key",
            "delete_cache_pattern",
            "get_cache_history",
            "database_maintenance",
            "sample_cache_stats",
            "get_cache_key",
            "resume_cache",
            "create_backup",
            "list_backups",
            "delete_backup",
            "clone_database_from_backup",
            "get_deployment",
            "rollback_environment",
            "deployment_durations",
            "export_deployment_durations",
            "update_application",
            "delete_application",
            "export_application",
            "import_application",
            "get_metrics",
            "prune_metric_samples",
            "list_routes",
            "search_resources",
            "list_scheduled_runs",
            "preview_retention",
            "run_scheduled_task",
            "list_audit_subscriptions",
            "create_audit_subscription",
            "update_audit_subscription",
            "delete_audit_subscription",
            "list_audit_subscription_deliveries",
            "test_audit_subscription",
            "dispatch_audit_subscription",
            "issue_route_certificate",
            "send_certificate_alerts",
            "send_environment_health_alerts",
            "sample_route_traffic",
            "send_route_alerts",
            "list_route_alerts",
            "list_route_alert_states",
            "clear_route_alert_state",
            "clear_all_route_alert_states",
            "export_route_traffic",
            "export_resource_activity",
            "export_organization_activity",
            "redeliver_audit_subscription",
            "list_route_wakes",
            "remove_route_certificate",
            "list_audit_logs",
            "audit_checkpoint",
            "audit_verify",
            "cancel_deployment",
            "list_queues",
            "list_clusters",
            "create_cluster",
            "delete_cluster",
            "cluster_health",
            "autoscale_queues",
            "protect_environment",
            "restore_database_to_time",
            "unprotect_environment",
            "set_environment_registry",
            "set_environment_registry_ecr",
            "clear_environment_registry",
            "prune_registry",
            "create_queue",
            "delete_queue",
            "list_releases",
            "clone_environment",
            "list_env_vars",
            "diff_env_vars",
            "set_env_var",
            "unset_env_var",
            "list_env_secrets",
            "set_env_secret",
            "unset_env_secret",
            "get_environment_status",
            "run_scheduler",
            "get_environment_health",
            "sample_environment_health",
            "lock_environment",
            "unlock_environment",
            "pause_environment",
            "resume_environment",
            "get_maintenance",
            "enable_maintenance",
            "disable_maintenance",
            "approve_deployment",
            "reject_deployment",
            "get_canary",
            "start_canary",
            "promote_canary",
            "abort_canary",
            "run_command",
            "list_commands",
            "command_logs",
            "delete_command",
            "list_environment_events",
            "update_queue",
            "pause_queue",
            "resume_queue",
            "list_failed_jobs",
            "retry_failed_job",
            "forget_failed_job",
            "retry_all_failed_jobs",
            "purge_failed_jobs",
            "prune_previews",
            "retry_deployment",
            "update_preview",
            "update_database",
            "cleanup_backups",
            "prune_deployments",
            "compare_deployments",
            "test_notification",
            "retry_notification_delivery",
            "send_usage_digest",
            "send_usage_alerts",
            "send_backup_alerts",
            "get_database_stats",
            "get_cache_stats",
            "database_activity",
            "list_database_extensions",
            "list_database_tables",
            "database_slow_queries",
            "database_parameters",
            "set_database_parameter",
            "database_parameter_history",
            "reset_database_slow_queries",
            "terminate_database_query",
            "flush_cache",
            "auto_upsize_cache",
            "update_cache",
            "prune_audit_logs",
            "list_users",
            "create_user",
            "delete_user",
            "list_members",
            "add_member",
            "remove_member",
            "invite_member",
            "list_invitations",
            "resend_invitation",
            "revoke_invitation",
            "list_organizations",
            "create_organization",
            "update_organization",
            "delete_organization",
            "get_application_overview",
            "get_organization_overview",
            "get_deployment_logs",
            "search_deployment_logs",
            "list_environment_pods",
            "get_database",
            "get_cache",
            "get_queue",
            "get_queue_depth",
            "get_queue_history",
            "queue_scale_hint",
            "export_queue_history",
            "send_queue_alerts",
            "purge_queue",
            "sample_queue_depths",
            "list_queue_alert_states",
            "clear_queue_alert_state",
            "clear_all_queue_alert_states",
            "list_notification_deliveries",
            "get_backup_schedule",
            "list_database_users",
            "create_database_user",
            "rotate_database_user",
            "delete_database_user",
            "upload_backup",
            "verify_backup",
            "get_environment_metrics",
            "get_usage",
            "get_api_usage",
            "get_environment_usage",
            "get_api_usage_spikes",
            "get_api_usage_series",
            "export_usage",
            "list_resource_grants",
            "set_resource_grant",
            "remove_resource_grant",
            "list_environment_members",
            "set_environment_member",
            "remove_environment_member",
            "refresh_preview_database",
            "verify_domain",
            "get_domain_certificate",
            "issue_domain_certificate",
            "list_application_members",
            "test_route_alert",
            "set_application_member",
            "remove_application_member",
        ] {
            assert!(names.contains(&expected), "missing {expected}");
        }
    }

    #[test]
    fn validates_required_fields() {
        assert_eq!(
            required_string(&json!({ "application": "siren" }), "application").unwrap(),
            "siren"
        );
        assert!(required_string(&json!({}), "application").is_err());
        assert_eq!(required_i64(&json!({ "preview": 3 }), "preview").unwrap(), 3);
        assert!(required_i64(&json!({ "preview": "3" }), "preview").is_err());
    }

    #[tokio::test]
    async fn responds_to_initialize_and_unknown_methods() {
        let api = Api::with_base("http://127.0.0.1:1", None);

        let init = respond(&api, json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }))
            .await
            .unwrap();
        assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(init["result"]["serverInfo"]["name"], "stratus");

        let unknown = respond(&api, json!({ "jsonrpc": "2.0", "id": 2, "method": "nope" }))
            .await
            .unwrap();
        assert_eq!(unknown["error"]["code"], -32601);

        assert!(
            respond(&api, json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
                .await
                .is_none()
        );

        let prompts = respond(&api, json!({ "jsonrpc": "2.0", "id": 9, "method": "prompts/list" }))
            .await
            .expect("prompts");
        assert!(
            prompts["result"]["prompts"]
                .as_array()
                .unwrap()
                .iter()
                .any(|prompt| prompt["name"] == "review_approvals")
        );
        assert!(
            prompts["result"]["prompts"]
                .as_array()
                .unwrap()
                .iter()
                .any(|prompt| prompt["name"] == "review_fleet_usage")
        );
    }

    #[test]
    fn profiles_curate_the_catalog() {
        assert!(profile_allows(Profile::Admin, "delete_application"));
        assert!(profile_allows(Profile::Read, "list_applications"));
        assert!(!profile_allows(Profile::Read, "deploy"));
        assert!(profile_allows(Profile::Deploy, "deploy"));
        assert!(profile_allows(Profile::Deploy, "rollback_environment"));
        assert!(!profile_allows(Profile::Deploy, "delete_application"));
        assert!(!profile_allows(Profile::Deploy, "set_env_secret"));
        assert!(!profile_allows(Profile::Read, "delete_database"));
    }

    #[test]
    fn classifies_effects_and_gates_destructive_tools() {
        assert_eq!(tool_effect("list_applications"), (true, false));
        assert_eq!(tool_effect("delete_application"), (false, true));
        assert_eq!(tool_effect("deploy"), (false, false));

        let error = gate("delete_application", json!({ "application": "siren" })).unwrap_err();
        assert!(error.contains("confirm"));

        let dry = gate("delete_application", json!({ "application": "siren", "dry_run": true })).unwrap();
        assert!(dry.dry_run && !dry.confirm);
        assert!(dry.arguments.get("dry_run").is_none());

        assert!(!tool_accepts("delete_database", &CONFIRM_TOOLS));
        let run = gate("delete_database", json!({ "database": "siren-db", "confirm": true })).unwrap();
        assert!(run.confirm && !run.dry_run);
        assert!(run.arguments.get("confirm").is_none());

        // A tool that declares `dry_run` keeps it so its handler can plan.
        let native = gate("prune_previews", json!({ "dry_run": true })).unwrap();
        assert!(native.dry_run);
        assert_eq!(native.arguments.get("dry_run"), Some(&json!(true)));

        let catalog = catalog();
        let tool = catalog
            .as_array()
            .unwrap()
            .iter()
            .find(|tool| tool["name"] == "delete_application")
            .unwrap();
        assert_eq!(tool["annotations"]["destructiveHint"], true);
        assert_eq!(tool["annotations"]["readOnlyHint"], false);
        assert!(tool.pointer("/inputSchema/properties/confirm").is_some());
        assert!(tool.pointer("/inputSchema/properties/dry_run").is_some());
    }

    #[test]
    fn builds_api_paths() {
        let api = Api::with_base("http://127.0.0.1:8000/", None);
        assert_eq!(api.url("/applications"), "http://127.0.0.1:8000/api/applications");
    }

    #[test]
    fn lists_prompts_and_renders_them() {
        let prompts = prompts();
        let names = prompts
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|prompt| prompt.get("name").and_then(Value::as_str))
            .collect::<Vec<_>>();

        assert!(names.contains(&"deploy_environment"));
        assert!(names.contains(&"create_preview"));
        assert!(names.contains(&"troubleshoot_environment"));

        let prompt = prompt("deploy_environment", &json!({ "environment": "staging" })).unwrap();
        let text = prompt["messages"][0]["content"]["text"].as_str().unwrap();
        assert!(text.contains("environment=staging"));
    }
}
