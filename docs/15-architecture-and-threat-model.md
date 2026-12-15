# Architecture and threat model

> Snapshot after loop 693. This is the system-level view behind ADR-0005
> (control plane in Laravel Rust), ADR-0010 (agent-first interface), and the
> runbooks in `docs/13` and `docs/14`.

## 1. Planes

```
browser / CLI / MCP / agents
            │  HTTPS + bearer token (or dashboard session)
            ▼
   ┌─────────────────────────┐        ┌─────────────────────────┐
   │ Control plane           │  CRDs  │ Operator (per cluster)  │
   │ Laravel Rust            ├───────►│ kube-rs                 │
   │ API, Inertia, jobs,     │        │ Deployments, Services,  │
   │ scheduler, approvals,   │        │ PVCs, CronJobs, Secrets │
   │ usage, audit, webhooks  │        └───────────┬─────────────┘
   └───────┬─────────────────┘                    │
           │ Postgres / Valkey / Reverb           ▼
           │                            ┌─────────────────────────┐
           │                            │ Tenant workloads        │
           │                            │ isolated pods, no host  │
           │                            │ mounts of control data  │
           │                            └─────────────────────────┘
           ▼
   ┌─────────────────────────┐
   │ Edge gateway            │  host routing, TLS, auth, cache,
   │ axum/hyper              │  rate limits, wake proxy, metrics
   └─────────────────────────┘
```

- The control plane is the only writer of CRs and the only issuer of API
  tokens. It never runs tenant code (ADR-0003); builds and workloads run in
  isolated pods/Jobs.
- The operator reconciles one cluster; a second cluster runs a second operator
  with the same sealing key. Applications pick a cluster; environment,
  secrets, commands, and deploy Jobs route there.
- The gateway is data-plane only: it reads routes/certs from CRs and the
  registry, and never talks to Postgres.
- Managed Databases/caches/queues are CRs reconciled by the operator or the
  resource manager; backups and restores are Jobs.

## 2. Request path

1. TLS terminates at the gateway (or ingress); host routing matches an
   Environment/Preview/Domain CR.
2. Optional basic auth, rate limit, blocked paths, body limit, cache lookup,
   security headers, HTTPS redirect.
3. A miss forwards to the environment Service; scale-to-zero wakes on demand.
4. Reverb WebSockets are pinned to one pod for presence; broadcasts fan out
   for the dashboard.

## 3. Control-plane request path

1. `require_api_token` (when enabled) hashes the bearer and accepts the current
   or rotated-out hash within the grace window.
2. Organization IP allowlist, token IP pin, capability rung, per-token budget,
   organization 30-day budget, and the per-token minute window are enforced
   before the handler. Rate-limit and metering happen before the effect gate so
   approval `202`s still cost budget.
3. The destructive classifier runs for every request. Agents must confirm,
   dry-run, or hold an approved action request; agents with `require_approval`
   always need the approved request (confirm is not a bypass).
4. Approved action requests are checked against `sha256(method|path|body)`,
   expiry, status, and single use; using one writes `approval.consumed` under
   the executing token's actor.
5. The handler runs inside token scopes (organization/application/environment)
   and the audit actor/client context.
6. Every admitted request increments the hourly usage bucket for its token,
   client, and actor.

Dashboard routes use a session (password, OIDC, or SAML). Signed `/a/{id}`
links are public and CSRF-exempt because the HMAC over the approval id and
digest is the capability; decisions are attributed to `approval-link`.

## 4. Data and secrets

| Data | At rest | Notes |
| --- | --- | --- |
| App/env config, staged config, release snapshots | Postgres, sealed fields (AES-256-GCM) | Never returned unmasked |
| Kubernetes Secrets (env secrets, org secrets, kubeconfigs) | Kubernetes Secret, sealed values | Operator unseals only in the target cluster |
| API tokens | SHA-256 hash | Plaintext shown once; rotation overlap |
| Webhook signing secrets | Organization row, sealed | Write-only; platform env fallback |
| Audit log | Postgres, 90-day default retention | Integrity checkpoints and verification |
| Usage buckets | Postgres, 90-day default retention | Hourly; prune task |
| Notification deliveries | Postgres, 30-day default retention | Stored payload for retries; secret sealed |

Encryption keys live in the sealing key file (`STRATUS_SECRET_KEY_FILE`,
`/tmp/stratus-key` in dev); rotate with `maintenance:reseal-secrets` following
`docs/36-operations-runbook.md` section 7.

## 5. Agent threat model

Assets: tenant workloads, org secrets, tokens, approvals, spend, audit trail.

| Threat | Mitigation |
| --- | --- |
| Stolen token | Expiry, rotation overlap, client pin, IP pin, scopes, budgets, per-minute limits, revocation |
| Prompt-injected agent runs destructive work | Server-side effect classification, confirm/dry-run, `require_approval`, body-bound one-shot approvals, agents cannot decide |
| Approval replay or payload swap | Digest over method/path/body, digest recheck at retry, single use, expiry |
| Approval-link forwarding | HMAC includes id+digest; expiry and single use; no session needed |
| Runaway spend | Per-token lifetime budget, per-org 30-day budget, warnings, metering on `202`s |
| Silent fleet behavior | Audit rows with actor/client/IP, usage report/series/spikes, `stratus://audit`/`tokens` resources |
| Spoofed client identity | Client pin is server-enforced; attribution is self-reported but pinned where it matters |
| Webhook forgery | HMAC per organization or platform secret, retries with delivery history |
| Tenant code reaching control data | No tenant code on the control plane; builds/workloads isolated; cluster-scoped operators |

Out of scope today: a compromised control-plane node (it holds the sealing key
and DB credentials), a malicious cluster admin, and supply-chain compromise of
the images (cosign is planned but keyless signing needs OIDC).

## 6. Failure domains

- Control plane down: existing workloads keep serving; no deploys, approvals,
  or API.
- Operator down: CRs queue; reconciliation resumes on restart.
- Gateway down: traffic stops (per-cluster gateway; multi-cluster apps pick
  their cluster's edge).
- Postgres down: control plane unavailable; workloads unaffected.
- Valkey down: queues/cache features degrade; the control plane falls back to
  database queue where configured.
- Webhook endpoint down: events retry three times, then stay in delivery
  history for manual redelivery; request paths never block on webhooks.

## 7. Extension points

- Runtime specs under `packages/runtime-specs/` (v0.1: Laravel Rust only).
- CRDs and the operator for new resource kinds.
- Gateway route/TLS configuration via CRs.
- Agent interfaces: JSON:API, OpenAPI, CLI, MCP tools/resources/prompts.
  Stratus itself does not embed an LLM agent.
