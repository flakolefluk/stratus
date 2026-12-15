# Troubleshooting

> Symptom -> first checks -> fix. See `docs/24-faq.md` for the "why" answers,
> and `docs/36-operations-runbook.md` for rehearsed recovery procedures
> (Postgres/operator/gateway down, webhook endpoint down, disk full).

## Control plane

| Symptom | Check | Fix |
| --- | --- | --- |
| `/api/health` 500/503 | control-plane logs, Postgres/Valkey reachability | restore dependencies; restart from `apps/control-plane` |
| Dashboard login loops | `STRATUS_DASHBOARD_PASSWORD`, cookies, APP_KEY changed | clear cookies; use the configured password/key |
| CSRF 419 on a form | missing `_token`/`X-CSRF-TOKEN` | include the session token |
| Inertia page blank | built assets stale | `npm run build` in `apps/control-plane` |
| 401 missing/invalid token | token deleted/expired/rotated | use the current token; check the grace window |
| 429 rate/budget | `x-ratelimit-*`, `budget_*`, `organization_*` | back off or raise limits |
| 403 insufficient_scope | token capability vs route | `token-update --scopes` or use a narrower route |
| 403 client/IP pin | `allowed_clients`/`allowed_ips` | send header/call from the pinned address or clear the pin |

## Deployments

| Symptom | Check | Fix |
| --- | --- | --- |
| 409 deployment still queued | `GET /deployments?status=queued` | cancel the stuck row |
| awaiting_approval forever | environment `requireApproval`, approval inbox | human approves; the rollout starts |
| build fails | deploy Job logs, build cache, registry creds | fix source/creds; retry with the same key |
| pod crashloop | `kubectl logs`, readiness/liveness, env/secrets | fix config; rollback if needed |
| 502/504 at the edge | gateway routes, service endpoints, readiness | wait for readiness; check host route/TLS |
| TLS not ready | certificate CR, issuer, DNS | verify DNS; check cert-manager events |
| preview not waking | gateway wake, scale-to-zero, sleep timeout | request again; check gateway logs |

## Data plane

| Symptom | Check | Fix |
| --- | --- | --- |
| database connection refused | CNPG/MySQL pod, service, wake proxy | wait for ready; check resource CR |
| backup failed | backup Job logs, bucket creds, retention | fix creds/storage; retry |
| restore stuck | target DB, disk, permissions | cancel/retry; verify the backup first |
| queue backlog | workers, queue depth, autoscale bounds | scale workers; inspect failed jobs |
| cache evictions | memory, maxmemory policy | resize cache or adjust policy |

## Agents and approvals

| Symptom | Check | Fix |
| --- | --- | --- |
| 202 approval_required repeatedly | approval status, TTL | approve, then retry same body with `--approval` |
| 409 approval_mismatch | body/path changed | request a new approval for the new call |
| 409 approval_consumed | single-use already used | request a new approval |
| 403 agent_cannot_decide | agent token on a decision route | a human decides |
| MCP tool missing | profile | use `admin` or the profile that exposes it |
| MCP 401 | `STRATUS_TOKEN` per request | set the Authorization header |
| webhook not delivered | `notification_url`, client filter, `/notifications` | `org-webhook-test`; fix URL/filter |
| signature mismatch | org secret vs env, raw body | verify HMAC over the exact bytes; rotate secret |

## Usage and audit

| Symptom | Check | Fix |
| --- | --- | --- |
| usage empty | metering env, token activity, filters | check `STRATUS_API_USAGE_METERING`; remove filters |
| totals off by a few | the reading request is metered | expect small deltas |
| spike not firing | baseline, factor, floor, cooldown | inspect `/api/usage/api/spikes`; adjust env |
| audit missing client | older rows | only new rows carry the column |
| audit verification fails | checkpoint/prune boundaries | recompute checkpoint; investigate tampering |

## Build/local environment

| Symptom | Check | Fix |
| --- | --- | --- |
| `No space left on device` | `df -h /`, targets, Docker | SSD target, prune images, remove stale targets |
| cargo lock hang | `pgrep cargo/rustc` | kill stale processes; watchdog clears |
| generated client diff | regeneration/format | regenerate + `cargo fmt` before commit |
| kind node full (Siren ~3 GB) | Docker VM disk | prune images; use small throwaway images |
| OrbStack stopped | `orb status` | `orb start`, restart port-forwards/operator/control plane |
| port-forward died | `lsof -i :PORT` | restart `kubectl port-forward` |

## Escalation data to collect

- Timestamp, actor/token/client, method/path, status/code, request id if any.
- Audit rows around the event (`stratus audit --action ...`).
- Deployment id/status and failure reason; pod logs/events.
- Usage segment (`/api/usage/api` with filters) and budget state.
- Webhook delivery row (`/api/notifications`) and response code/error.
- Control-plane/operator/gateway logs and `make doctor` output.
