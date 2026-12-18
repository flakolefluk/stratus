# Agent quickstart

Stratus is agent-first: **your** AI agent can take an application from a
repository to a running environment, inspect it, and roll it back. Stratus does
not embed or run an agent of its own; it provides the interface, policy, and
boundaries. Coding agents are the first audience; chat agents and headless CI
agents use the same interface and security model (ADR-0010).

## 1. Get a token

- Dashboard → **Tokens** → create a token with **Actor: Agent**, scoped to the
  organization, application, or environment the agent should manage.
- Or `stratus token-create --name agent --actor agent --scopes read,deploy
  --budget 5000`.
- Scopes are a ladder: `read` < `deploy` (deploy, rollback, restart, commands)
  < `manage` (configuration and resource writes) < `admin` (deletes, tokens,
  roles, members, clusters). `write` is the legacy full credential.
- `--budget` caps lifetime requests; past it the API returns `429
  budget_exhausted`. Tokens can expire; use a short lifetime for agents.
- The CLI and MCP server identify themselves (`stratus-cli/<version>`,
  `stratus-mcp/<version>`) via `X-Stratus-Client`; custom agents can send the
  same header so tokens and audit rows show where a call came from.
- Organization budgets cap all org-scoped tokens together (30-day window);
  past the cap the API returns `429 organization_budget_exhausted`. Check the
  organization's usage before a long agent run.
- `--require-approval` turns destructive actions into decision requests: the
  call returns `202` with an `approval_id`, and after a human approves it the
  agent retries the identical request with `X-Stratus-Approval: <id>`. Each
  approval runs once.

Send it as `Authorization: Bearer <token>`; never put a token in a URL.

## 2. Connect the agent

Remote MCP (Streamable HTTP) is the preferred interface. A fresh install from
the chart deploys the MCP server (`stratus/mcp`) and routes
`https://<console host>/mcp` through the console ingress; `/llms.txt` on the
control plane reports the live URL (override with `STRATUS_MCP_URL` or disable
the server with `mcp.enabled=false`, `mcp.profile`, and
`mcp.allowedOrigins` chart values). Print the snippet for your client instead
of copying it by hand:

```sh
stratus mcp-config --client claude --profile deploy
stratus mcp-config --client cursor
stratus mcp-config --client opencode --url https://cloud.example.com/mcp
```

Claude Code form:

```sh
# Claude Code
claude mcp add --transport http stratus https://cloud.example.com/mcp \
  --header "Authorization: Bearer $STRATUS_TOKEN"
```

```json
{
  "mcpServers": {
    "stratus": {
      "type": "http",
      "url": "https://cloud.example.com/mcp",
      "headers": { "Authorization": "Bearer <token>" }
    }
  }
}
```

Start the server with a curated catalog when the client should not see every
tool: `--profile read`, `--profile deploy`, or `--profile admin` (default).
`read` exposes read-only tools; `deploy` adds deploy/rollback/restart/cancel/
commands/canary plus preview creation. Profiles are a catalog filter, not a
permission system: token scopes, budgets, and the destructive gate still apply.

Codex CLI: `codex mcp add stratus --url https://cloud.example.com/mcp` and
complete the bearer setup it prompts for. Cursor, OpenCode, and other MCP
clients accept the JSON form above (OpenCode uses `"mcp": { "stratus": { "type":
"remote", "url": ... } }`).

`GET /llms.txt` on the control plane returns the same discovery information
plus the live MCP URL. API-only agents can use the JSON API at `/api` and the
OpenAPI document at `/docs/openapi.yaml`.

## 3. Deploy

A safe first loop:

1. `list_applications` — see what exists.
2. `create_application` with name, slug, and repository (`owner/name`).
3. `create_environment` with the application, branch, image, and host.
4. `deploy`, then `logs` / `get_environment_status` until ready.
5. `create_preview` for changes that should be reviewed first.
6. `rollback_environment` if the new release is wrong.

Production environments can require approval. A deployment then returns
`awaiting_approval` with an `approval_id`, the artifact `approval_digest`, and
an expiry. The agent should report that state instead of retrying. The approver
can decide from the dashboard or the signed email link (no login needed on
mobile); they can approve, reject, amend (request changes), or ask a question; a decision is
bound to the digest, so a different release needs a new request. Approvals
expire (`STRATUS_APPROVAL_TTL_HOURS`, default 48) and then cancel the
deployment. Approval requests also appear on the dashboard and in the
application's notification email; agent action requests follow the same flow.

## 4. Safety

- **Destructive tools** (`delete_*`, `prune_*`, `purge_*`, `cleanup_*`,
  `terminate_*`, `reset_*`) require `confirm: true`. Call with
  `dry_run: true` first to see exactly what would run.
- **An agent cannot mint a human token.** Token creation by an agent
  principal always produces another `agent` token, so the gate cannot be
  stepped around.
- **Approval instead of confirmation.** A token created with
  `--require-approval` gets a `202 approval_required` (with `approval_id` and
  digest) instead of a `428`; retry with `X-Stratus-Approval` after a human
  decides. Do not create a second request; the same pending one is reused.
- **The control plane enforces it.** An agent token that sends a destructive
  request (including a raw `DELETE` over the JSON API) gets `428` with a plan
  unless it sends `X-Stratus-Confirm: true`; `X-Stratus-Dry-Run: true` returns
  a `200` plan and does nothing. Driving the CLI as an agent? Pass `--yes`
  (or set `STRATUS_CONFIRM=true`); `STRATUS_DRY_RUN=true` asks for a plan.
- **Secrets are write-only.** Set them with `set_env_secret`; the API masks
  them and reveal is a human capability. Never ask for a value in chat.
- **Read before write.** Use list/get tools and `logs` to build context; do not
  guess resource names.
- **One change at a time.** Deploy, observe, then continue. Do not batch
  destructive changes.
- **Errors are explicit.** Tool results carry `isError: true` and a message
  that says what failed; surface it rather than retrying blindly.

## 5. What agents cannot do

- **Decide approvals.** Approving, rejecting, amending, or asking a question
  on an action or deployment approval is a human capability (dashboard, signed
  email link, or a human token via `stratus approval-decide`). An agent token
  calling the decision endpoint gets `403`. Agents can request an approval,
  list/inspect them, and retry with `X-Stratus-Approval` after a human decides.
- **Mint a human token.** Token creation by an agent principal always creates
  another `agent` token, so the destructive gate cannot be stepped around.
- **Read or print secrets.** Secrets are write-only; revealing them is a human
  capability.
- **Bypass the control-plane gate.** Scopes (`read` < `deploy` < `manage` <
  `admin`), per-token budgets, organization budgets, rate limits, client/IP
  pins, token expiry, the destructive `confirm`/`X-Stratus-Confirm` gate, and
  body-bound one-shot approvals are enforced server-side for every interface
  (JSON API, CLI, MCP, Terraform). A `dry_run` really executes nothing.

Implemented and available to agents: scoped/budgeted/expiring agent tokens,
per-token rate limits, client and IP allowlists, rotation overlap, destructive
`dry_run`/`confirm` gates, one-shot body-bound action approvals (
`--require-approval`) and deployment approvals, approval signed email links and
per-row/bulk dashboard decisions, MCP profiles (`read`, `deploy`, `admin`),
usage attribution with fleet/env/application/actor/CSV/spike/cost views,
organization API budgets and warnings, and retrying signed webhooks for
approvals, budgets, usage spikes, token expiry, and route/queue alerts.

## Troubleshooting

| Symptom | Check |
|---|---|
| 401 from `/mcp` | Missing, expired, or wrong token |
| 403 from `/mcp` | Browser Origin not in `STRATUS_MCP_ALLOWED_ORIGINS` |
| `method not found` | Client speaks an older MCP version; the server is `2025-06-18` |
| Tool returns `isError` | Read the message; destructive tools need `confirm: true` |
| Deployment stays pending | The environment requires approval |
