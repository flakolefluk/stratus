# Metrics and telemetry catalog

> Where Stratus records signals, what they mean, and how to read them.

## 1. Scrapable endpoints

| Endpoint | What |
| --- | --- |
| Control plane `/metrics` (Prometheus scrape, optional bearer token) | Control-plane counters/gauges (HTTP, deployments, audit checkpoint, cache/queue samples, build info) and Postgres connection usage vs `max_connections` (`stratus_postgres_connections_used`, `stratus_postgres_connections_max`, `stratus_postgres_connection_saturation`) |
| Control plane `/api/metrics` (admin token) | Platform counters/gauges (requests, routes, wake, usage, jobs) |
| Gateway `/metrics` | Per-host requests, 5xx, latency, cache hits/misses, rate limits, wake latency |
| Postgres exporter / CNPG metrics | Database health, connections, replication |
| MySQL metrics sidecar | MySQL health/queries/replication |
| Kubernetes metrics | Pod CPU/memory, restarts, readiness |
| MCP `/healthz` | MCP liveness |

## 2. Stored samples

| Table | Source | Used by |
| --- | --- | --- |
| `environment_health_samples` | health sampler | environment health chart, alerts |
| `cache_stat_samples` | cache sampler | cache history, upsize analysis |
| `queue_depth_sample` | queue sampler | backlog alerts, autoscale |
| `route_traffic_sample` | gateway telemetry | route sparklines, traffic CSV |
| `usage_records` | hourly resource snapshot | usage reports/quotas/forecasts |
| `api_usage_records` | per-request metering | attribution/series/spikes/budgets |
| `notification_deliveries` | webhook delivery | retries, failure review |
| `scheduled_task_runs` | scheduler tracker | task history/failures |

## 3. Alerts

| Alert | Trigger | Delivery |
| --- | --- | --- |
| Usage threshold | quota percent >= `usage_alert_threshold` | org webhook + email |
| API budget | threshold crossed once per 30-day window | org webhook |
| Usage spike | 24h >= factor × prior week, above floor | org webhook |
| Token expiry | inside `STRATUS_TOKEN_EXPIRY_ALERT_DAYS` | org webhook + owner email |
| Approval requested | new approval | org webhook + email |
| Approval reminder | stale beyond reminder hours | org webhook + email |
| Queue backlog | depth over threshold | org webhook + email |
| Postgres connection saturation | `stratus_postgres_connection_saturation` over chart threshold (default `0.8`) | PrometheusRule alert |
| Backup failure/stale | failed or old backup | email/webhook |
| Certificate expiry | near expiry | email |
| Domain verification stalled | pending too long | email |
| Route 5xx/wake | threshold breach | webhook + dedupe state |

## 4. Dashboard surfaces

- Landing fleet card (24h requests agent/human, tokens, top client, spikes).
- Application lists, environment health, deployment history/compare.
- Usage page (organization/application/environment/actor, table, bars, CSV).
- Route table (TLS/domain/5xx/last request/sparkline).
- Audit page (action/actor/client/IP filters, CSV).
- Approvals inbox (status/kind/application, bulk/per-row).
- Organization page (quotas, budgets, webhooks, secrets, exports).

## 5. Logs

- Control-plane logs (`RUST_LOG=info`), JSON-ish structured fields.
- Operator logs (reconcile events).
- Gateway access logs (host, status, latency, cache, wake).
- Tenant logs: live stream + retained archives (S3 sink optional).
- Deployment/command Job logs retained per run.
- Audit log is not a log stream; it is the compliance record.

## 6. How to debug a spike

1. `stratus fleet` and `stratus usage-api-spikes`.
2. `/api/usage/api?days=1` with `token`/`client`/`application`/`environment`.
3. Audit filter by `client`/`actor` around the window.
4. `/api/notifications` for webhook failures that might hide escalation.
5. Check budgets/rate limits on the token and org.

## 7. Retention

See `docs/27-data-retention-and-backups.md`. Metrics samples are pruned by
their own tasks; usage/audit/deliveries have dedicated retention jobs.

## 8. Cardinality guidance

- Route metrics are per host; keep host cardinality bounded by design.
- Usage buckets are per token/client/hour; a fleet with many short-lived
  clients still fits because rows are hourly.
- Avoid adding labels that include request ids or commit SHAs.
- Alerts dedupe via audit rows (budget/spike) or state tables (queue/route).
