//! Agent-facing discovery document served at `/llms.txt`.
//!
//! Kept short and stable: agents read this before choosing an interface. Links
//! point at the live install, not the repository.

use std::env;

fn base_url() -> String {
    env::var("APP_URL")
        .unwrap_or_else(|_| "http://127.0.0.1:8000".to_string())
        .trim_end_matches('/')
        .to_string()
}

pub fn mcp_url() -> String {
    env::var("STRATUS_MCP_URL").unwrap_or_else(|_| format!("{}/mcp", base_url()))
}

pub fn llms_txt() -> String {
    let base = base_url();
    let mcp = mcp_url();
    let domain = env::var("STRATUS_BASE_DOMAIN").unwrap_or_else(|_| "siren.local".to_string());

    format!(
        r#"# Stratus

> Self-hosted Laravel Cloud: deploy Laravel Rust applications to Kubernetes you
> own. Environments, previews, managed databases/caches/queues, TLS, logs,
> scale-to-zero, and an API/MCP/CLI for agents.

## Interfaces

- Remote MCP (preferred): {mcp}
  - Streamable HTTP; send `Authorization: Bearer <token>` on every request.
  - Curated profiles via `STRATUS_MCP_PROFILE`/`--profile`: `read`, `deploy`,
    or `admin` (default). 291 tools in admin; destructive tools require
    `confirm: true`; `dry_run: true` returns a plan without executing.
- JSON API: {base}/api (same bearer token; idempotency keys supported)
- OpenAPI: {base}/docs/openapi.yaml
- Dashboard: {base}/login
- Base domain for environments: {domain}

## Authentication

Create an API token in the dashboard (Tokens) or with
`stratus token-create --actor agent`. Agent tokens answer to the destructive
gate: a DELETE (or prune/purge/restore/...) needs `X-Stratus-Confirm: true`;
`X-Stratus-Dry-Run: true` returns a plan and executes nothing. Scopes are a
ladder: `read` < `deploy` < `manage` < `admin` (`write` is the legacy full
credential). Add `--budget <requests>` to cap lifetime use; past it the API
returns `429 budget_exhausted`. Tokens can be scoped to an organization,
application, or environment and can expire. Send the token as
`Authorization: Bearer <token>`; never put it in a URL.

## Connect an agent (Claude Code)

```sh
claude mcp add --transport http stratus {mcp} \
  --header "Authorization: Bearer <token>"
```

Generic MCP client config:

```json
{{"mcpServers":{{"stratus":{{"type":"http","url":"{mcp}","headers":{{"Authorization":"Bearer <token>"}}}}}}}}
```

## First deploy

1. `list_applications` to see what exists.
2. `create_application` with a name, slug, and repository (GitHub owner/name).
3. `create_environment` with the application, a branch, an image, and a host.
4. `deploy` the environment, then `logs` / `get_environment_status` while it
   rolls out.
5. Use `rollback_environment` or `restart_environment` on failure.
6. Prefer preview environments (`create_preview`) before production.

If a deploy returns `awaiting_approval`, report the `approval_id`,
`approval_digest`, and `approval_expires_at`; do not retry. A human decides in
the dashboard or from the signed email link (which works without a dashboard
login). Decisions are bound to the digest:
a changed release needs a new request, and expired approvals cancel the deploy.

## Safety rules

- Destructive tools (`delete_*`, `prune_*`, `purge_*`, `cleanup_*`,
  `terminate_*`, `reset_*`) require `confirm: true`; preview with
  `dry_run: true` first. The control plane enforces the same rule for agent
  tokens and returns a plan in the `428` body.
- Secrets are write-only: set values with `set_env_secret`; never ask for or
  print them.
- Production deploys respect environment approval settings. Approvals are
  digest-bound, signed, expiring, announced by email and audit events, and
  counted on the dashboard; `list_approvals` shows pending requests and
  `decide_approval` records approve/reject/amend/ask.
- A token with `require_approval` gets `202` (`code: approval_required`) for a
  destructive call; retry the identical request with `X-Stratus-Approval:
  <approval_id>` after a human approves. Each approval runs once.
- Send `X-Stratus-Client: <name>/<version>` so tokens and audit rows show the
  calling client. Rotation keeps the previous token valid for a grace window
  (default 24h); switch before it ends. `GET /api/usage/api?days=30` attributes
  requests per token and client, and the `/usage` dashboard page shows the
  same table. Approvals can be decided in bulk with `POST /api/approvals/bulk`
  (admin capability), and per-id failures come back in `skipped`. Approval
  webhooks (`approval.requested`/`decided`/`expired`) go to the organization's
  notification URL when configured; `GET /api/usage/api/spikes` flags fleet
  volume spikes; `GET /api/usage/api/series` returns daily buckets.
  `GET /api/usage/environments` attributes compute (replica-seconds) per
  environment next to environment-scoped API requests and keeps other requests
  in `unattributed_api_requests`. MCP serves these as `stratus://usage/api`,
  `stratus://usage/environments`, and `stratus://usage/api/spikes` with a
  `review_fleet_usage` prompt. A token with
  `allowed_clients` only works from those client
  labels; other or missing clients get `403 client_not_allowed`.
- Organization budgets cap org-scoped tokens together over 30 days; a `429
  organization_budget_exhausted` means wait or ask an operator to raise it.
- Scoped tokens get `403 insufficient_scope` when the capability is too low;
  do not retry with the same token.
- Errors come back as `isError: true` with a human-readable message; read it
  before retrying.
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_the_live_install_and_safety_rules() {
        let text = llms_txt();

        assert!(text.contains("/mcp"));
        assert!(text.contains("confirm: true"));
        assert!(text.contains("dry_run: true"));
        assert!(text.contains("list_applications"));
        assert!(text.contains("Authorization: Bearer"));
    }
}
