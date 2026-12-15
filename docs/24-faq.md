# FAQ

**Is Stratus a managed service?**
No. It is Apache-2.0 software you run on your own Kubernetes cluster (k3s or
any conformant cluster). You own the data plane and the credentials.

**Does Stratus include an AI agent?**
No. It is the substrate for external agents (coding agents, chat agents, CI).
It exposes HTTP, CLI, and MCP with scoped credentials; there is no Stratus-owned
deploy doctor, incident agent, or background reasoner.

**Which runtime is supported?**
v0.1 is Laravel Rust only. Other runtimes are future runtime specs.

**How do agents authenticate?**
Scoped API tokens (`STRATUS_TOKEN`) with `actor=human|agent`, capability
scopes, optional bindings, budgets, client/IP pins, and expiry. Remote MCP uses
`Authorization: Bearer` per request.

**Why did my destructive call return 428?**
An agent must confirm (`X-Stratus-Confirm: true`), ask for a dry run
(`X-Stratus-Dry-Run: true`), or use an approved action request. A token with
`require_approval` always needs the approved request; confirm does not bypass.

**Why did I get 202 approval_required?**
The call created a pending approval. A human must decide it (dashboard, CLI,
or signed link), then retry the exact same method/path/body with
`X-Stratus-Approval: <id>` / `--approval <id>` / `_approval`.

**Why 409 approval_mismatch?**
The retry changed the body or path, or the approval was for a different
artifact. Request a new approval.

**Can an agent approve its own request?**
No. Decision routes reject `actor=agent` tokens (`403 agent_cannot_decide`).

**Where do signed links come from?**
`stratus approval-show <id>`, the dashboard, approval emails, and webhooks. The
link (`/a/{id}?signature=...`) works without a login; the HMAC is the
capability.

**How is spend measured?**
Every admitted API request increments an hourly bucket per token/client/actor/
environment. Reports give shares and optional cost; budgets cap lifetime and
rolling 30-day requests; approval `202`s count.

**Why do usage totals move between reads?**
The request that reads the report is itself metered. Small deltas are expected.

**How do I see who did what?**
Dashboard landing card, `/usage`, `stratus fleet`, audit rows with client/IP,
`GET /notifications` for webhook deliveries, and the MCP review prompts.

**How are webhooks secured?**
Per-organization sealed `webhook_secret` (or `STRATUS_WEBHOOK_SECRET` fallback)
signs bodies with `X-Stratus-Signature: sha256=...`. Deliveries retry three
times and are stored for inspection/redelivery.

**What happens when the control plane is down?**
Existing workloads keep serving; deploys, approvals, and API calls stop.
Operator reconciliation resumes on restart; the gateway is data-plane only.

**Can I run more than one cluster?**
Yes. Register a cluster (sealed kubeconfig), run a second operator with the
same sealing key, and choose the cluster per application. Managed
resources/previews are local-only unless routed.

**Is HA supported?**
Not yet. Multi-node HA needs additional nodes and a Postgres HA operator; see
the launch checklist.

**Where are secrets stored?**
Env/org secrets and kubeconfigs in Kubernetes Secrets; staged config, snapshots,
and webhook secrets sealed with AES-256-GCM in Postgres. Rotate with
`maintenance:reseal-secrets`.

**I am locked out of every admin account. What now?**
Use the break-glass procedure in `docs/36` section 6: an offline unbound admin
token via the CLI, the shared dashboard password from the chart Secret, or
direct database recovery. Reset passwords revoke existing sessions.

**How do I back up the control plane?**
Back up its Postgres and sealing key together. Tenant database backups are a
separate resource feature.

**Why did my deploy stop at awaiting_approval?**
The environment requires approval. A human approves the deployment approval and
the rollout starts; do not poll the queued row.

**How do I rotate a token?**
`stratus token-rotate <id>`: the old hash works for the grace window (default
24h). Switch clients before it ends. A daily task prunes expired old hashes.

**How do I make a token stricter?**
`stratus token-update <id> --allowed-clients ... --allowed-ips ... --rate-limit
... --expires-in-days ...` (and `--require-approval`). Bindings/actor are
immutable; mint a new token to change them.

**What is the difference between read/deploy/manage/admin?**
A rung includes everything below it. Reads need `read`; deploy/rollback/restart
need `deploy`; most mutations need `manage`; destructive actions, credentials,
clusters, approvals, and maintenance need `admin`.

**Why 429?**
Three cases: token lifetime budget (`budget_exhausted`), organization 30-day
budget (`organization_budget_exhausted`), or the minute window
(`x-ratelimit-*`, `retry-after`).

**Where are the docs for agents?**
`/llms.txt`, `docs/13-agent-quickstart.md`, `docs/14-agent-fleet-operations.md`,
`docs/21-agent-workflow-cookbook.md`, and `docs/16-interface-reference.md`.

**How do I contribute?**
Read `AGENTS.md`, the ADRs, and `docs/20-testing-and-verification.md`; every
change needs tests and a live loop record in `docs/07`.
