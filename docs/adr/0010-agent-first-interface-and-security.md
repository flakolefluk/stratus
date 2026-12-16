# ADR-0010: Agent-first interface and security model

> Status: Accepted. Date: 2026-12-13.

## Context

Stratus already exposes everything through a JSON:API with an OpenAPI schema,
a CLI, and a stdio MCP server (**281 tools**). Tokens are scoped to an
organization, application, or environment and expire; environments support
`requireApproval`; secrets are masked and reveal is audited; org quotas and API
rate limits exist.

Agents are becoming the first interface for people who are not infrastructure
engineers. Research on MCP deployments, human approval workflows, and agent
experience points to the same gaps:

- **Transport.** MCP is stdio-only. Hosted and chat agents need a remote
  endpoint with proper authorization.
- **Identity.** Tokens have only `read,write`; there is no actor kind, no
  delegation model, and no per-task lifetime.
- **Safety.** A tool's read/destructive label is not a security boundary, and
  nothing stops an agent from calling a destructive tool without a human
  decision bound to the exact action.
- **Approval integrity.** Confirmation fields the model writes, or forms a
  client can auto-answer, are guardrails at best. Approvals must be rendered
  from the real call, bound to it (method, path, and body), and expire.
- **Spend.** Quotas are per organization, not per agent/token, and nothing
  attributes API consumption to the fleet that caused it. Loop 650 adds hourly
  per-token/per-client API request buckets so agents can be compared and
  charged; infrastructure usage stays attributed to applications.
- **Attribution and discovery.** Audit rows do not identify the agent, client,
  or MCP session, and there is no agent-facing documentation.

The market is not split cleanly between "coding agents" and "autonomous
fleets": coding agents run headless in CI, chat agents act unattended after a
prompt, and enterprise buyers will run incident/ops agents. The architecture
must not assume a human is present for every step.

## Decision

**Stratus is agent-first: agents are first-class principals, supervised by
default and delegable by policy.** Coding agents are the beachhead, not a
separate product tier.

Stratus is the substrate, not the agent: it does not host or embed an LLM
agent. Every autonomy level below belongs to an **external** agent acting with
a scoped token — the customer's Claude Code, Codex, Cursor, chat agent, or CI
job. There is no Stratus-owned deploy doctor, incident responder, or background
reasoner in this design.

### 1. Agent-as-principal

Every token records:

- **actor kind**: `human`, `agent`, or `ci`;
- **binding**: organization, optional application, optional environment;
- **scopes**: `read`, `deploy`, `manage`, `admin` (additive, default `read`);
- **lifetime**: short TTL for agent tokens; refresh via delegation;
- **budget**: deployment/build/resource limits per token and organization.

Humans and agents use the same authorization checks. There is no privileged
agent path and no second, weaker API; the one deliberate asymmetry is that
approval decisions reject `actor=agent` tokens, because an approval exists for
a person to decide.

### 2. Autonomy ladder

| Level | Capability | Default |
|---|---|---|
| L0 read | status, logs, metrics, docs | all tokens |
| L1 preview | create app/env, preview deploy | coding and chat agents |
| L2 ship | production deploy, migrations, env changes | approval, or policy opt-in |
| L3 operate | restart, scale, rollback, rotate secrets | named service tokens |
| L4 autonomy | scheduled/incident actions within rule gates and budget | opt-in, audited |

### 3. Interfaces

- **Remote MCP** over Streamable HTTP at `/mcp`, plus the existing stdio
  server for local clients.
- **Curated workflow tools** (`deploy_from_repo`, `promote_to_production`,
  `diagnose_deployment`, `rollback`, `provision_database`, `share_preview`)
  on top of CRUD; the raw catalog is exposed as tool **profiles**
  (`read`, `deploy`, `admin`) rather than 281 undifferentiated tools.
- JSON:API, CLI, Terraform, and GitOps stay first-class. Agent tooling is a
  client of the same API.

### 4. Authorization

- Bearer tokens first; OAuth 2.1 (PKCE, RFC 8707 resource indicators,
  RFC 9728 protected-resource metadata, CIMD client identity) follows in the
  same endpoint. Dashboard sessions are never reused for agents.
- Tokens are audience-bound to the MCP server and never forwarded to another
  service.
- The MCP server validates the token on every request; it does not trust a
  session id as authentication.

### 5. Effect-based gates (server-side)

The server, not the model, decides what needs a gate:

| Effect | Default |
|---|---|
| read, contained | no gate; audited |
| internal write, reversible | no gate; visible in history |
| internal write, irreversible | gate, with an undo window where possible |
| external/customer-visible | gate, always |
| scope escalation | gate with step-up authentication |

Tool annotations are hints for selection only. The MCP specification says
annotations are untrusted unless the server is trusted; enforcement lives in
the control plane.

### 6. Approval workflow

- The request is **rendered from the real call** by the component that will
  execute it, showing action, scope, consequence, reversibility, basis, and
  alternatives.
- The approved call is stored as a **canonical digest** and compared exactly
  at execution; a changed call goes back for approval.
- Pending requests are frozen while awaiting a decision.
- Decisions: **approve**, **approve with changes**, **request information**,
  **reject with a reason**. Approvals **expire** and never become standing
  grants outside a declared policy scope.
- Delivery is by a channel the agent cannot operate: the dashboard and a
  signed link (email first, chat/Slack later) with step-up authentication.
- Every decision records what was proposed, who decided, what changed, and
  what ran.

### 7. Secrets and data

- Agents can **write** secrets but never reveal them; reveal stays a human
  capability.
- Secrets never appear in tool results, dry-run output, approval payloads, or
  logs. Collection uses URL-mode flows outside the model.
- Tool results are minimized before entering model context.

### 8. Budgets, limits, and audit

- Per-token and per-org budgets for deployments, build minutes, and managed
  resources; exceeding a limit returns a typed, actionable error.
- Rate limits remain per token.
- Audit rows add actor kind, token id, client name, MCP session id, tool name,
  redacted arguments, approval id, and outcome; exportable for SIEM.

### 9. Discovery and experience

- `llms.txt`, an agent-facing tool catalog, markdown docs, and one-line setup
  for the major clients (Claude Code, Codex, Cursor, Copilot, OpenCode,
  ChatGPT, Claude.ai).
- Machine-readable errors: what failed, whether state changed, whether a retry
  is safe, and what input fixes it.
- `--dry-run` and `plan` for consequential actions.
- A preview-first default and one-call rollback for non-experts.

## Threat model

| Threat | Mitigation |
|---|---|
| Prompt injection via repos, logs, or tool results | Effect gates, no auto-approve, untrusted content narrows allowed actions, preview-first |
| Tool poisoning / rug pull | Stratus is the trusted server; version and hash tool schemas; clients re-consent on change |
| Confused deputy | Audience-bound tokens, per-token scopes, no token passthrough |
| Loopjacking (render or substitute after approval) | Canonical render, digest binding, frozen pending state, exact compare at execution |
| Approval laundering (side effects) | Show what the call sets off; actions with further effects get their own gate |
| Residual authority | Expiring approvals, no standing grants outside policy, fresh decision per task |
| Secret exfiltration | Write-only secrets, redaction, no reveal, egress policies |
| Runaway spend/compute | Token and org budgets, quotas, rate limits, typed limit errors |
| Cross-tenant access | Org/app/env binding on every query and mutation |
| MCP server compromise | Least privilege, separate workload identity, no cluster-admin, audit |

## Consequences

Positive:

- One security model serves coding agents, chat agents, CI, and later fleets.
- Non-experts get a safe path: preview by default, approval for production,
  reversible changes, explained failures.
- Engineers keep the same API/CLI/Terraform surface; nothing is agent-only.
- The approval and audit records are usable by compliance and incident review.

Negative:

- Remote MCP and OAuth add a network surface that needs its own hardening and
  rate limits.
- Curated tool profiles mean maintaining more than one catalog view.
- Effect classification requires per-tool review and tests; it is not
  inferable from HTTP verbs.
- Budgets require metering that does not exist yet for build minutes.

## Open questions

- Approval channel for the first slice: dashboard + signed email link
  (recommended) versus an existing chat integration.
- OAuth 2.1 timing: bearer-first with metadata, then OAuth in the same slice
  or the next one.
- Which tools belong in the default profile versus `admin`.
- Whether deploying MCP servers as first-class applications is v1 or later.

## Follow-up slices

1. ~~This ADR and the threat model.~~ (loop 634)
2. ~~Remote MCP (Streamable HTTP) with bearer auth~~ (loop 635); discovery and
   client setup remain.
3. Effect classification, dry-run, and confirmations across destructive tools.
   *Shipped: MCP annotations (636); control-plane classification, `428` +
   server-generated plans for `actor=agent` tokens, and `X-Stratus-Dry-Run`
   previews (638). An agent principal can only mint more agent tokens, so it
   cannot create a human credential to escape the gate.*
4. Agent tokens, scopes, budgets, and audit attribution.
5. Approval workflow with digest binding and signed links.
6. Non-expert quickstart, `llms.txt`, and the error catalog.

## Implementation status

Shipped and verified live between loops 634 and 688:

| Decision area | Implementation | Loops |
| --- | --- | --- |
| Remote MCP transport | Streamable HTTP at `POST /mcp`, per-request bearer, batches, Origin allowlist, `/healthz` | 635 |
| Discovery | `/llms.txt`, `docs/13-agent-quickstart.md`, `stratus mcp-config` | 637, 644 |
| Effect policy | Server-side classifier, dry-run plans, `X-Stratus-Confirm`, `428` for agents | 636, 638 |
| Agent identity | `actor=human|agent`, scopes `read/deploy/manage/admin`, `write` legacy admin | 638, 639 |
| Spend controls | Per-token lifetime budget, per-token minute limit, org rolling 30-day budget, warnings | 639, 657, 663, 645 |
| Approvals | Deployment digest, action digest (method/path/body), signed no-login links, expiry, approve/reject/amend/ask, approve-once, bulk decisions, reminders | 640, 641, 648, 651, 656, 664, 668 |
| Human-only decisions | Agent tokens rejected on decision routes with audit | 662 |
| Client/IP binding | `allowed_clients`, `allowed_ips`, rotation overlap | 649, 654, 688 |
| Attribution | Per-token/client hourly buckets, report, series, spikes, cost, CSV, audit client column, per-environment compute + environment-scoped requests with unattributed boundary | 646, 650, 653, 665, 674, 678, 772 |
| Tool exposure | MCP profiles, resources (`usage`, `environments`, `api`, `series`, `spikes`, `tokens`, `approvals`), prompts (`review_approvals`, `review_fleet_usage`, `review_token_hygiene`) | 642, 647, 658, 685, 772 |
| Notifications | Approval, reminder, budget, spike, token-expiry webhooks through a retrying delivery log with HMAC | 652, 660, 671, 684 |

Operational guidance lives in `docs/14-agent-fleet-operations.md`. Remaining
gaps are the publishing/HA/install items that are not agent-specific.
