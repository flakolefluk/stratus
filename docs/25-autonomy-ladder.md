# Agent autonomy ladder

> ADR-0010 defines levels L0-L4. This page turns them into concrete Stratus
> policy, so a fleet owner can choose how much a class of agents may do.

## L0 — read only

**Policy:** `scopes=["read"]`; no destructive paths; no clients pinned.
**Use:** status, logs, metrics, usage, audit, docs.
**MCP:** `read` profile.
**Examples:** `stratus status`, `stratus usage-api`, `get_environment_status`,
`list_deployments`.

## L1 — deploy to known environments

**Policy:** `scopes=["deploy"]`, application bound, `allowed_clients` and
`allowed_ips` set, short expiry, request budget.
**Use:** CI and coding agents shipping to staging/previews.
**Examples:** `deploy`, `rollback`, `restart`, env var updates.
**Guardrails:** budget + per-minute limit; no tokens/admin surfaces; deployment
approvals on protected environments.

## L2 — manage an application

**Policy:** `scopes=["manage"]`, application bound, client/IP pins, budget.
**Use:** an agent that also creates environments, caches, queues, domains,
routes, and config.
**Guardrails:** destructive actions still hit the effect gate; consider
`require_approval` for the destructive subset.

## L3 — supervised destructive work

**Policy:** `scopes=["admin"]` **plus** `actor=agent` and
`require_approval=true`; application/env bound; `allowed_clients`/`allowed_ips`.
**Use:** an agent that must delete/recreate resources or change tokens after a
human decision.
**Guardrails:** every destructive call returns `202 approval_required`; the
approval is body-bound, expiring, single-use; the agent cannot decide; retry
with `--approval`/`_approval`; consumption is audited.

## L4 — fleet operator (still human-supervised)

**Policy:** multiple tokens per fleet, each at L1-L3; organization token for
fleet-wide reads; `stratus fleet`/usage/spikes; webhooks into the team's
incident channel.
**Use:** an orchestrator that spawns per-task tokens, monitors spend, and
escalates.
**Guardrails:** org budgets and warnings, token budgets, spikes, audit client
filter, approval webhooks, expiry alerts; an L4 orchestrator never needs a human
token.

## Choosing a level

| Question | If yes |
| --- | --- |
| Does the agent only read? | L0 |
| Does it ship code to known environments? | L1 |
| Does it shape environments/resources? | L2 |
| Does it delete or change credentials? | L3 (+ approvals) |
| Does it spawn other agents or watch spend? | L4 (orchestrator) |

## Anti-patterns

- Giving a coding agent `admin` without `require_approval` "to avoid friction".
- Sharing one long-lived token across unrelated fleets.
- Leaving `allowed_clients`/`allowed_ips` empty for a CI token.
- Letting an agent hold an org-wide token for app-scoped work.
- Treating the confirm header as an approval; it is not.
- Retrying an approved action with a different payload.
- Ignoring `429`/budget warnings until the fleet stops.

## Checklist for a new fleet

1. Pick the level and write it down.
2. Mint one token per fleet with the matching scopes and bindings.
3. Pin clients and IPs; set expiry and budget.
4. Enable `require_approval` for L3 (and optionally L2).
5. Point the organization webhook at the team channel; test it.
6. Add `X-Stratus-Client` and start at L0/L1 to verify attribution.
7. Watch `stratus fleet`/spikes for a week before raising the level.
8. Rotate before expiry; review stale/unused tokens.
