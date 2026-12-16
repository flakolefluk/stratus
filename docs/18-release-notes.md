# Release notes: agent-first fleet pass

> Loops 634-706. ADR-0010 is the decision record; `docs/14` is the operator
> runbook; `docs/16` is the generated interface reference.

## Highlights

Stratus is now usable by external agents as first-class principals. A coding
agent can discover the API, deploy an app, hit a confirmation or approval gate,
wait for a human, and retry the exact approved call — while the operator sees
who did what, from which client and address, at what cost.

### Identity and access

- Token actors (`human`/`agent`), capability scopes (`read`/`deploy`/`manage`/
  `admin`; `write` is legacy admin), organization/application/environment
  bindings.
- Lifetime request budgets per token and rolling 30-day budgets per
  organization, with warnings and reset semantics.
- Per-token minute limits, rotation overlap, client pins
  (`allowed_clients`), IP pins (`allowed_ips`), and updatable policy without
  rotating the secret.
- Agents cannot decide approvals; human tokens and signed links decide.

### Approvals

- Deployment approvals bind image+commit; action approvals bind
  `method|path|body`.
- The destructive gate returns `428` for confirmation/dry-run and `202
  approval_required` for approval-required tokens; confirm never bypasses.
- Approve/reject/amend/ask, single-use consumption with audit, expiry,
  reminders for every approval, bulk decisions, per-row and bulk inbox actions,
  status/kind/application filters, and signed no-login `/a/{id}` links.
- CLI `--approval`, MCP `_approval`, and clear retry errors close the loop.
- Per-application approval webhook URL and sealed signing secret override the
  organization defaults (loop 736).

### Usage, cost, and alerts

- Hourly API usage buckets per token/client/actor/environment with shares,
  optional pricing, and CSV.
- Reports, zero-filled daily series, spike detection, environment/actor/
  application/token/client filters, dashboard card and selects, CLI
  `usage-api*`/`fleet`, and MCP resources/prompts.
- Approval, reminder, budget, spike, and token-expiry webhooks retry through a
  delivery log with HMAC (per-organization secret or platform fallback).
- Cross-application delivery inspection (`/notifications`, CLI, MCP) and
  read-only review prompts.

### Discovery and operations

- Remote MCP (Streamable HTTP) with `read`/`deploy`/`admin` profiles,
  `/llms.txt`, `stratus mcp-config`, resources (applications, environments,
  usage API/series/spikes, tokens, approvals, organizations, audit,
  notifications), and prompts (deploy, preview, usage review, approvals,
  token hygiene, fleet review, environment review, audit review, webhook
  failures).
- Audit rows store the reported client and can be filtered by it; audit
  subscriptions can filter by action, actor, and client.
- Retention jobs for usage, deliveries, and audit; generated interface,
  environment-variable, and changelog references.
- Versioned static docs site (`make docs-site`) with a per-release changelog
  and reproducible `stratus-docs-<version>.tar.gz` attached to chart and
  release packaging (loop 773).

## Verification

Every loop has a live record in `docs/07-m1-cluster-validation.md`. The final
state: staging runs deployment 249, 6 pods, 0 Jobs, 0 approvals, no queued
deployments, doctor green, health/`/llms.txt`/MCP 200, 7 tokens none expiring.

Tests at this point: **309 control-plane + 31 operator (460)**, MCP 7, CLI 5,
generated client 5; 360 REST operations and 290 MCP tools.

## Compatibility notes

- Action digests now include the body; approvals created before loop 668 are
  invalid and must be re-requested.
- Unknown application/environment slugs on usage and approvals return empty
  results (usage 404s); they are no longer treated as "no filter".
- `X-Stratus-Confirm` no longer bypasses `require_approval`.
- `allowed_clients`/`allowed_ips` reject requests missing the corresponding
  header/address when set.
- Token budgets/rate windows and API usage buckets are now concurrency-safe
  (transaction-locked admission and upsert on a unique bucket index; migration
  `2027_03_19` dedupes existing buckets). Concurrent requests no longer lose
  budget increments or duplicate usage rows; response shapes are unchanged.
- The audit `client` column and usage `environment_id` were added; old rows
  have nulls.

## Not in this pass

- Published multi-arch images and a cold install on a real host.
- Zot/BuildKit in the install path, keyless cosign, multi-node HA, real DNS-01.
- Per-application webhook URLs for approvals (organization URL today).
