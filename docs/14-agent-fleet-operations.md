# Agent fleet operations

> Companion to `docs/13-agent-quickstart.md` and ADR-0010. This is the
> operator's runbook for running external agents against Stratus: what to set
> up, what to watch, and what each error means. Stratus does not embed an
> agent; every credential and policy here belongs to a customer-run client.

## 1. Mental model

| Concept | Where it lives | Notes |
| --- | --- | --- |
| Principal | `api_tokens.actor` | `human` (default) or `agent`; agents answer to the effect gate and cannot decide approvals |
| Capability | `api_tokens.scopes` | `read` < `deploy` < `manage` < `admin`; `write` is the legacy full credential |
| Binding | token organization/application/environment | Limits every request to that scope |
| Client pin | `allowed_clients` | Exact names or `prefix/*`; a pinned token rejects missing headers |
| IP pin | `allowed_ips` | Addresses/CIDRs; `403 token_ip_not_allowed` otherwise |
| Request budgets | `budget_requests` (+ org `api_request_budget`) | Per-token lifetime and per-org rolling 30 days; approval `202`s count |
| Rate | `rate_limit_override` or `STRATUS_API_RATE_LIMIT_PER_MINUTE` | One fixed minute window per token |
| Approval | `approvals` | Bound to a deployment digest or `method|path|body`; expires; one use |

## 2. Provisioning checklist

1. Create an organization webhook (`notification_url`) and test it:
   `stratus org-webhook-test <org>`. Optionally override the URL/secret per
   application with `approval_webhook_url`/`approval_webhook_secret`.
2. Create one token per fleet, not per machine:
   `stratus token-create --name fleet-a --scopes deploy --application <app>
   --actor agent --budget 2000 --allowed-clients 'stratus-cli/*,stratus-mcp/*'
   --allowed-ips 203.0.113.0/24 --require-approval`.
3. Configure the client: `stratus mcp-config claude` (or codex/cursor/opencode/json),
   or export `STRATUS_TOKEN` for the CLI. Both send `X-Stratus-Client`.
4. Keep `--require-approval` on for anything destructive; agents get `202`
   with an approval id and retry with `--approval <id>` / `_approval`.
5. Rotate before `STRATUS_TOKEN_EXPIRY_ALERT_DAYS` (default 7); rotation keeps
   the old hash valid for `STRATUS_TOKEN_ROTATION_GRACE_HOURS` (default 24).

## 3. Approval flow

- Agent action: destructive call → `428` (confirm or dry-run), or `202
  approval_required` when `require_approval` is set. `X-Stratus-Confirm` never
  bypasses `require_approval`.
- Human decision: dashboard inbox (status/kind/application filters, bulk
  actions), `stratus approval-decide`, or the signed `/a/{id}` email link
  (works without a login; decisions are attributed to `approval-link`).
- Digests: deployment approvals bind image+commit; action approvals bind
  method, path, and body. Any change needs a new approval; a used approval is
  single-use.
- Deployment approvals: `stratus deploy` returns immediately with
  `awaiting_approval`; approve and the rollout starts automatically.
- Reminders: `approvals:remind` (daily) covers deployment and action approvals
  older than `STRATUS_APPROVAL_REMINDER_HOURS`, webhook + email, 24h cooldown.

## 4. Monitoring the fleet

- Dashboard landing card: 24h requests split by agent/human, active tokens, top
  client, spike count.
- `/usage`: organization and application selectors, per-token/client table,
  daily bars, CSV downloads.
- API/CLI/MCP: `GET /api/usage/api`, `/series`, `/spikes` with `organization`,
  `application`, `token`, `client`; CLI `usage-api*`; MCP resources
  `stratus://usage/api`, `/series`, `/spikes`, `/tokens` and the
  `review_fleet_usage` / `review_token_hygiene` prompts.
- Environment attribution: `GET /api/usage/environments` (+ CSV export, CLI
  `usage-environments`, MCP `get_environment_usage` and
  `stratus://usage/environments`, dashboard table) combines hourly compute
  (`compute_replica_seconds` from `environment/{slug}` buckets) with API
  requests from environment-scoped tokens. Requests from org/app/platform
  tokens stay in `unattributed_api_requests`, and the response carries the
  compute/request boundary strings; `environment`/`application`/`organization`
  filters apply to both sides.
- Audit: filter by `client`, `actor`, `action`, `subject`, `ip`; CSV export.
- Webhook history: `GET /api/notifications` (status/application/event),
  CLI `notification-deliveries`, MCP `stratus://notifications` and
  `review_webhook_failures`; per-application retry plus audit subscriptions.

## 5. Webhook catalog

| Event | Trigger | Retries |
| --- | --- | --- |
| `approval.requested` / `.decided` / `.expired` | approval lifecycle | yes |
| `approval.reminder` | stale approval | yes |
| `organization.api_budget` | threshold crossed once per window | yes |
| `api_usage.spike` | 24h >= factor × prior week, daily cooldown | yes |
| `token.expiry_alert` | token inside expiry window | yes |
| `organization.test` | `webhook-test` | yes |
| `audit.events` | audit subscription (action/actor/client filters) | yes, with subscription secret |

Each organization can set its own sealed `webhook_secret`
(`stratus org-update <org> --webhook-secret ...`); `STRATUS_WEBHOOK_SECRET` is
the fallback. Bodies carry `X-Stratus-Signature: sha256=...`, plus
`X-Stratus-Event` and, for approvals, `X-Stratus-Approval`. Audit subscriptions
use their own secret.

## 6. Error → action

| Response | Meaning | Action |
| --- | --- | --- |
| `401 invalid bearer token` | rotated/revoked/expired | use the new token; check the overlap window |
| `403 insufficient_scope` | capability below route rung | raise `scopes` with `token-update` or use a narrower route |
| `403 client_not_allowed` | pinned client mismatch | send the expected `X-Stratus-Client` |
| `403 token_ip_not_allowed` | IP pin mismatch | call from an allowed CIDR or clear `allowed_ips` |
| `429 budget_exhausted` | token lifetime budget | raise `budget_requests` (resets used to 0) |
| `429 organization_budget_exhausted` | org 30-day budget | raise the org budget (starts a new window) |
| `429` + `x-ratelimit-*` | minute window full | back off `retry-after` |
| `202 approval_required` | human decision needed | wait, then retry with `--approval`/`_approval` |
| `409 approval_mismatch` | method/path/body changed | request a new approval for the new call |
| `409 approval_consumed` | approval already used | request a new approval |
| `409 approval_expired` | TTL passed | request a new approval |
| `403 agent_cannot_decide` | agent tried to approve | a human must decide |

## 7. Retention

- `usage:prune` (daily 04:10): resource + API buckets older than
  `STRATUS_USAGE_RETENTION_DAYS` (90).
- `notifications:prune` (daily 04:15): delivery records older than
  `STRATUS_NOTIFICATION_RETENTION_DAYS` (30).
- `prune:audit` (daily): `STRATUS_AUDIT_RETENTION_DAYS` (90), plus audit
  integrity checkpoints.
- Approvals expire via `approvals:expire` every five minutes.

## 8. Known limits

- Approval webhooks use the organization `notification_url` and per-org
  secret by default; an application can override either with
  `approval_webhook_url` / `approval_webhook_secret` (sealed), and the
  platform env secret remains the last fallback.
- Usage filters are by token/application/organization; compute is attributed
  per environment from hourly `environment/{slug}` buckets, while API requests
  are environment-attributed only for environment-scoped tokens (others are
  reported as `unattributed_api_requests`).

## 9. Fleet load rehearsal and capacity guidance

Run the rehearsal before changing auth, token, budget, usage, or approval
code, and whenever a fleet rollout is planned:

```sh
export STRATUS_TOKEN=$(cat /tmp/stratus-token)
python3 scripts/fleet-rehearsal.py --base-url http://127.0.0.1:8000
# or: make load-fleet
```

It creates throwaway fleet, budget, and approval-storm tokens, then asserts:

- 8 agent tokens × 6 concurrent-friendly reads (48 requests at concurrency 12)
  all return `200`, every token's usage bucket and `last_used_client` match,
  and latency percentiles are reported (p50/p95/p99 + req/s).
- A token with `budget_requests=3` firing 5 concurrent requests admits
  exactly 3 with `x-stratus-budget-limit` / `x-stratus-budget-remaining`
  headers (remaining values 2, 1, 0) and rejects 2 with `429
  budget_exhausted`; `budget_used` ends at 3, not above.
- 6 `require_approval` agent tokens requesting destructive deletes get 6
  unique `202 approval_required` ids. An agent deciding its own approval gets
  `403 agent_cannot_decide`; a human approves one and bulk-rejects five; the
  approved retry executes once (`204`), reuse gets `409 approval_consumed`, and
  a rejected retry gets `409 approval_not_approved`.

Cleanup runs on success and failure: probe tokens are deleted and pending
approvals rejected. Decided probe approvals and usage buckets stay as history;
delete them with SQL if a clean dev DB is required.

Baseline on the single-node dev kind cluster (loop 763): **1,476 req/s**, p50
**7.3 ms**, p95 **8.6 ms**, p99 **8.8 ms** for 48 requests at concurrency 12
against `GET /api/applications`; the control plane ran as one host process
against the kind Postgres. This is an API-side ceiling check, not a gateway
or build-load benchmark.

Capacity notes:

- Budget and rate-window admission are serialized per token in one DB
  transaction; usage attribution upserts one bucket per
  `(token, client, hour)`. Many tokens scale across connections; one hot
  token serializes on its row.
- A single token's request ceiling is its effective per-minute rate limit
  (`STRATUS_API_RATE_LIMIT_PER_MINUTE` or `rate_limit_override`) and its
  lifetime budget. Size fleet tokens per-worker or per-job, not one shared
  token, when concurrency grows.
- `GET /api/applications` is catalog-sized in this cluster; a larger catalog
  or environment-scoped list costs more than this baseline. Compare before and
  after on the same host, and watch `/metrics` Postgres connection saturation
  (`stratus_postgres_connection_saturation`) while increasing `--concurrency`.
- Poll the denominator before scaling hosts: one control plane with 600
  req/min default token limits is bounded by tokens × windows, not by the
  1k req/s burst above.
- Publishing multi-arch images and a cold install on a real host remain the
  v0.1 blockers; HA, keyless cosign, and real DNS-01 need infrastructure.
- For per-cluster sizing of applications, environments, previews, CPU/memory,
  pod slots, PVC storage, and Postgres connection headroom, run
  `python3 scripts/capacity-plan.py` (live) or `--plan-only` (offline). The
  full model, worked examples, and planning rules are in
  `docs/35-capacity-plan.md`; `make capacity-plan` wraps the live report.
