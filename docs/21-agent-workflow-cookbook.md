# Agent workflow cookbook

> Copy-paste recipes for external agents. Conventions: `$API` is the control
> plane (e.g. `http://127.0.0.1:8000`), `$TOKEN` is a scoped bearer token, and
> every call sends `X-Stratus-Client: <name>/<version>`.

## 1. Mint a fleet token

```sh
curl -s -X POST "$API/api/tokens" \
  -H "Authorization: Bearer $ADMIN" -H 'Content-Type: application/json' \
  -d '{
    "name": "fleet-a",
    "scopes": ["deploy"],
    "application": "siren",
    "actor": "agent",
    "expires_in_days": 14,
    "budget_requests": 2000,
    "allowed_clients": "stratus-cli/*,stratus-mcp/*",
    "allowed_ips": "203.0.113.0/24"
  }'
```

The response contains the plaintext once. Keep it in the agent's secret store;
do not write it to logs.

## 2. Deploy, following progress

```sh
stratus deploy staging --image siren:linux
```

Stops on `awaiting_approval` with the approval id; otherwise follows until
`succeeded`/`failed`.

## 3. Handle a destructive action that needs approval

```sh
curl -s -X DELETE "$API/api/applications/old-app" \
  -H "Authorization: Bearer $TOKEN" \
  -H "X-Stratus-Client: stratus-mcp/0.1.0" \
  -H "X-Stratus-Confirm: true"
# -> 202 {"code":"approval_required","approval_id":42,...}

# A human approves (dashboard, CLI, or signed link), then the agent retries:
stratus app-delete old-app --confirm --approval 42
# or MCP: delete_application {"application":"old-app","confirm":true,"_approval":42}
```

Changing the method, path, or body requires a new approval
(`409 approval_mismatch`). A used approval is `409 approval_consumed`.

## 4. Review pending approvals as a human

```sh
stratus approvals --status pending --kind action --application siren
stratus approval-decide 42 approve
stratus approval-bulk 42,43 approve
```

The dashboard inbox has the same filters, bulk actions, per-row Approve/Reject,
and the signed `/a/{id}` link works without a login.

## 5. Check fleet usage

```sh
stratus fleet --days 1
stratus usage-api --days 7 --application siren --environment staging --actor agent
stratus usage-api-series --days 30 --output series.csv
stratus usage-api-spikes --days 7
```

API equivalents: `/api/usage/api`, `/api/usage/api/series`,
`/api/usage/api/spikes` (add `organization`, `application`, `environment`,
`token`, `client`, `actor`). Request costs appear when
`STRATUS_API_COST_MICROS_PER_1K_REQUESTS` is set; resource costs use the
`STRATUS_{COMPUTE,SCHEDULER,QUEUE,DATABASE,CACHE}_COST_MICROS_*` rates and
show up in usage totals, the dashboard, and CSV exports.

## 6. Investigate denials and webhook failures

```sh
stratus audit --action token.client_rejected --limit 20
stratus audit --client 'acme-bot/*'
stratus notification-deliveries --status failed --limit 20
```

MCP: `stratus://audit`, `stratus://notifications`, prompts `review_audit` and
`review_webhook_failures`.

## 7. Configure and test a webhook

```sh
stratus org-update local --notification-url https://example.com/hook \
  --webhook-secret 'shared-secret'
stratus org-webhook-test local
```

Every delivery carries `X-Stratus-Event`, and when a secret is set,
`X-Stratus-Signature: sha256=<hmac>`. Failed deliveries retry three times and
stay in `/api/notifications` for redelivery.

## 8. Update a token without rotating

```sh
stratus token-update 12 --scopes deploy --budget 5000 \
  --allowed-clients 'stratus-cli/*' --rate-limit 120 --expires-in-days 30
stratus token-update 12 --no-require-approval
stratus token-update 12 --allowed-ips ''      # clear the IP pin
```

`budget_requests` resets the spent counter; `expires_in_days 0` clears expiry.

## 9. Rotate safely

```sh
stratus token-rotate 12
```

The old hash keeps working for `STRATUS_TOKEN_ROTATION_GRACE_HOURS` (default
24); switch the agent before the overlap ends. A daily prune clears it.

## 10. Deploy approval flow

```sh
# Admin enables approval on the environment
stratus env-update staging --require-approval
# Agent deploys -> deployment queued awaiting approval
stratus deploy staging --image siren:linux   # exits with the approval id
# Human approves; the rollout starts
stratus approval-decide 44 approve
```

## 11. MCP setup

```sh
stratus mcp-config claude   # or codex, cursor, opencode, json
```

Use `STRATUS_MCP_PROFILE=read|deploy|admin` to filter discovery. Enforcement
still comes from scopes, effect gates, budgets, approvals, and pins.

## 12. Housekeeping

```sh
stratus usage:prune            # via console; or POST a maintenance trigger
stratus notifications:prune    # console
stratus approvals:remind       # console
```

Retention defaults: `STRATUS_USAGE_RETENTION_DAYS` (90),
`STRATUS_NOTIFICATION_RETENTION_DAYS` (30), `STRATUS_AUDIT_RETENTION_DAYS` (90).
Organizations can pick a `retention_tier` (`standard` 30d, `extended` 90d,
`compliance` 365d) or set explicit `audit_retention_days` /
`usage_retention_days`, capped by `STRATUS_AUDIT_RETENTION_MAX_DAYS` and
`STRATUS_USAGE_RETENTION_MAX_DAYS` (365).
