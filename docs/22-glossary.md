# Glossary

- **Active deployment** — the newest queued/running deployment for an
  environment; only one is allowed at a time.
- **Agent** — an external client acting with `actor=agent`. It gets the effect
  gate, approval requirements, and no decision rights.
- **Allowed clients** — `allowed_clients` patterns on a token; exact names or
  `prefix/*`. A pinned token rejects missing `X-Stratus-Client`.
- **Allowed IPs** — `allowed_ips` addresses/CIDRs on a token; other callers get
  `403 token_ip_not_allowed`.
- **API token** — hashed bearer credential with scopes, bindings, budgets,
  pins, expiry, and an actor kind.
- **Approval** — a digest-bound, expiring, single-use decision request for a
  deployment or a destructive action.
- **Approval link** — the HMAC-signed `/a/{id}?signature=...` page that works
  without a login; decisions are attributed to `approval-link`.
- **Audit event** — an append-only record of actor, action, subject, metadata,
  IP, user agent, client, and time.
- **Audit subscription** — an org webhook filtered by action, actor, and client
  with its own secret.
- **Backup retention** — number of database backup artifacts kept per resource.
- **Body-bound digest** — `sha256(method|path|body)` that makes an action
  approval valid only for the exact payload.
- **Budget** — a request allowance: per-token lifetime (`budget_requests`) or
  per-organization rolling 30 days (`api_request_budget`).
- **Capability** — the scope rung a token holds: `read`, `deploy`, `manage`, or
  `admin` (`write` is legacy admin).
- **Canary** — a weighted/header-routed slice of traffic used before a full
  rollout.
- **CR** — a Kubernetes custom resource (`Environment`, `Database`, `Cache`,
  `Queue`, `Domain`, `Preview`, `Reverb`, …).
- **Delivery log** — `notification_deliveries`, the stored payload/status/
  attempts history used by retry and inspection.
- **Digest** — a hash binding an approval to an artifact: image+commit for
  deployments, method/path/body for actions.
- **Dry run** — a request asking for the server's plan without executing;
  `X-Stratus-Dry-Run` or a native `dry_run` input.
- **Effect gate** — the server-side destructive classifier plus confirm/dry-run/
  approval enforcement.
- **Environment** — a deploy target (production, staging, preview) with
  replicas, env vars, resources, hosts, and policies.
- **Fleet** — the set of tokens, clients, and agents operating an
  organization; summarized by `stratus fleet` and the dashboard card.
- **Gateway** — the edge proxy for host routing, TLS, auth, caching, rate
  limits, wake, and metrics.
- **Idempotency key** — a client-supplied key that deduplicates retried
  mutations.
- **Live usage** — usage derived from CRs right now, vs. stored hourly buckets.
- **Managed resource** — a database, cache, queue, bucket, or Reverb instance
  provisioned and reconciled by Stratus.
- **MCP profile** — `read`, `deploy`, or `admin`; filters tool discovery only.
- **Metrics sample** — a periodic CPU/memory/queue/traffic observation used for
  charts, alerts, and autoscaling.
- **Notification URL** — the organization webhook receiving approval, budget,
  spike, expiry, and test events.
- **Operator** — the per-cluster Rust controller reconciling CRs.
- **Preview** — a per-pull-request environment with an optional database
  branch and TTL.
- **Principal** — the actor behind a credential: a user or an agent token.
- **Quota** — an organization cap on applications/environments/databases/
  caches/queues/previews or compute/storage/worker seconds.
- **Rate limit** — the per-token fixed minute window (default 600) with
  `retry-after`; a token can override it.
- **Release** — a succeeded deployment available for rollback/retry.
- **Retention** — scheduled pruning for audit, usage buckets, deliveries,
  previews, deployments, and backups.
- **Rotation** — issuing a new token secret while the old hash remains valid for
  the grace window.
- **Scope binding** — the organization/application/environment limits on a
  token.
- **Scale to zero** — sleeping an idle environment; the gateway wakes it on
  request.
- **Sealed value** — an AES-256-GCM encrypted value at rest (release
  snapshots, kubeconfigs, secrets, webhook secrets).
- **Signed link** — an HMAC capability URL (approval decisions, audit
  downloads).
- **Spike** — a token whose 24h API usage is at least the configured multiple
  of its prior weekly baseline.
- **Staged config** — environment variables/secrets/resources prepared for the
  next deploy rather than applied immediately.
- **Tenant app** — a customer application deployed by Stratus (Siren is the
  fixture).
- **Usage bucket** — one hourly row of resource or API usage.
- **Webhook** — an outbound HTTP event (approvals, usage, budgets, expiry,
  audit) optionally HMAC-signed and retried.
