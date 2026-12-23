# M1 cluster validation (kind)

> Date: 2026-12-03. Local macOS + OrbStack + kind. This records what actually ran, what broke, and what remains.

## What ran

- **kind** v1.32.2 cluster `stratus`
- **Postgres 17 + pgvector** (`pgvector/pgvector:pg17`)
- **Valkey 8**
- CRDs applied from `deploy/helm/stratus/crds/stratus.yaml`
- Control plane built and run locally:
  - `stratus-control-plane migrate --force` → **5 migrations ran**
  - `/up` → **200**
  - `GET /api/applications` → **200 `[]`**
- Operator built and run locally against the kind kubeconfig
- `Environment` CR `smoke` reconciled into a Deployment + Service; pod `1/1`, `/up/` **200**

## Siren deployed

Siren built as a **Linux** image (`siren:linux`, Rust-only Docker build with the
prebuilt frontend assets) and loaded into kind.

- Own database: `siren` (separate from the control plane's `stratus` DB)
- `pgvector` enabled in `siren`
- `./siren migrate --force` → **9 migrations ran**
- `./siren db:seed --force` → **database seeded**
- Pod `production-*` → **1/1 Running**
- Service `production` → 80 → 8080
- `GET /up` → **200**
- `GET /siren` → **200**
- `GET /api/version` → `{"laravel":"0.1.4"}`

### Real application flow

```sh
./siren incidents:update 1 identified "We traced it to a saturated connection pool."
./siren queue:work --queue=notifications,default --stop-when-empty
```

Result:

- Incident update published
- Fan-out prepared **3 deliveries**
- Worker processed all 3 (mail logged)
- DB: 1 incident, 1 update, **3 deliveries**
- `spike:search "database latency" --hybrid` → **1 result in 7.6 ms**
- Public page shows the incident as `identified`

## Gateway

The gateway now proxies real host routes sourced from `Environment` CRs.

- Each environment's `spec.hosts` maps to `http://<name>.<namespace>.svc.cluster.local:80`
- The gateway watches `environments.stratus.dev` every 5 seconds
- In-cluster logs show `gateway routes updated count=2`
- `GET /siren` through the gateway → **200**, 2,224 bytes
- `ETag` preserved; `If-None-Match` → **304**
- `GET /up` → **200**
- Unknown host → **404 `no route for host: ...`**
- 9 gateway tests pass (routes, wildcard suffix, host ports, wake registry, CR mapping)

A static `GATEWAY_ROUTES` env value remains as a local fallback only.

WebSocket upgrades are the next gateway step.

## Bugs found and fixed

1. **Operator force-patch misuse**
   `PatchParams::force` with `Patch::Merge` → `PatchParams::force only works with Patch::Apply`.
   Fixed with `PatchParams::default()` for status.

2. **Status field casing**
   Rust emitted `ready_replicas`; the CRD exposes `readyReplicas`.
   Fixed with `#[serde(rename_all = "camelCase")]` and `#[serde(default)]`.

3. **Root container rejected**
   Operator enforces `runAsNonRoot`; images now use `USER 1000:1000`.

4. **Database collision**
   Siren and the control plane shared `stratus`, causing `sessions already exists`.
   Fixed by giving Siren its own `siren` database.

5. **macOS binary in Linux**
   The first Siren image contained a Mach-O binary → `Exec format error`.
   Fixed by building the Linux image with `rust:1.100-bookworm`.

6. **Host rejection**
   Siren rejected the upstream hostname; `APP_URL` now expects `siren.local`, and
   the gateway preserves the original `Host` header.

## Reverb (multi-replica)

Siren’s Reverb server is an operator-managed `Reverb` CR:

```yaml
spec:
  replicas: 3
  hosts:
    - ws.siren.local
    - stratus-gateway.default.svc.cluster.local
```

- Operator → 3-pod Deployment + Service; all 3 endpoints ready
- Gateway watches `Reverb` CRs and routes `ws.siren.local` to the service
- Pusher publishes (`POST /apps/{id}/events`) are fanned out to **every**
  endpoint, so subscribers on any pod receive the event
- Siren’s server-side broadcast config points at the gateway host, not the
  Reverb service directly
- Verified: 3 WebSocket clients connected to 3 different Reverb pods, one
  publish through the gateway, all 3 received `IncidentUpdated`
- Gateway log: `fanned out reverb event host=ws.siren.local endpoints=3`

This is edge fan-out rather than Reverb’s Redis scaling. Subscription and
presence state live on each pod, so the gateway pins WebSocket connections to
one deterministic endpoint (lowest endpoint IP) while event publishes still fan
out to every replica. All subscribers for a Reverb service therefore share one
presence list.

Baseline before sticky routing (6 clients, 3 pods):

```
101 count=2  102 count=1  103 count=1
104 count=3  105 count=4  106 count=2
```

Two disjoint presence groups. After sticky routing:

```
104 count=1  101 count=2  105 count=3
106 count=4  103 count=5  102 count=6
```

One consistent list, with `member_added` delivered to every subscriber.

Tradeoff: WebSocket connections are concentrated on one replica; the other
replicas remain ready for failover. If the pinned pod restarts, clients
reconnect to the new lowest endpoint and presence resets. True horizontal
presence requires shared state in Reverb (Redis scaling).

## Gateway WebSocket upgrades

The gateway proxies WebSocket upgrades end-to-end:

- `Upgrade: websocket` is detected before HTTP proxying
- The gateway performs the RFC 6455 handshake with the upstream
- Frames are piped both directions
- Cookies, auth, origin, and subprotocol headers are forwarded
- A Node `ws` client through the gateway completes the Pusher handshake and
  subscribes to `status-page.1`

`Environment` also supports `command`; command-only environments use a TCP
readiness probe instead of `/up`.

Open WebSocket connections count as activity: the gateway keeps the
environment awake for the whole connection. Verified with a 10s sleep timeout
and a 27s connection — replicas stayed at 1, then scaled to zero immediately
after the client closed.

## API deploy

The control plane now has a real deploy trigger:

```http
POST /api/environments/production/deploy
{"image": "siren:linux"}
```

Result: `{"deployment_id":2,"status":"queued"}` → persisted status **`succeeded`**.

This exercises:

- `DatabaseDeploymentStore` → `deployments.status`
- `DeployJob` → build (prebuilt backend) → deploy → health → post-deploy
- `OperatorDeployTarget` → patches the `Environment` CR image and waits for readiness

The BuildKit backend is implemented but this run used the prebuilt-image path.

## BuildKit

Live BuildKit was started in Docker and exercised with a real build:

- `buildctl` (macOS) → `tcp://127.0.0.1:1234`
- Built a `busybox` OCI image from a Dockerfile
- Exported `type=oci` successfully

A full Siren Rust build was not run because the host had only ~1.7 GB free
(BuildKit + `rust:1.100` + Cargo target needs several GB). The BuildKit backend
itself is covered by fake-`buildctl` tests in the control plane.

## Scale to zero

`Environment.production` now has:

```yaml
scaleToZero: true
sleepTimeoutSeconds: 15
```

- After 15s idle, the gateway patches `spec.replicas: 0`
- Operator scales the Deployment to zero
- Next request patches `spec.replicas: 1`, waits for readiness, then proxies
- Measured wake: **3.13s**, HTTP **200**
- Gateway wakes use the per-environment sleep timeout, not a global 300s

## Preview environments

`POST /api/applications/siren/previews` creates a `Preview`; the operator derives
an `Environment`, Deployment, Service, and gateway route.

```sh
curl -X POST http://127.0.0.1:8000/api/applications/siren/previews \
  -H 'content-type: application/json' \
  -d '{"pull_request":7,"branch":"pr-7","host":"pr-7.siren.local",
       "image":"siren:linux",
       "env":{"APP_URL":"http://pr-7.siren.local:18084"}}'
```

- Derived objects: `preview/siren-pr-7` → `environment/siren-pr-7` →
  Deployment/Service `siren-pr-7`
- Gateway route added automatically: `pr-7.siren.local` → `siren-pr-7`
- `GET /api/applications/siren/previews` reports `status: "ready"`
- `curl -H 'Host: pr-7.siren.local' http://127.0.0.1:18084/siren` → **200**
- Previews default to scale-to-zero
- `DELETE /api/previews/{id}` removes the `Preview`; owner references garbage
  collect the derived `Environment`, Deployment, Service, and route
- Verified create, serve, status, and delete end-to-end

## BuildKit deploy path

`POST /api/environments/build-smoke/deploy` with no `image` now builds through
the control plane:

- control plane renders the Laravel Rust `BuildPlan`
- `buildctl` talks to `tcp://127.0.0.1:1234`
- BuildKit pushes `host.docker.internal:5050/siren:manual`
- the operator patches the `Environment` image
- the Deployment pulls and serves through the gateway (`200`, `build-smoke ok`)

Measured: **~8s** build, **28 MB** image for the smoke context.

Two real bugs surfaced and were fixed in the generated Dockerfile:

1. `cargo build` wrote into a BuildKit cache mount, so the binary never reached
   the final layer. It is now copied to `/usr/local/bin/{binary}` inside the
   same `RUN`.
2. The image ran as root while the operator requires non-root. The plan now
   creates uid/gid `1000` and sets `USER 1000:1000`.

Local builder overrides:

```sh
STRATUS_BUILD_BASE_IMAGE=docker.io/library/rust:1.100-slim-bookworm
STRATUS_BUILD_COMMANDS='cargo build --release'
```

`deploy/images/rust/Dockerfile` defines the matching Rust + Node base image.

A full Siren build is still pending more disk; the pipeline itself is verified.

## Pull-request webhooks

`POST /api/webhooks/github` automates previews:

- Verifies `X-Hub-Signature-256` with HMAC-SHA256 against
  `GITHUB_WEBHOOK_SECRET` (required; unsigned requests get `401`, unset secret
  gets `503`)
- Matches the repository to an `Application` by `repository.full_name`, then by
  slug
- `opened`, `reopened`, `synchronize`, `ready_for_review` → create/update preview
- `closed` → delete the preview, derived environment, Deployment, and route
- `ping` → `pong`

Preview automation env:

```sh
STRATUS_PREVIEW_HOST_SUFFIX=siren.local   # pr-8.siren.local
STRATUS_PREVIEW_URL_PORT=18084            # injects APP_URL
STRATUS_PREVIEW_URL_SCHEME=http
STRATUS_PREVIEW_IMAGE=siren:linux
STRATUS_PREVIEW_BASE_ENV=production
```

Verified end-to-end:

```
opened        → preview/siren-pr-8 → Deployment ready → gateway 200
synchronize   → branch updated in DB and Environment CR
invalid sig   → 401
closed        → preview, environment, Deployment, and route removed (404)
```

## CLI

`apps/cli` now talks to the control-plane API instead of printing stubs:

```sh
stratus status
stratus apps
stratus envs siren
stratus previews siren
stratus preview-create siren --pull-request 9 --branch pr-9 \
  --host pr-9.siren.local --image siren:linux \
  --env APP_URL=http://pr-9.siren.local:18084
stratus preview-delete <id>
stratus env-create siren --name Staging --slug staging --branch main \
  --host staging.siren.local --image siren:linux --env APP_URL=http://...
stratus env-delete staging
stratus env-update staging --env FEATURE_FLAG=on --replicas 2
stratus logs staging --tail 200 [--follow]
stratus databases siren
stratus database-create siren --name siren-db --storage-gb 1
stratus database-backup siren-db
stratus database-backups siren-db
stratus database-restore siren-db <backup> --confirm
stratus caches siren
stratus cache-create siren --name siren-cache --size-mb 256
stratus domains staging
stratus domain-add staging cli.siren.local
stratus domain-remove cli.siren.local
stratus rollback staging
stratus restart staging
stratus app-update siren --repository siren --branch main
stratus deploy <environment> [--image IMAGE] [--no-wait]
stratus ship --name Siren --slug siren --region local \
  --environment ship-env --host ship-env.siren.local --image siren:linux \
  --env APP_URL=http://ship-env.siren.local:18084
```

Verified against the running control plane:

- `status` → `control plane: ok`
- `apps`/`envs`/`previews` render tables and `--json`
- `preview-create` → preview #9 ready and serving `200`
- `env-create` → environment ready and serving `200`; `env-delete` removes it
- `env-update` → env vars merged, image/branch/scaling updated; `replicas: 0/1` verified
- `deploy --no-wait` → queued deployment
- `preview-delete` → preview and environment removed
- `logs staging` → live pod logs; `--follow` prints new lines
- `database-create`/`cache-create` → resources ready; list and delete work
- `database-backup` → Job completed; `database-backups` reports `succeeded`
- `database-restore --confirm` → table restored after dropping it
- `rollback` → new deployment from the stored image; `restart` → annotation set
- `domain-add`/`domains`/`domain-remove` → route added and removed
- linked environment receives `DATABASE_URL`/`REDIS_URL` from resource secrets
- `ship` → existing app reused, environment created, deployment queued and ready

`auth` is still a stub.

## MCP

`apps/mcp` is a stdio MCP server backed by the control-plane API:

```
status
list_applications
list_environments        application
list_previews            application
create_preview           application, pull_request, branch, host?, image?, env?
delete_preview           preview
deploy                   environment, image?
list_deployments         environment
logs                     environment, tail?, container?
update_environment       environment, branch?, image?, host?, replicas?,
                         scale_to_zero?, sleep_timeout_seconds?, env?
list_databases / create_database / delete_database
list_caches / create_cache / delete_cache
create_backup / list_backups / delete_backup
get_deployment / rollback_environment / update_application
```

Verified with JSON-RPC over stdin:

- `initialize` → `stratus 0.1.0`
- `tools/list` → 8 tools
- `status`, `list_applications`, `list_previews` returned live control-plane data
- `create_preview` → preview #10 ready, gateway `200`
- `deploy` → queued deployment
- `delete_preview` → preview and environment removed

## Self-service environments

`POST /api/applications/{application}/environments` now provisions the
environment, not just the database row:

- writes the `Environment` model
- applies the `Environment` CR (branch, host, image, env, replicas 1)
- the operator creates the Deployment and Service
- the gateway picks up the host route

`DELETE /api/environments/{environment}` deletes the CR and the database row.

Verified:

```
POST staging (host staging.siren.local, image siren:linux)
→ environment/staging + Deployment ready
→ Host: staging.siren.local → 200 "Siren Demo status"

CLI env-create qa → ready → 200
CLI env-delete qa → CR/Deployment gone, route 404
```

The Helm chart now ships a control-plane ServiceAccount, ClusterRole, and
ClusterRoleBinding for these calls.

## Managed Postgres and Valkey

`Database` and `Cache` CRs now reconcile into real workloads:

- `Database` → generated credentials Secret, PersistentVolumeClaim
  (`storageGb`), single-replica Postgres Deployment, and Service on 5432
- `Cache` → Valkey Deployment with `--maxmemory` / `--maxmemory-policy`, and
  Service on 6379
- Status reports `ready`, `host`, and `port`
- Deleting the CR garbage-collects the Secret, PVC, Deployment, and Service

Verified:

```
database/siren-pg-test → PostgreSQL 17.12, psql select version() OK
cache/siren-cache-test → valkey-cli ping → PONG
status: siren-pg-test.default.svc.cluster.local:5432
status: siren-cache-test.default.svc.cluster.local:6379
```

## Database and cache APIs

Managed resources are now available through the control plane:

```
GET/POST /api/applications/{application}/databases
DELETE   /api/databases/{database}
GET/POST /api/applications/{application}/caches
DELETE   /api/caches/{cache}
```

Resources are stored as their CRs (no duplicate table); responses include
`name`, `spec`, and `status`. Verified create/list/delete for both kinds, plus
CLI `database-create`, `caches`, `cache-delete` and async readiness reporting.

## Linked resources

`Environment.spec.resources` links managed resources to an app:

- Database reconciler writes `{name}-env` with `DATABASE_URL`
- Cache reconciler writes `{name}-env` with `REDIS_URL`
- Environment Deployment injects them with optional `envFrom` secret refs

Verified: an environment linked to `siren-db-link` and `siren-cache-link`
received both URLs in the running pod, generated from the credentials secret.

## Database backups

`POST /api/databases/{database}/backups` creates a Kubernetes Job:

- `pg_dump` against the database Service using the credentials Secret
- shared `stratus-backups` PVC mounted at `/backups`
- `GET /api/databases/{database}/backups` reports running/succeeded/failed
- `DELETE` removes the Job

Verified: a backup Job completed in ~4s and the listing reported `succeeded`.
CLI: `stratus database-backup` / `stratus database-backups`; MCP exposes the
same three operations.

## Dashboard

The Inertia frontend is built (`npm install && npm run build`) and the control
plane runs from `apps/control-plane`:

- `http://127.0.0.1:8000/` → **200**
- assets served from `/build/assets/...`

## Deployments, rollback, restart

- Deploy jobs persist `image` and `digest` on the Deployment row
- `GET /api/deployments/{deployment}` exposes the full record
- `POST /api/environments/{environment}/rollback` re-deploys the last succeeded
  image as a new deployment
- `POST /api/environments/{environment}/restart` patches the Deployment
  template with `kubectl.kubernetes.io/restartedAt`

Verified: rollback created a new deployment from the stored `siren:linux`
image; restart updated the annotation.

## Custom domains

- `GET/POST /api/environments/{environment}/domains`
- `DELETE /api/domains/{hostname}`
- Adding a domain updates the `Domain` table and the `Environment` host list;
  deleting removes both

Verified: `cli.siren.local` routed to the staging environment (`/up` **200**),
then returned **404** after removal.

## GitLab webhooks

`POST /api/webhooks/gitlab` authenticates with `X-Gitlab-Token` against
`GITLAB_WEBHOOK_SECRET` and handles `Merge Request Hook` events:

- `open`/`reopen` → create preview
- `update` → update branch
- `close`/`merge` → delete preview

Verified: created preview #11 and served **200**; bad token **401**; close
removed the environment and the route returned **404**.

## Restore

`POST /api/databases/{database}/backups/{backup}/restore` with
`{"confirm":true}` runs `psql -f /backups/{backup}.sql` as a Job.

Verified with a full cycle: create table + row → backup → drop table → restore
→ row present again.

## Application updates

`PATCH /api/applications/{application}` updates `repository` and `branch`;
used by CLI `app-update` and MCP `update_application`.

## MCP resources and prompts

- `resources/list` exposes applications plus each app's environments/previews
- `resources/read` reads `stratus://applications/...`
- `prompts/list` exposes `deploy_environment`, `create_preview`,
  `troubleshoot_environment`
- `prompts/get` renders instructions with the supplied arguments

Verified resources and prompts against the running control plane.

## Application deletion

`DELETE /api/applications/{application}` deletes every environment CR first,
then the application row (cascading environments, previews, domains, and
deployments). CLI `app-delete --confirm`, MCP `delete_application`.

Also added a guard: environment slugs must be globally unique because CR names
are global; a second app cannot claim `production`.

## Backup cleanup

Deleting a backup Job now also runs a short-lived cleanup Job that removes the
`.sql` file from the backups PVC.

Verified: cleanup Job completed, backup list empty, `/backups` had no file.

## Metrics

`GET /api/metrics` exposes Prometheus text metrics for applications,
environments, previews, and deployments by status. CLI `metrics`; MCP
`get_metrics`.

Verified: live counts returned from the running control plane.

## Backup retention

`STRATUS_BACKUP_RETENTION` (default 5) keeps the newest N backup Jobs per
database. Older Jobs are deleted and their `.sql` files removed by cleanup Jobs.

Verified with retention `2`: three backups left two listed, the oldest Job was
deleted, and its cleanup Job ran.

## Queue workers

`Queue` CRs now reconcile into worker Deployments:

- copies the environment image, env vars, and linked resource secrets
- runs the queue `command` (default `./app queue:work`)
- uses `maxWorkers` as replicas
- reports `readyReplicas` / `workers` in status

Verified with `siren-worker` on staging: Deployment 1/1, logs showed
`Processing jobs from redis:default`, status `workers: 1`.

## Queue APIs

`GET/POST /api/applications/{application}/queues` and
`DELETE /api/queues/{queue}` manage worker queues through the same CR path as
databases and caches. CLI `queues`, `queue-create`, `queue-delete`; MCP
`list_queues`, `create_queue`, `delete_queue`.

Verified: API-created worker reached 1/1; MCP created, listed, and deleted one.

## Audit log

State-changing operations append to `audit_logs`:

- environments and previews
- deployments and rollbacks
- databases, caches, queues
- backups and restores
- applications and domains

`GET /api/audit-logs` lists newest first. CLI `audit`; MCP `list_audit_logs`.

Verified entries for queue create/delete and deployment cancel.

## Deployment cancellation

`POST /api/deployments/{deployment}/cancel` cancels non-terminal deployments.
The deploy job checks cancellation before rollout and post-deploy, so a running
job stops at the next safe point.

Verified: queued deployment → `cancelled`; a second cancel returned `409`.

## Scheduler CronJobs

`Environment.spec.scheduler` adds a per-minute CronJob (`{environment}-scheduler`)
running `schedulerCommand` (default `./app schedule:run`), with the same image,
env, and secret refs as the web Deployment. Disabling it deletes the CronJob.

Verified: CronJob created, a manual Job completed with
`No scheduled tasks are due.`, then disabled and removed.

## Environment secrets

`secrets` on create/update are written to `{environment}-secrets` and injected
via an optional `envFrom` secret ref. Values are write-only: the API response
does not include them. Deleting the environment deletes the Secret.

Verified: `API_TOKEN=supersecret` appeared in the pod env while `settings`
contained only host/image.

## Environment variables

- `GET /api/environments/{environment}/variables` reads the CR's `spec.env`
- `PUT /api/environments/{environment}/variables` merges variables
- `DELETE /api/environments/{environment}/variables/{key}` removes one
- Names are limited to letters, numbers, and underscores; invalid names return
  **422**
- CLI `env-vars`, `env-set`, `env-unset`; MCP `list_env_vars`, `set_env_var`,
  `unset_env_var`
- Secrets remain separate and write-only

Verified: listed staging's 20 variables, set `STRATUS_LOOP_PROBE=one` (CR and
Deployment updated, rollout completed), rejected `BAD-KEY` with **422**, then
removed the probe (CR and Deployment no longer carried it). CLI and MCP
round-tripped their own probes.

## Secret key management

- `GET /api/environments/{environment}/secrets` returns keys only
- `PUT` merges secrets and restarts the environment
- `DELETE /api/environments/{environment}/secrets/{key}` removes one and
  restarts
- Values are never returned; invalid names return **422**
- CLI `env-secrets`, `env-secret-set`, `env-secret-unset`; MCP equivalents

Verified: set `LOOP_SECRET`, the staging pod's `printenv` showed `s3cr3t`, the
API returned only `["LOOP_SECRET"]`, then removal left the Secret empty. MCP set,
listed, and removed its own secret.

## Environment status

`GET /api/environments/{environment}/status` combines the Environment CR spec,
the Deployment rollout (`desired`, `ready_replicas`, `available_replicas`,
`updated_replicas`, `ready`), and the readiness of each linked resource CR.

Verified: staging reported `ready=true`, `1/1`, `scale_to_zero=false`, no linked
resources. CLI `env-status`, MCP `get_environment_status`.

## Zero-downtime rollouts

Environment Deployments now use `RollingUpdate` with `maxUnavailable: 0`,
`maxSurge: 1`, `minReadySeconds: 5`, `progressDeadlineSeconds: 300`, a
30-second termination grace period, and a 5-revision history. The operator
reports `status.rollout` (`pending|progressing|complete|failed`),
`updatedReplicas`, `availableReplicas`, `unavailableReplicas`, and
`observedGeneration`, and requeues every 5 seconds while a rollout is in
progress. The deploy job waits for the observed generation, updated, and
available replicas instead of accepting any ready pod, so it cannot mark a
release successful while the old ReplicaSet still serves.

Verified by deploying `siren:rollout` (same Siren build, different tag) to
staging while a 10-requests-per-second loop hit `/up` through the gateway:

- 220/220 requests returned **200** during the rollout
- both old and new pods were briefly Running (surge), then the old pod drained
- the deployment reported `succeeded`, the CR reported `rollout=complete`
  (`updated=1`, `available=1`, `unavailable=0`), and the dashboard environment
  page showed `Rollout complete · ready 1/1`
- rolling back to `siren:linux` produced another 160/160 **200** responses and a
  single running pod

## Queue updates

`PATCH /api/queues/{queue}` merges `queue_name`, `max_workers`, `fifo`,
`keep_awake`, and `command`. CLI `queue-update`, MCP `update_queue`.

Verified: created `loop-queue` at 1 worker, patched to 2 with a new queue name
and `keep_awake=false`; the Queue CR and worker Deployment both showed 2
replicas. CLI moved it to 3 and MCP back to 1, then the queue was deleted.

## Preview pruning

`POST /api/previews/prune` finds previews older than `older_than_days`, with
optional `application` and `pull_request` filters. `dry_run` defaults to true;
setting it false deletes each preview and its derived environment. CLI
`previews-prune` is dry-run unless `--apply`; MCP `prune_previews`.

Verified: PR 900 and 901 and 902 were created, reported by dry runs, then
deleted with apply. PR 7 remained intact throughout.

## Deployment retry

`POST /api/deployments/{deployment}/retry` redeploys a deployment's stored
image. Deployments without an image return **409**. CLI `deployment-retry`, MCP
`retry_deployment`.

Verified: retrying cancelled deployment 54 (no image) returned **409**;
retrying succeeded deployment 55 queued 58, which succeeded. CLI queued 59 and
MCP queued another, both with `environment: staging`.

## Audit filtering

`GET /api/audit-logs` accepts `action`, `subject_type`, `subject_id`, `actor`,
and `before_id` in addition to `limit`. CLI `audit` and MCP `list_audit_logs`
expose the same filters.

Verified: `action=deployment.retried` returned only retry events,
`subject_type=environment` returned only environment events, and `before_id`
paged older ids.

## Preview updates

`PATCH /api/previews/{preview}` merges branch, host, base environment, image,
env vars, replicas, scale-to-zero, and sleep timeout into the Preview CR; the
operator regenerates the derived Environment. CLI `preview-update`, MCP
`update_preview`.

Verified: PR 910 changed to `feature-x`, `pr-910b.siren.local`, and
`FEATURE_FLAG=preview`; both the Preview and Environment CRs reflected it. CLI
and MCP round-tripped their own previews.

## Database retention and cleanup

`Database.spec.retention` overrides the platform backup retention. `PATCH
/api/databases/{database}` sets it (plus storage and extensions), and `POST
/api/databases/{database}/backups/cleanup` applies it immediately. CLI
`database-update` / `database-backup-cleanup`, MCP equivalents.

Verified with three Jobs labeled `stratus.dev/backup=loop-db` and retention 1:
cleanup deleted 2 and kept the newest. Database deletion removed the CR and PVC.

## Cache updates

`PATCH /api/caches/{cache}` updates `size_mb` and `eviction_policy`. The operator
rewrites the Valkey Deployment args. CLI `cache-update`, MCP `update_cache`.

Verified: 256MB/`allkeys-lru` to 384MB/`volatile-lru`; the Deployment args
became `--maxmemory 384mb --maxmemory-policy volatile-lru`.

## Token scopes

Tokens carry `read` and/or `write` (default both). GET/HEAD need `read`; every
other method needs `write`; token management always needs `write`. Unknown
scopes return **422**. CLI `auth --scope read`.

Verified: read token GET **200**, POST **403**, token list **403**; write token
GET **403**, invalid POST **422** (authorized, then validation). Invalid scope
**422**. Token deletion, previously broken by a `{token}`/`api_token` parameter
mismatch, now returns **204**.

## Deployment notifications

`Application.notifications_url` receives a POST after every deployment
transition. The payload includes application, environment, deployment id,
event, status, image, and failure reason. CLI `app-update
--notifications-url`; an empty value or `null` clears it.

Verified with a local listener: redeploying staging delivered
`{"application":"siren","environment":"staging","deployment":{"event":"deployment.succeeded","status":"succeeded","image":"siren:linux"}}`.
CLI and MCP set and cleared the URL.

## Cross-database restore

`POST /api/databases/{database}/backups/{backup}/restore` accepts `target`, which
connects the restore Job to another managed database's service and credentials.
CLI `database-restore --target`.

Verified with `loop-src` and `loop-dst`: seeded two rows in the source, backed it
up, restored into the target, and `select count(*)` returned **2**. The jobs and
both databases were then deleted.

## Configurable health checks

Environment `healthPath`, `healthInitialDelaySeconds`, and
`healthPeriodSeconds` drive the readiness and liveness probes. Defaults remain
`/up`, 2s, and 10s. CLI `env-create`/`env-update` expose the flags; MCP
`update_environment` accepts the same fields.

Verified on a staging clone: default probe `/up`; patching `health_path=/missing`
with delay 1 and period 2 updated the CR and Deployment probe; restoring `/up`
kept the environment serving.

## Token expiry

`POST /api/tokens` accepts `expires_in_days`; expired tokens return **401**.
CLI `auth --expires-in-days`.

Verified: a token created with 0 days returned **401**, a 30-day token returned
**200**, and both were deleted.

## Scheduled database backups

`Database.spec.backupSchedule` makes the operator create a `{database}-backups`
CronJob using `pg_dump` into the shared `stratus-backups` PVC. Jobs carry
`stratus.dev/backup={database}`, so retention cleanup includes them. Clearing
the schedule deletes the CronJob. CLI `database-create/update
--backup-schedule`; MCP equivalents.

Verified: `* * * * *` created the CronJob with the expected pg_dump command; a
manual Job from it succeeded; clearing the schedule removed the CronJob. The
temporary Job, database, PVC, and backup file were removed.

## Database extensions

When a database is ready, the operator creates `{database}-extensions`, which
runs `CREATE EXTENSION IF NOT EXISTS` for each `Database.spec.extensions` entry.
Changing the list recreates the Job.

Verified: a `loop-ext` database with `vector` ran the Job successfully and
`pg_extension` contained `vector`.

## List pagination

`/applications`, `/applications/{application}/environments`,
`/applications/{application}/previews`, and
`/environments/{environment}/deployments` accept `limit` (1-500) and `offset`.
CLI list commands and MCP list tools expose the same.

Verified: deployments returned `[61,60,59]` then `[58,57,56]`; applications and
environments honored limits.

## Audit retention

`POST /api/audit-logs/prune` counts or deletes events older than
`older_than_days`; `dry_run` defaults to true. CLI `audit-prune`, MCP
`prune_audit_logs`.

Verified: dry run matched 127 events, apply deleted 127, and the list was empty.

## Preview database branches

`create_preview` accepts `database_branch`. When true, the control plane reads
the base environment's `DATABASE_URL` and creates a `{preview}-db-branch` Job
that copies the base database into `{base}_pr_{number}` with `pg_dump`/`psql`.
The Preview CR gets a `DATABASE_URL` override for the branch. Deleting the
preview creates `{preview}-db-drop` to drop it. CLI `preview-create
--database-branch`; MCP `create_preview` with `database_branch`. Webhooks enable
it with `STRATUS_PREVIEW_DATABASE_BRANCH=true`.

Verified: PR 930 on staging created `siren_pr_930`, copied 23 tables, and the
Preview CR pointed at it. Deleting the preview ran the drop Job and the database
was gone.

## Organization API

`GET/POST /api/organizations` and `GET/PATCH/DELETE /api/organizations/{slug}`
manage organizations. Deleting an organization with applications returns
**409**. CLI `orgs`, `org-create`, `org-update`, `org-delete`; MCP equivalents.

Verified: created `loop-org`, renamed it to `loop-org2`, listed with pagination,
deleted it, and confirmed `local` returns **409** while it owns Siren. A backfill
migration fixed seeded rows with null timestamps.

## Application overview

`GET /api/applications/{application}/overview` returns environment summaries,
preview count, deployment totals (succeeded/failed/latest), and resource counts.
CLI `app-overview`, MCP `get_application_overview`.

Verified for Siren: 3 environments, 1 preview, 17 deployments, 13 succeeded, and
the latest deployment id.

## Organization overview and application moves

`GET /api/organizations/{organization}/overview` totals applications,
environments, previews, deployments, databases, caches, and queues.
`PATCH /api/applications/{application}` accepts `organization` to move an
application between organizations. CLI `org-overview` and `app-update
--organization`; MCP equivalents.

Verified: `local` reported Siren's totals; a temp app moved from org 1 to
`move-org` and back; an unknown org returned **404**.

## Preview lifecycle notifications

The application's `notifications_url` now receives `preview.created` and
`preview.deleted` events in addition to deployment events.

Verified with a local listener: creating PR 940 emitted `preview.created` and
deleting it emitted `preview.deleted`.

## Audit actors and build logs

Audit events record the API token name (or `dashboard`) via a task-local actor.
Deployments persist the build backend's stdout/stderr; `GET
/api/deployments/{deployment}/logs` returns it. CLI `deployment-logs`, MCP
`get_deployment_logs`.

Verified: a token named `audit-bot` produced an `environment.updated` event with
actor `audit-bot`; redeploying 61 produced deployment 62 with
`prebuilt image siren:linux` logs.

## Environment pods

`GET /api/environments/{environment}/pods` lists pod name, phase, node,
readiness, restart count, images, and start time. CLI `env-pods`, MCP
`list_environment_pods`.

Verified: staging's running pod reported `ready=true`, 0 restarts, and the
`siren:linux` image.

## Application delete cascade

Deleting an application now removes its previews first, including derived
environments and preview database branches, before deleting the remaining
environments and the application row.

Verified with `cascade-app`: a PR 950 preview created `siren_pr_950`; deleting
the application removed the Preview and Environment CRs and dropped the
database.

## Resource details

`GET /api/databases/{database}`, `/caches/{cache}`, and `/queues/{queue}` return
one managed resource or **404**. CLI `database`, `cache`, `queue`; MCP
`get_database`, `get_cache`, `get_queue`.

Verified: a 256MB cache, a queue worker, and a ready Postgres database all
returned their specs/status; missing names returned **404**.

## Organization quotas

Organizations carry optional limits for applications, environments, databases,
caches, queues, and previews. Create handlers return **409** when a limit is
reached. `PATCH /api/organizations/{organization}` sets or clears limits with
`null`. CLI `org-create`/`org-update` flags; MCP equivalents.

Verified with `local` limited to 1 application, 1 environment, 1 database, and 0
previews: app/env/database/preview creates returned **409**, the first database
was allowed, and clearing the limits restored creation.

## Backup download

`GET /api/databases/{database}/backups/{backup}/download` starts a short-lived
reader pod with the shared backup PVC and streams the SQL file through `kubectl
exec`. CLI `database-backup-download`.

Verified with a fake labeled backup Job: the endpoint returned `hello backup`;
a mismatched database returned **404**. The reader pod and PVC were removed.

## Queue depth

`GET /api/queues/{queue}/depth` reads `queues:{name}` from the environment's
Valkey using a temporary dynamic Redis connection. `STRATUS_QUEUE_REDIS_URL`
overrides the URL for host-run development. CLI `queue-depth`, MCP
`get_queue_depth`.

Verified: pushing three items produced `{"queue":"depth-queue","depth":3}`.

## Notification delivery log

Each notification attempt is recorded in `notification_deliveries` with event,
status, attempts, response code, and error. Failed deliveries retry three times
with short backoff. `GET /api/applications/{application}/notifications` lists
them; CLI `notifications`, MCP `list_notification_deliveries`.

Verified: a live listener recorded delivered events at attempt 1 (204); a dead
port recorded failed events at attempt 3 with the connection error.

## Backup schedule status

`GET /api/databases/{database}/backups/schedule` reports the CronJob schedule,
suspend flag, active jobs, and last schedule/success times. CLI
`database-backup-schedule`, MCP `get_backup_schedule`.

Verified on a database with `0 3 * * *`; the schedule was reported and then
cleared.

## Environment metrics

`GET /api/environments/{environment}/metrics` summarizes pod count/readiness/
restarts, Deployment replicas, and the latest deployment. CLI `env-metrics`, MCP
`get_environment_metrics`.

Verified for staging: 1/1 pods ready, 0 restarts, 1/1 replicas, latest
deployment 62.

## Cascade cleanup

Deleting an application now also deletes its Database/Cache/Queue CRs and
notification deliveries, in addition to previews, environments, and branches.
Deleting a database deletes its backup and restore Jobs (and backup files).

Verified: a `cascade-two` app with one database, cache, queue, preview, and a
failed notification left no resources after deletion. Fake backup/restore Jobs
labeled `stratus.dev/database=del-db` disappeared when the database was deleted.

## Scheduled audit retention

`maintenance:prune-audit` prunes audit events older than
`STRATUS_AUDIT_RETENTION_DAYS` (default 90); `--dry-run` reports the count. The
schedule runs it daily at 03:00.

Verified: `schedule:list` showed the 03:00 task, a dry run counted 54 events, and
a 3650-day run deleted 0.

## Gateway hardening

The gateway now adds `X-Content-Type-Options`, `X-Frame-Options`,
`Referrer-Policy`, `Permissions-Policy`, and a unique `X-Stratus-Request-Id` to
responses. A token bucket per host + client IP enforces
`GATEWAY_RATE_LIMIT_RPS` (default 50) and `GATEWAY_RATE_LIMIT_BURST` (default
100), returning **429** with `Retry-After`.

Verified through the live kind gateway: headers and request IDs were present;
300 parallel requests produced 121 × 200 and 179 × 429. The image was built with
cache mounts, imported into the kind node, and rolled out.

## Scheduled preview cleanup

`maintenance:prune-previews` deletes previews older than
`STRATUS_PREVIEW_TTL_DAYS` (default 7), with optional application/PR filters and
`--dry-run`. It runs daily at 03:30. Preview deletion now lives in a shared
service used by the HTTP API and the scheduler.

Verified: PR 995 was reported by dry run and deleted by apply; `schedule:list`
shows both maintenance tasks.

## Preview branch refresh

`POST /api/previews/{preview}/database/refresh` copies the base database into a
new generation (`..._pr_n_<millis>`), updates the Preview `DATABASE_URL`, and
drops the previous branch with `dropdb --force`. CLI `preview-refresh`, MCP
`refresh_preview_database`.

Verified: PR 997 moved from `siren_pr_997` to `siren_pr_997_1796497552`; the old
database was dropped and a marker only in the old branch was absent. Job names
were switched to milliseconds after a same-second collision.

## CPU autoscaling

`PATCH /api/environments/{environment}` accepts `min_replicas`, `max_replicas`,
`target_cpu_percent`, and `autoscaling: false` to remove the autoscaler. The
operator renders a `HorizontalPodAutoscaler` (`{name}-hpa`, CPU utilization) and
leaves the Deployment's replica count to it while autoscaling is enabled.

Verified on staging: `--min-replicas 1 --max-replicas 3 --cpu-target 65` created
`staging-hpa` with those values; `--no-autoscaling` removed the HPA and restored
the Deployment to 1 replica.

## Users, organization roles, and token binding

`users` and `memberships` tables back `POST /api/users` and
`/api/organizations/{organization}/members`. Roles are `owner` (3), `admin` (2),
and `member` (1). `POST /api/tokens` accepts `user` (id or email) and the auth
middleware loads that user into a task-local; the audit actor becomes their
email. Tokens without a user keep full access so the bootstrap token still
works. Enforcement: organization delete requires **owner**, member management
and application delete require **admin**.

Verified live with two users and bound tokens:

- bob (`member`) → **403** on member add, organization delete, and app delete
- alice (`owner`) → added a member (409 duplicate as expected) and deleted the
  temp organization (**204**)
- a member token created a user, and the audit actor recorded
  `bob@example.test`
- CLI `users`, `members`, `member-role` and MCP `list_users`, `list_members`,
  `create_user` all worked

## Application access lists

Applications can carry an explicit access list (`application_members`). With no
rows, every organization member keeps the legacy full access. Once an
application has members, only those users plus organization owners/admins can
reach it, with three roles:

- `viewer` — read environments, domains, resources, logs, deployments
- `developer` — viewer plus deploy, restart, environment edits, resources, and previews
- `admin` — developer plus application settings, deletes, and member management

Enforcement lives in `services/access.rs` (`View`/`Write`/`Manage`) and covers
application lists/show/update/delete/move, environments (show, logs, metrics,
pods, status, update, clone, restart, delete, variables, secrets, protection),
deploy/rollback/retry, domains/certificates, previews, and managed CR
create/list/detail/update/delete. The dashboard hides applications the user
cannot see.

Verified live with bob (organization `member`) and a `policy-lab` app:

- bob saw `policy-lab` before it had an access list
- as `viewer`: application overview **200**, application PATCH **403**, member
  add **403**, environment PATCH **403**, database list/create **403**
- as `developer`: environment PATCH **200**
- with another app member remaining, removing bob made the overview **403** and
  the API list and dashboard hide `policy-lab`
- organization owner alice managed members and saw the dashboard access list;
  CLI `app-members` and MCP `list_application_members` returned the rows

## Usage metering

`usage:collect` snapshots live CRs into hourly `usage_records` buckets:
environment replicas (`replica_seconds`), scheduler CronJobs
(`cronjob_seconds`), database storage (`gib_seconds`), cache memory
(`mib_seconds`), and queue workers (`worker_seconds`). The scheduler runs it
hourly at minute 5; `--dry-run` prints the live rows without writing.

`GET /api/usage?days=7&organization=local` sums buckets by kind and by
application; `GET /api/usage/current` reads the CRs for a live view. Dashboard
`/usage`, CLI `usage`, and MCP `get_usage` expose the same report.

Verified: two consecutive `usage:collect` runs both reported **3** buckets and
the API still showed **3** records, so the hourly upsert does not duplicate.
Totals were `compute 3600 replica_seconds` for staging (production and PR 7
had 0 replicas), grouped under `siren`; the organization filter returned the
same total, an unknown org returned **404**, and the dashboard page loaded the
report and 3 live rows.

## Environment grants

`environment_members` adds an explicit grant for one environment. Application
roles stay the baseline; a grant can elevate a user who is blocked at the
application level (for example, a contractor who can deploy to staging but
cannot open the application overview). Environment admins can manage grants;
environment developers can deploy and edit that environment.

API: `GET/POST /api/environments/{environment}/members` and
`DELETE /api/environments/{environment}/members/{member}`. Dashboard environment
pages show the grant list and add/remove forms to application or environment
admins. CLI `env-members`/`env-member-add`/`env-member-remove`; MCP
`list_environment_members`/`set_environment_member`/`remove_environment_member`.

Verified with bob (denied at the application level by a viewer-only app list):

- environment PATCH **403** before the grant
- after a `developer` grant, PATCH **200** while the application overview stayed
  **403**; a `viewer` grant cannot list the member list (**403**)
- after an `admin` grant, bob listed and added environment members
- removing the grant returned PATCH to **403**
- CLI, MCP, and the dashboard (members + `can_manage_members`) matched

## Database, cache, and queue grants

`resource_grants` adds an explicit grant for one managed CR. Application roles
stay the baseline; a grant elevates a user who is blocked at the application
level, and resource admins can manage their own grant list. The same table
covers `Database`, `Cache`, and `Queue`.

API: `GET/POST /api/resources/{kind}/{name}/grants` and
`DELETE /api/resources/{kind}/{name}/grants/{grant}`, where kind is `database`,
`cache`, or `queue`. Dashboard resource pages show grants and add/remove forms.
CLI `resource-grants`/`resource-grant-add`/`resource-grant-remove`; MCP
`list_resource_grants`/`set_resource_grant`/`remove_resource_grant`.

Verified with bob (denied at the application level by a viewer-only app list)
and a database `grant-db`:

- `GET /api/databases/grant-db` **403** before the grant
- after a `viewer` grant, GET **200** while PATCH stayed **403**
- after a `developer` grant, PATCH **200**
- the application database list stayed **403** (the grant is resource-scoped)
- removing the grant returned GET to **403**
- CLI, MCP, and the dashboard (`can_manage_grants` + grant rows) matched

## Usage-based organization quotas

Organizations carry rolling 30-day caps for metered usage:
`max_compute_seconds`, `max_database_gib_seconds`, `max_cache_mib_seconds`, and
`max_queue_worker_seconds`. `quotas::enforce_usage` sums usage records for the
last 30 days before a deploy, rollback, retry, or database/cache/queue create,
and returns **409** once the cap is reached. The organization dashboard shows
used/limit/percent, and the API overview includes the same rows.

Verified with the `local` organization (3,600 compute seconds already metered):

- setting `max_compute_seconds=1` made staging deploy return **409** with the
  used/limit message; resetting it restored deploys
- setting `max_database_gib_seconds=0` blocked database creation with **409**
  and no CR was created; resetting restored creation
- the dashboard quota form set the compute cap (deploy then **409**) and cleared
  it (reset **302**); the organization page rendered the four usage rows

## Environment variable import/export

`GET /api/environments/{environment}/variables/export` returns a `text/plain`
`.env` attachment of the non-secret variables; `POST .../variables/import` takes
`{ "content": "..." }`, skips comments/blank lines, strips an optional `export `
prefix and surrounding quotes, validates keys, and merges. CLI `env-export` and
`env-import`.

Verified: staging exported 20 variables; importing `IMPORTED_FLAG="hello world"`
and `EXPORTED_VAR=plain` produced those values, the second export quoted the
spaced value, the CLI round-trip worked, and both variables were deleted
afterwards.

## Environment password protection

`POST /api/environments/{environment}/protection` writes a
`{environment}-basic-auth` Secret (`username`, `password`) and sets
`spec.basicAuthSecret` on the Environment CR. The gateway resolves the secret
(cached 15s), challenges with `WWW-Authenticate: Basic`, and compares both
halves in constant time. `DELETE .../protection` removes the Secret and clears
the field. CLI `protect`/`unprotect`, MCP `protect_environment`/
`unprotect_environment`.

Verified: protecting `staging` created the Secret and CR field through the API,
CLI, and MCP; an unauthenticated request returned **401** with
`WWW-Authenticate: Basic realm="Stratus"`, a wrong password returned **401**,
correct credentials passed the auth check (the host-run gateway then reached
the proxy stage), and unprotecting removed the Secret and field. Preview
environments inherit the base environment's `basicAuthSecret`.

Verified in cluster after rebuilding and importing the gateway image:
protecting `staging` made the gateway answer **401** with
`WWW-Authenticate: Basic realm="Stratus"`, correct credentials returned **200**,
and unprotecting returned **200** without credentials again.

## Audit CSV export

`GET /api/audit-logs/export` runs the same filters as the JSON list and returns
`text/csv` with a download disposition; fields containing commas, quotes, or
newlines are quoted. CLI `audit-export` writes the file.

Verified: 50 events plus a header row were returned with
`content-type: text/csv`; `action=token.rotated` returned only rotated-token
events; the CLI wrote a 21-line file.

## Variable editing, app moves, scaling controls

The environment page adds/removes single variables and edits replicas,
scale-to-zero, sleep timeout, and the scheduler. The application page moves an
app to another organization where the user is an admin (source) and member
(target).

Verified: adding `UI_ADDED=hello` returned **302**, appeared in the list, and
removing it returned **302**. Moving `move-app` to a temp organization returned
**302** and its `organization_id` changed. Setting replicas 2 / sleep 120 /
scheduler true updated the CR, scaled the Deployment to 2, and created
`staging-scheduler`; reverting removed both.

## Extensions, resource deletes, and cancel

The database page edits extensions (comma-separated); resource detail pages
delete databases/caches/queues; the deployment page cancels a run.

Verified: saving `vector, pgcrypto` updated the CR, the operator's extension Job
completed, and `pg_extension` listed both; an invalid name returned **422**.
Deleting a temp cache returned **302** and removed the CR. Cancelling a
succeeded deployment returned **409** (not cancellable), confirming the route.

## Dashboard view scoping

A dashboard session backed by a user only lists applications and organizations
they belong to; direct URLs to another organization's application or
organization page return **403**. Password-only sessions keep full access.

Verified with a member of a temp `scope-lab` only: the home page listed
`scope-app` (not `siren`), `/organizations` listed only `scope-lab`,
`/applications/siren` and `/organizations/local` returned **403**, and
`/applications/scope-app` returned **200**. The legacy password session still
listed both applications.

## Backup delete and log download

The backups page deletes a dump (session POST → API delete), and the deployment
logs page downloads the stored log as `text/plain`.

Verified: the log download returned **200** `text/plain` with
`prebuilt image siren:linux`; deleting a temp backup returned **302** and the
Job disappeared.

## Application page

`/applications/{slug}` now lists the application's environments (name, branch,
status, link) and previews (PR number, branch, host, status) instead of only
metadata. Verified: the page rendered `Applications/Show` with production,
staging, and PR 7, plus five environment rows including two orphaned test rows,
which were removed through the API (`siren-pr-960`, `siren-pr-961`).

## Resource pagination and variable list

Database, cache, and queue lists accept `limit`/`offset` (API, CLI, MCP), and
the environment page lists its variables.

Verified: with two temp caches, `?limit=1` returned 1, `?limit=1&offset=1`
returned the second, the CLI printed one row, and MCP `list_caches` with
`limit: 1` returned one. The staging page listed 20 variables.

## Preview detail page

`/previews/{id}` shows the PR, branch, host, and status with links to open the
preview and to refresh its database branch or delete it.

Verified: `/previews/2` (PR 7) returned **200** with host `pr-7.siren.local` and
status `ready`.

## Resource and organization pages

`/databases/{name}`, `/caches/{name}`, and `/queues/{name}` show the spec/status
and edit storage/retention/schedule, size/policy, and workers/queue name.
`/organizations/{slug}` manages members (add, role, remove) and lists apps.

Verified: database storage 2 GB + retention 5 + `0 3 * * *` landed on the CR;
cache size 320 + `volatile-lru` landed; a queue moved to 2 max/desired workers
with 2 replicas. Adding `orgmate@example.test` as member, promoting to admin,
and removing all returned **302** and matched the API list.

## Dashboard user login

Users can carry a bcrypt password (`create_user`/`user-password`/PATCH). The
login form accepts an optional email: with one, the password is verified
against the user's hash and the session stores their id; without one, the
legacy `STRATUS_DASHBOARD_PASSWORD` gate still works. The dashboard middleware
loads that user into the access task-local, so the same role checks used by the
API apply to web actions (application/environment delete requires admin,
organization delete requires owner).

Verified: a member login got **403** deleting a temp application; after
promotion to admin the same click returned **302**; the legacy shared password
still logs in; `password_hash` never appears in user JSON.

## Dashboard clone and .env

The environment page clones an environment and imports/exports `.env` files with
the session.

Verified: cloning staging as `staging-copy` returned **302** and created the CR
(deleted afterwards); the export link returned **200** with 20 variables; a
textarea import of `UI_VAR="from ui"` returned **302** and appeared in the
export.

## Dashboard deployments and deletes

The environment page links to a deployments list (`Environments/Deployments`)
and both the application and environment pages can delete with a confirm.

Verified: the deployments page listed releases 65–62; deleting a temp
environment returned **302** and removed its CR; deleting a temp application
returned **302** and removed it from the API list.

## Dashboard protection and metrics

The environment page protects/unprotects hosts with a username/password form,
links to a metrics page, and the backups page shows the cron schedule.

Verified: protecting from the page returned **302**, the gateway answered
**401** unauthenticated and **200** with credentials, and unprotecting returned
the gateway to **200**. The metrics page returned **200** with
`ready_replicas: 1` and one pod. A scheduled database's backups page showed
`0 2 * * *`.

## Dashboard creation forms

The resources page creates databases, caches, and queue workers; the
application page creates environments.

Verified: each POST returned **302** and the CR appeared (`ui-created-db`,
`ui-created-cache`, `ui-created-worker`, `ui-env`); all were deleted through the
API afterwards.

## Audit log page

`/audit` renders the 200 newest events with action/actor filters (GET).

Verified: **200** with 178 events; `?action=token.rotated` returned only rotated
token events.

## Dashboard resource actions

The resources page pauses/resumes databases and caches and triggers the queue
autoscaler through session-authenticated POSTs.

Verified: pausing `ui-pause-cache` returned **302** and scaled its Deployment to
**0**; resuming returned **302** and one ready replica; the autoscale button
returned **302**.

## Dashboard deploy and previews

The environment page deploys a prebuilt image (empty image → **422**), and the
application page creates a preview (PR + branch) and deletes previews.

Verified: deploying `siren:linux` from the page returned **302** and created
deployment **64** (`succeeded`); creating PR **1234** returned **302** and
appeared as `provisioning`; deleting it returned **302** and left only PR 7.

## Dashboard actions

The environment page has a session-authenticated Restart button and the
deployment page a Retry button; both POST with the shared CSRF token and
redirect back.

Verified: Restart returned **302** and changed the Deployment's
`kubectl.kubernetes.io/restartedAt` annotation; Retry returned **302** and
created deployment **63** (`succeeded`) from the stored image.

## Dashboard managed-resources page

`/applications/{slug}/resources` renders the Inertia `Applications/Resources`
page with the application's databases, caches, and queues (name, engine/size/
workers, readiness). The application page links to it, and Vite assets were
rebuilt (`app-CxYemCAJ.js`).

Verified: after logging in with the dashboard password, the page returned
**200**, its `data-page` payload contained the `Applications/Resources`
component and the temp cache (`ui-cache`, 256 MB), and the built JS asset
returned **200**.

`/databases/{database}/backups` renders `Databases/Backups` with each dump's
name, status, and start time, and a download link that reuses the backup reader
through the dashboard session. The resources page links each database to it.

The page also has a Restore button (session-authenticated POST with CSRF). A
restore now resets the `public` schema before replaying the dump, so it reflects
the backup rather than appending to current data.

Verified: an on-demand backup of a temp database completed; the page listed it
as `succeeded`; downloading through the session returned **200**
`application/sql` (724-byte dump). With two rows in the table, restoring the
one-row dump through the page returned **302** and left exactly **1** row;
deleting the database removed the backup Job.

`/organizations` renders `Organizations/Index` with each organization's
application count and quotas; the dashboard links to it. Verified: **200** with
the `Local` org, one application, and unlimited quotas.

## Queue autoscaling

A scheduled task (`queues:autoscale`, every minute) reads each `Queue` CR, pulls
its backlog depth from Valkey (`queues:{name}`), and patches `desiredWorkers`
between `minWorkers` and `maxWorkers`. `STRATUS_QUEUE_JOBS_PER_WORKER` (default
20) controls how many pending jobs one worker is expected to drain. The operator
clamps `desiredWorkers` and renders it as the worker Deployment replica count.
`POST /api/queues/autoscale` (CLI `queue-autoscale`, MCP `autoscale_queues`)
triggers the same logic with an optional dry run.

Verified live with a queue created with 5 max workers and a non-consuming
command: idle backlog scaled it to **1**, 60 queued jobs scaled it to **3**, and
draining returned it to **1**; `schedule:list` shows the task running every
minute. The queue was deleted afterwards.

## Point-in-time recovery

Managed Database pods run with `wal_level=replica`, `archive_mode=on`,
`archive_command` copying segments to `/archive/wal/<name>` on a per-database
`<name>-wal` PVC (2 Gi, RWO, so multiple databases can live on different
nodes), and `archive_timeout=30`. A `pg_hba.conf` ConfigMap adds scram
replication from the cluster (the stock image only allows localhost). A 01:00
CronJob runs `pg_basebackup -Ft -z` into `/archive/base/<name>/<epoch>`, keeps
the two newest bases, and prunes WAL older than seven days.

`POST /api/databases/{database}/restore-to-time` takes an RFC3339 `to_time` and
an optional `target` name. It builds a Job that picks the newest base at or
before the target, extracts it into an emptyDir, writes `recovery.signal`,
`restore_command`, and `recovery_target_time`, starts a second Postgres on
5433, waits for promotion, and dumps the recovered cluster into a new database
on the live server. CLI `database-restore-time`, MCP `restore_database_to_time`.

Verified end to end twice (shared and per-database WAL PVCs): a base backup,
then row 1, a target time, then row 2; the restore promoted at the target and
the new database contained only row 1 while the live database still had both.
`to_time` must be at least 60 seconds old, otherwise the API returns **422** so
the WAL has time to archive; a target with no archived WAL after it still
fails with `recovery ended before configured recovery target was reached`.

## Database and cache pause/resume

`POST /api/databases/{database}/pause|resume` (and the cache equivalents) set
`spec.paused` on the CR; the operator renders the managed Deployment with
`replicas: 0` while paused and `1` on resume. Volumes and credentials stay, so a
resume comes back with the same data. Exposed as `database-pause`/`-resume`,
`cache-pause`/`-resume`, and the `pause_database`/`resume_database`/
`pause_cache`/`resume_cache` MCP tools.

Verified live: `pause-db` and `pause-cache` scaled to **0** replicas on pause and
back to **1** ready replica on resume, through the API, CLI, and MCP; both were
deleted afterwards with no leftover Deployments, Pods, or PVCs.

## Idle database/cache sleep with wake-on-connect

`spec.sleepAfterSeconds` (API/CLI/MCP `sleep_after_seconds`) turns on idle
sleep. The operator then:

- points the managed Service at a `<name>-wake` Deployment (the wake proxy)
  instead of the workload;
- creates a `<name>-direct` Service the proxy uses to reach the workload pods;
- grants the shared `stratus-wake-proxy` ServiceAccount a namespaced Role to
  patch Deployments and read Endpoints/Pods.

The proxy listens on the service port, scales the Deployment from 0 to 1 on the
next TCP connection, waits for a ready endpoint, and then splices bytes. After
`sleepAfterSeconds` with no connections it sets `stratus.dev/asleep=true` and
scales the Deployment to 0. The operator keeps that replicas value (and reports
`status.sleeping`) rather than fighting the proxy.

Verified live:

- `sleep-lab` (Postgres, 30s): slept to **0** replicas with the annotation and
  `status.sleeping=true`; a `psql` Job through the Service woke it and returned
  `4` databases in **17s**; the annotation cleared and replicas returned to 1.
- `sleep-cache` (Valkey, 20s): slept to **0**; `valkey-cli -h sleep-cache ping`
  returned **PONG** in **5s** and the Deployment returned to 1.
- Setting `sleep_after_seconds: 0` deleted the proxy Deployment and direct
  Service and restored the original Service selector.

## Persistent caches

Managed caches now mount a per-cache PVC (`<name>-data`, at least 1 GiB) and
run Valkey with `--appendonly yes --appendfsync everysec --dir /data`. The
Deployment uses `Recreate`, so a single RWO volume is never attached to two
pods. Pause, idle sleep, and resume all keep the volume and replay the AOF.

Verified with `persist-cache` (256 MB, 15-second idle sleep):

- the operator created a bound `persist-cache-data` PVC and a Valkey pod with
  AOF enabled
- `valkey-cli set persist-key persist-value` returned **OK**
- after the idle sleep scaled the Deployment to **0**, the PVC stayed Bound
- `valkey-cli get persist-key` woke the cache and returned **persist-value** in
  **5s**

## Backup verification drills

`POST /api/databases/{database}/backups/{backup}/verify` starts a Job that:

1. `createdb drill_<stamp>` on the same Postgres server,
2. restores the dump with `psql -v ON_ERROR_STOP=1`,
3. counts `information_schema` tables,
4. drops the scratch database via an `EXIT` trap.

The API waits for the Job, reads its log marker, deletes the Job with
background propagation, records `backup.verified`, and returns
`{verified, tables}`. The dashboard backups page has a Verify button; CLI
`database-backup-verify`; MCP `verify_backup`.

`backups:verify` runs the same drill for the latest succeeded backup of every
database, daily at **04:00**; `--dry-run` lists the candidates without
restoring. Verified after a `sched-drill` backup: the dry run listed
`sched-drill -> sched-drill-backup-1796565167`, the real run printed
`verified (1 tables)` / `1 verified, 0 failed` in **4s**, and the audit log
recorded the drill.

Verified with a fresh `drill-db` containing a `drill_check` table:

- a successful backup (3 rows) verified in **4s** with `{"verified":true,"tables":1}`
- no `drill_*` database remained and the Job/Pod were cleaned up
- verifying a missing backup returned **503** with the psql error and left no
  Jobs or Pods behind
- CLI and MCP returned the same table count

## Backup failure alerts

`POST /api/backups/alert` (CLI `backups-alert`, MCP `send_backup_alerts`)
groups every database by its application's organization and emails
`notification_email` when the latest backup failed, or when the latest
successful backup is older than `STRATUS_BACKUP_STALE_HOURS` (default 48).
Databases with no backups, and backups still running, are skipped;
`backups:alert` runs the check daily at **04:15**.

Verified with a suspended probe Job labeled `stratus.dev/backup=alert-probe-db`
and `status.failed=1` plus a temporary Database CR: the endpoint returned
`{"sent":1}` and the log mailer recorded `Backup alert: Local` with the
`alert-probe-db` failed row. The Job, CR, and notification email were removed
afterward.

## Queue pause and resume
## Queue worker bounds
## Queue backlog history
## Cache key browser
## Configurable usage alerts
## Deployment-history retention
## Database table browser
## Notification delivery retry
## Bucket object preview
## Cache value preview
## Database activity
## Per-environment security headers
## Environment IP allowlist
## Per-environment rate limits
## Installed database extensions
## Queue backlog purge
## Bucket object copy and move
## Environment uptime history
## Notification test delivery
## Self-service password change
## Cache memory and key history
## Per-environment HTTPS redirects
## Preview environments are skipped on import

Application exports include a `previews` array naming ephemeral preview
environments. Import previews and imports now skip any manifest environment
whose slug appears in that array, reporting `skipped_previews` instead of
recreating the preview as a paused environment. The import page notes the
skipped slugs.

Verified with the Siren export (environments `siren-pr-7`, `production`,
`staging`; preview `siren-pr-7`): the preview plan listed
`probe-production`/`probe-staging` with `skipped_previews: ["siren-pr-7"]` and
`creatable: true`; the real import created only those two environments and
reported the skipped preview. Deleting `import-probe` left zero `probe-*`
environments and no application row.

## Application import

`POST /api/applications/import` takes `organization_id`, a version-1 export
`manifest`, `confirm`, and optional `slug`, `name`, and `prefix`. It checks
organization membership and app quotas, refuses an existing app or any
colliding environment/resource name, creates the app from the manifest config,
recreates Database/Cache/Queue CRs as `<prefix><old-name>` with
`application` set to the new app (Queue `environment` is remapped), and creates
each environment under `<prefix><old-slug>` (default prefix `<slug>-`).
Imported environments are `paused` with `replicas: 0`, get a fresh host
`<new-slug>.<base-domain>`, have resource links and URL hosts rewritten to the
new resource names, and lose any `[redacted]` env values (reported).
Canary/HPA/scaling fields are removed. Custom domains whose hostname is free
are recreated as `pending` Domain rows and added to the environment's `hosts`;
colliding hostnames are skipped and counted. Bucket metadata is always recreated when the manifest has an endpoint and
bucket name; when the manifest also carries
`access_key_id`/`secret_access_key` (an export with `include_secrets=true`)
the `<new-name>-env` credentials Secret is created immediately, otherwise the
bucket is counted under `pending_bucket_credentials` and keys can be added
later with `PATCH /buckets/{name}` or the bucket page. A failure rolls back created resources, buckets, environments, and
the app. Deleting an application now also removes its Bucket rows and
credential Secrets. CLI `app-import` and MCP
`import_application` wrap the endpoint.

Verified with a source app (`imp-src`) holding a database (`src-db`), a cache
(`src-cache`), and an environment whose `DATABASE_URL`/`REDIS_URL` and
`resources` referenced them. Importing as `imp-dst` with prefix `dst-`
reported 1 environment and 2 resources; CRs `dst-src-db` and `dst-src-cache`
were created with `application: imp-dst`; the imported environment
`dst-imp-src-prod` was paused with resources `["dst-src-db",
"dst-src-cache"]`, `DATABASE_URL` host `dst-src-db`, and `REDIS_URL`
`redis://dst-src-cache:6379`. Deleting both apps removed the resources,
environment CRs, pods, and PVCs. Earlier, an Siren import (3 environments, no
managed resources) verified paused envs/new hosts/redacted keys and 409 on
re-import; re-importing a colliding resource also returns 409.

A manifest with a `dom-import.siren.local` domain imported as `dom-dst`
created 1 domain row (`pending`) and set the environment hosts to
`["dst2-dom-source.siren.local", "dom-import.siren.local"]`. Importing the
same manifest as `dom-dst2` reported `skipped.domains: 1` and kept only the
default host. Deleting both apps removed the environment CRs and domain rows.

A source app with a bucket (`src-bucket`, keys `AKIA_TEST`/`SECRET_TEST`)
exported without secrets produced a manifest with no `access_key_id`; importing
it reported `buckets: 0, skipped.buckets: 1` and created no Secret. Exporting
with `include_secrets=true` and importing as `bkt-dst2` with prefix `dstb2-`
created the `dstb2-src-bucket` row and a `dstb2-src-bucket-env` Secret whose
`AWS_ACCESS_KEY_ID` decoded to `AKIA_TEST`. Deleting all three apps removed
the bucket rows and every `*-env` Secret (the first run exposed that bucket
rows and secrets were left behind; the cascade was fixed and re-verified). A
credential-less manifest bucket imported as `pend-app`/prefix `p-` created
`p-pend-bucket` with no Secret and `pending_bucket_credentials: 1`; PATCHing
`LATER_KEY`/`LATER_SECRET` created the Secret, and deleting the app removed
both the row and the Secret.

## Dashboard application import

`/applications/import` is a dashboard page for the import flow: paste a
manifest, choose an organization, optionally override slug/name/prefix, and
Preview. The preview POST calls the same planning code as the JSON endpoint
and renders planned application, environments, resources, buckets, conflicts,
and `creatable`; the Confirm form (disabled on conflicts) posts to
`/applications/import/execute`, which runs the normal import and redirects to
the new application. Confirmation carries the manifest and selected
organization through hidden fields.

Verified as the dashboard admin: the page returned 200; previewing a small
`web-imp` manifest with prefix `web-` returned `creatable: true` and the
`web-production` environment; Confirm returned 302 to `/applications/web-imp`,
and the `web-production` Environment CR existed with the new app. Previewing a
manifest with slug `siren` returned `creatable: false` and
`application siren exists`. Deleting the imported app removed its environment
CR with no pods left.

## Authorization coverage fixes

An audit of deployment handlers found missing ownership checks. Now:
`GET /deployments/{id}` (page and JSON), build logs (page, download, raw),
deployment comparison (both sides), releases, cancel, and environment metrics/
deployments pages all require the matching environment grant (view; cancel
requires write). `GET /api/buckets/{name}` requires application view, and
application creation (API and dashboard) requires organization membership.

User and API-token management now requires a platform administrator: dashboard
users must hold Owner/Admin in at least one organization
(`access::require_platform_admin`), while API tokens (no current user) keep
operator-wide access. `POST /databases/{db}/restore-to-time` and the
database extensions form now require database write.

Verified with a private application (`private-app`, one environment
`private-prod`, one succeeded deployment with `TOP SECRET BUILD LOGS`) that had
only Alice as an application member. Bob (organization member, not an app
member) logged in and received 403 for the deployment page, logs, environment
metrics, environment deployments, `/users`, `/tokens`, user creation, and token
creation (with the page's `scopes[]` form); his API call returned 401. No user
or token rows were created. The legacy dashboard session returned 200 for the
deployment page and the users/tokens pages, proving the checks are not breaking
authorized access. Deleting the app cascaded the environment and deployment
(0 rows left).

Organization management was also tightened: `PATCH /organizations/{org}`
requires Admin, the dashboard quota form requires Admin, `/audit` requires a
platform administrator, and `GET /api/organizations` / show / overview are
limited to the caller's memberships. Bob (member) received 403 for `/audit`
and the quota POST while still seeing the organization page; the admin session
returned 200 for `/audit` and 302 for the quota save.

## Scheduled task run history

Scheduled maintenance callbacks now run through a tracker that records
`started_at`, `finished_at`, `status` (`succeeded`/`failed`), and `error` in
`scheduled_task_runs`, pruning rows older than seven days. The schedule
registers tracked wrappers, so every task is covered. `/schedules` (and
`GET /api/scheduled-runs`) shows the latest run for all 15 expected tasks,
using `never` for tasks without a recorded run; CLI `schedules` and MCP
`list_scheduled_runs` expose the same data. Migration
`2027_01_07_000000_create_scheduled_task_runs_table` adds the table.

Verified by adding the table and running `schedule:run`: `autoscale_queues`
executed in 16 ms and a `succeeded` row appeared. The API, CLI, MCP, and
`/schedules` page each reported 15 tasks with `autoscale_queues: succeeded`
and the rest `never`, matching the table.

`POST /api/scheduled-runs/{task}/run` (with confirm) runs any whitelisted task
through the same tracker; the page has a Run now form per task, CLI
`schedules-run`, and MCP `run_scheduled_task`. It requires a platform
administrator. Verified: no confirm returned 422 and an unknown task 404;
`queue_history`, `cache_stats` (CLI), and `prune_audit` (MCP) each returned
succeeded and added rows to `scheduled_task_runs`; Bob (member) received 403
for the web run.

## Global gateway route table

`GET /api/routes` lists every host from visible organizations' Environment CRs
with application, environment, paused/scale-to-zero state, and ready replicas.
`/routes` renders the same table in the dashboard with environment links,
linked from the dashboard header; CLI `routes` prints host/application/
environment and MCP `list_routes` returns the JSON.

Routes also carry TLS state (`missing`/`ok`/`due`/`expired`, issuer, days
remaining) from the gateway certificate secret and the Database Domain status
(`verified`/`pending`) when a custom domain row exists.

Verified with the current cluster: 4 routes (`127.0.0.1`, `pr-7.siren.local`,
`siren.local`, `staging.siren.local`); staging reported 1 ready replica and the
others 0, matching the CRs. All four initially reported `tls: missing` and no
custom domain. Adding `example.com` to staging, verifying it, and reloading
showed `example.com` with `tls.state: ok`, a 90-day certificate, and
`domain_status: verified`; CLI printed the TLS column. Deleting the domain,
rolling the gateway, and recreating the port-forwards removed the route and
restored staging/HTTPS 200.

The route table's Issue/Renew TLS button posts to
`/routes/{host}/issue` (API `POST /api/routes/{host}/issue`). The handler finds
the Environment CR serving the host, requires write access to its application,
issues through the configured issuer, audits `route.certificate_issued`, and
returns the certificate summary. Verified by issuing for
`staging.siren.local` (API), `siren.local` (CLI `routes-issue`), and
`pr-7.siren.local` (MCP `issue_route_certificate`): each returned
`cert-manager:stratus-ca`, 89 days, `ok`; the route table then showed `ok` for
all three, `127.0.0.1` stayed `missing`, and an unknown host returned 404. The
gateway rolled; port-forwards were recreated and prod/staging/HTTPS returned
200.

The route table and `GET /api/routes` accept `application`, `state`
(`active`/`paused`/`scale_to_zero`), and `tls` (`ok`/`due`/`expired`/`missing`)
filters; the page has matching form controls, CLI takes the same flags, and MCP
accepts them on `list_routes`. Verified: `tls=ok` returned the three
certificate-bearing hosts, `tls=missing` returned only `127.0.0.1`,
`application=siren&tls=missing` returned `127.0.0.1`, and the page/CLI/MCP
matched.

## Environment variable diff

`GET /api/environments/{env}/variables/diff?with=<slug>` compares non-secret
variables and returns `only_left`, `only_right`, `changed` (`key`, `left`,
`right`), `same_count`, `differences`, and a `secrets` block comparing secret
**names** only (`only_left`, `only_right`, `same_count`, `differences`; values
are never read). It requires view access to both environments; missing `with`
is 422 and an unknown slug is 404. The dashboard has a Compare variables page
(linked from the environment page) with an environment picker and secret-key
section, CLI `env-vars-diff <env> --with <env>`, and MCP `diff_env_vars`.

Verified staging vs production: 8 differences and 16 identical values, with
`FEATURE_FLAG` only in staging, `MAIL_MAILER`/`SEARCH_ENGINE`/`SERVER_*` only in
production, and changed `APP_URL`, `REVERB_HOST`, and `REVERB_PORT` values.
The API, dashboard props, CLI, and MCP all reported the same result; missing
`with` returned 422 and `with=nope` returned 404. Secret keys differed as
expected: staging had `CLONE_MARKER` and production had none, which the API,
dashboard props, and CLI all reported without exposing values.

## Queue backlog CSV export

`GET /api/queues/{queue}/history/export?hours=` returns
`<queue>-history.csv` (`sampled_at,depth`) for the last 1-720 hours (default
24); the queue page links to it, CLI `queue-history-export`, MCP
`export_queue_history`. Verified with a paused `hist-probe` queue and three
seeded samples: the API returned the attachment header plus 12/8/3 rows, CLI and
MCP returned the same CSV, the dashboard route returned 200 with 4 lines, and
the queue, samples, and worker Deployment were removed.

## Queue scale hints

`GET /api/queues/{queue}/scale-hint` returns a read-only recommendation from the
same math the autoscaler uses: current backlog depth, 24h average and peak from
`queue_depth_samples`, jobs per worker (`STRATUS_QUEUE_JOBS_PER_WORKER`, default
20), min/max/current workers, the suggested worker count (clamped), and an
`action` of `scale_up`, `scale_down`, `steady`, or `paused`. When the last hour
has at least two samples, it also reports `drain_per_minute` (positive drops in
depth over elapsed minutes) and `eta_minutes` (current depth divided by the
drain rate). The queue page shows it under the backlog sparkline; CLI
`queue-scale-hint`; MCP `queue_scale_hint`.

Verified with a throwaway paused `hint-probe` queue: with 45 items pushed to
`queues:{hint-probe}`, the API returned depth 45, suggested 3 workers, current
1, and `paused`; CLI printed the same line, the dashboard props carried the hint,
and MCP (with 5 items) returned suggested 1. The queue, its worker Deployment,
and the Redis key were deleted; no pods remain.

The drain forecast was verified with seeded samples 10 minutes apart (100 → 40)
and 40 items left in `queues:{hint-probe2}`: the hint returned
`drain_per_minute: 6.0`, `eta_minutes: 7.0`, average 70, and peak 100, matching
the CLI output (`draining ~6/min, ETA 7m`), MCP, and dashboard props. The queue,
its deployment/pods, the Redis key, and the seeded samples were removed.

## Database parameter editor

`GET /api/databases/{db}/parameters` reads an allowlist of ten settings from
`pg_settings` (`work_mem`, `maintenance_work_mem`, `effective_cache_size`,
`shared_buffers`, `max_connections`, `random_page_cost`,
`checkpoint_completion_target`, `autovacuum_max_workers`,
`idle_in_transaction_session_timeout`, `statement_timeout`) with unit, source,
`pending_restart`, and `requires_restart`. `PUT
/api/databases/{db}/parameters/{name}` validates the name against the allowlist
and the value against a strict charset and type rules, then runs `ALTER SYSTEM
SET` plus `pg_reload_conf()` as separate statements (a multi-statement psql call
fails with "ALTER SYSTEM cannot run inside a transaction block"). It requires
database write and audits `database.parameter_set`. The database page lists the
settings with per-row Save forms; CLI `database-parameters` /
`database-parameter-set`; MCP `database_parameters` / `set_database_parameter`.

Verified with a throwaway `param-probe` database: the list returned all ten
settings with restart flags; setting `work_mem` to 8MB showed `8192 kB`; 12MB
and 16MB (dashboard form, 302) showed `12288`/`16384 kB` with source
`configuration file`. Injection (`8MB; drop table users`),
`checkpoint_completion_target=2`, and `log_statement` were rejected with 422.
CLI and MCP set and read values, and the audit table recorded each change. The
database was deleted; no pods, PVCs, or CronJobs remain.

Parameter history is exposed at `GET /api/databases/{db}/parameters/history`
(`limit` default 20, max 100), reading `database.parameter_set` audit entries
newest first with actor, parameter/value metadata, and timestamp. The database
page lists the last ten changes under the parameters table; CLI
`database-parameter-history`; MCP `database_parameter_history`. Verified on a
fresh `param-probe`: the endpoint returned the four earlier entries, a new
`maintenance_work_mem = 128MB` change appeared first in the API, CLI, MCP, and
dashboard props, and the database was then deleted (0 pods, 0 PVCs).

## Deployment duration

Deployment JSON (environment list, single deployment, dashboard props, and MCP
`list_deployments`) now includes `duration_seconds`, computed from `started_at`
to `finished_at` (falling back to the last status update). The environment
deployments table has a Duration column (`Ns` or `Nm Ms`).

Verified on Siren's history: deployments 91, 90, and 89 reported `0` seconds in
the API, single-deployment response, MCP, and dashboard props, matching their
sub-second prebuilt-image transitions.

`GET /api/environments/{env}/deployments/durations?days=` summarizes starts in
the window (1-90 days, default 7) as `count`, `average_seconds`,
`p50_seconds`, `p95_seconds`, `max_seconds`, and histogram `buckets` (`under_5s`,
`under_30s`, `under_2m`, `under_10m`, `over_10m`); the deployments page shows the
summary line and bucket counts,
CLI `deployments-durations`, MCP `deployment_durations`. Verified on staging:
33 deployments averaged 6s with p50 0s, p95 4s, max 183s, and buckets
32/0/0/1/0; temporarily shifting two
starts to 120s/60s before their last update raised the average to 11s and p95 to
120s in the API, CLI, MCP, and dashboard props, and the original timestamps were
restored.

`GET /api/environments/{env}/deployments/durations/export?days=` returns
`<env>-durations.csv` (`id,status,image,started_at,finished_at,duration_seconds`);
the deployments page links to it, CLI `deployments-durations-export`, MCP
`export_deployment_durations`. Verified on staging: the API returned the
attachment header with 33 data rows, CLI and MCP returned the same CSV, and the
dashboard route returned 200 with 34 lines.

## Deployment log search

`GET /api/deployments/{id}/logs/search?q=&limit=&context=` performs a
case-insensitive line search over stored build logs and returns `query`,
`total_lines`, `match_count`, `truncated`, `matches` (`line`, `text`), and
`groups` (merged windows of `start_line`, `end_line`, and lines tagged
`matched`). Limits default to 500 (max 2000) and context to 0 (max 10); missing
`q` is 422 and a deployment without logs is 404. The deployment log page has a
search form with a context selector that renders numbered groups, CLI
`deployment-logs <id> --grep <text> --limit <n> --context <n>`, and MCP
`search_deployment_logs` (`context`).

Verified on deployment 91. With seeded multi-line logs, `q=error&limit=2`
returned `match_count: 3`, `total_lines: 7`, `truncated: true`, and lines 4-5;
`q=SIREN` matched case-insensitively, `q=zzz` returned zero matches, and a
missing `q` returned 422. The dashboard page props carried the same search
result, and CLI plus MCP printed the matching line. The original 27-byte log
was restored afterward.

Context was verified with seven seeded lines: `q=error&context=1` merged the
three matches into one group spanning lines 3-7 with `matched` set on 4, 5, and
7. The dashboard props reported `context: 1` and the merged group, CLI printed
the same window, and MCP returned the group.

## Global search

`GET /api/search?q=` and the dashboard `/search` page search applications
(name/slug), environments (name/slug), Database/Cache/Queue names, buckets, and
domains, filtered to what the caller can see and capped at 20 per group. The
dashboard home has a search box; CLI `search`; MCP `search_resources`.

Verified: `q=siren` returned the Siren application and the `siren-pr-7`
environment (total 2) from the API, CLI, MCP, and dashboard props; `q=staging`
returned only the staging environment; an empty query returns no results.

Pressing `/` outside an input jumps to `/search` (the dashboard search form
shows the hint). The built bundle contains the keydown guard and
`location.assign("/search")`, and the search API still returns 200.

## Metric sample retention

`POST /api/metrics/prune` (platform admin) prunes
`route_traffic_samples`, `queue_depth_samples`, `cache_stat_samples`, and
`environment_health_samples` older than `older_than_days` (1-365, default 7).
It defaults to `dry_run: true` and reports per-table matched counts; a real run
returns deleted counts and audits `metrics.samples_pruned`. CLI
`metrics-prune [--confirm]`, MCP `prune_metric_samples`.

Verified by inserting one 30-day-old row into each table: the dry run matched
4 (one per table), the CLI with `--confirm` deleted 4, MCP then reported 0, and
all four rows were gone with the audit entry recorded.

The schedules page also has a Prune samples form (admin, days input, browser
confirmation) posting to `/schedules/prune-samples`. Verified with four seeded
old rows: the form returned 302 to `/schedules`, all four rows were deleted, and
`metrics.samples_pruned` recorded `deleted: 4`.

## Gateway gzip compression

The gateway wraps its router in `CompressionLayer` (tower-http
`compression-gzip`), so responses honor `Accept-Encoding: gzip` and carry
`content-encoding: gzip` plus `vary: accept-encoding`; uncompressed requests are
unchanged. Verified on staging: the Siren HTML dropped from 2079 bytes to 760
bytes with gzip, `curl --compressed` produced a body identical to the plain
response, and HTTPS still returned 200.

## Route threshold alerts

Each application can set `traffic_alert_5xx` and `wake_alert_ms` (0/null
falls back to the platform env defaults). `STRATUS_ROUTE_5XX_ALERT` (response
count) and `STRATUS_ROUTE_WAKE_ALERT_MS` (wake latency) enable the global
defaults, both off at 0. The dashboard application settings form and CLI
`app-update --traffic-alert-5xx/--wake-alert-ms` edit the per-application
thresholds. The `route_alerts` task runs every
five minutes and maps each host to its application through the Environment CRs,
then POSTs `route.errors`/`route.wake_slow` to the application's notification
URL and emails its notification address. `route_alert_states` deduplicates per
host and kind for one hour unless the value escalates. `POST /api/routes/alerts`
runs it on demand (CLI `routes-alerts`, MCP `send_route_alerts`).

Verified with `STRATUS_ROUTE_5XX_ALERT=1` and a Siren notification URL pointed
at a local mock: the first call returned `{"sent":1}` and the mock received
`{"event":"route.errors","host":"staging.siren.local","errors_5xx":1,...}`; the
second call and CLI/MCP returned 0 because of the one-hour dedupe. The app URL
was reset to null, `route_alert_states` cleared, the mock stopped, and the
control plane restarted without the alert env.

Per-application thresholds were verified separately with no env defaults: CLI
`app-update siren --traffic-alert-5xx 1` showed `traffic_alert_5xx: 1` in the
API and dashboard props, `POST /routes/alerts` returned `{"sent":1}` with the
same `route.errors` payload, and the repeat returned 0. The threshold and
notification URL were reset to null, states cleared, and the mock stopped.

`GET /api/routes/alerts/history?limit=` reads `route.alert_sent` and
`route.alert_failed` audit entries, newest first; the route page lists the last
ten under Recent route alerts, CLI `routes-alerts-history`, MCP
`list_route_alerts`); `GET /api/routes/alerts/states` lists the current dedupe
rows, shown as Alert dedupe windows on the route page with CLI
`routes-alerts-states` and MCP `list_route_alert_states`. Verified against the two deliveries from the previous
loops: the API, CLI, MCP, and dashboard props all showed
`staging.siren.local · errors_5xx 1 / 1`. Two seeded state rows
(`staging.siren.local/errors_5xx/1` and `127.0.0.1/wake_slow/12104`) appeared in
the states API, CLI, MCP, and dashboard props, and were deleted afterward.

`DELETE /api/routes/alerts/states/{host}?kind=&confirm=true` (platform admin)
clears one kind or every kind for the host and audits
`route.alert_state_cleared`; the route table shows a Clear button for admins,
CLI `routes-alert-state-clear`, MCP `clear_route_alert_state`. Verified with
seeded rows: missing confirm returned 422; the API cleared one kind, CLI and MCP
cleared theirs, and the dashboard form returned 302; only the expected leftover
kind remained before final cleanup.

`DELETE /api/routes/alerts/states?confirm=true` clears every window (admin,
audited as `route.alert_states_cleared`); the dedupe section has a Clear all
button, CLI `routes-alert-states-clear-all`, MCP
`clear_all_route_alert_states`. Verified with two seeded rows: missing confirm
returned 422, then the API, CLI, MCP, and dashboard form each cleared both rows
and the audit recorded `deleted: 2`.

`POST /api/applications/{app}/route-alerts/test` sends `route.alert_test`
(host `test.siren.local`) to the application's webhook and/or email and requires
Manage; without a channel it returns 422. The settings page has a Send test
route alert button; CLI `app-route-alert-test`; MCP `test_route_alert`. Verified
with a mock: no channel returned 422, then the API, CLI, MCP, and dashboard form
each delivered the payload (4 total) and the URL was reset to null.

## Route traffic and last request

The gateway now keeps per-host counters behind its Prometheus endpoint:
`stratus_gateway_host_requests_total{host=...}`,
`stratus_gateway_host_last_request_seconds{host=...}`, and
`stratus_gateway_last_wake_milliseconds{host=...}` (the duration of the last
scale-to-zero wake). The control plane reads that endpoint through the
Kubernetes service proxy
(`/api/v1/namespaces/<ns>/services/stratus-gateway:9090/proxy/metrics`), so the
route table and `GET /api/routes` include `requests`, `last_request_at`, and
`wake_ms`.
The dashboard adds a Traffic column (`N req · 5m ago`, plus `woke in 12.1s` after
a wake), and CLI `routes` prints REQUESTS and WAKE columns. The chart now declares the gateway metrics port and grants
`services/proxy`; live clusters installed earlier need the metrics container
port and service port patched once.

Verified on kind: after importing the rebuilt gateway image and patching the
live Deployment/Service metrics port, three requests to
`staging.siren.local` showed `3` requests with a recent timestamp, `pr-7` and
`127.0.0.1` showed `1`, and an unused host showed `0`/`never`. The API, dashboard
props, and CLI all reported the same counts, and the Prometheus text exposed both
labeled metrics.

For the wake metric, production was scaled to zero (`readyReplicas: 0`,
`scaleToZero: true`); one request took 12.3s, returned 200, and the route row
reported `requests: 1`, `wake_ms: 12104`. CLI printed `12.1s` in the WAKE column
and the dashboard props carried the same value.

Traffic history is stored in `route_traffic_samples` (host, cumulative
requests, wake_ms, sampled_at; `STRATUS_ROUTE_HISTORY_DAYS`, default 7). The
`route_traffic` scheduled task samples every five minutes, and
`POST /api/routes/sample` samples on demand (CLI `routes-sample`, MCP
`sample_route_traffic`). The dashboard route table draws a small sparkline from
the last 24h per host. Verified by sampling twice around two staging requests:
the samples reported 3 hosts, staging history grew `[6, 8, 8, 8]`, and the page
props carried the same series.

The gateway also counts 5xx responses per host
(`stratus_gateway_host_responses_5xx_total{host=...}`); the route table exposes
`errors_5xx`, the dashboard shows a red `N 5xx` line, and CLI `routes` has a 5XX
column. Verified by pausing staging: the paused request returned 503, resume
returned 200, and the staging row reported 3 requests with 1 5xx in the API,
CLI, and dashboard props.

`GET /api/routes/traffic/export?hours=&host=` returns `route-traffic.csv`
(`host,sampled_at,requests,wake_ms`) filtered to hosts the caller can see, with
an optional exact host filter; `hours` is 1-168 (default 24). The route table
links to it, CLI `routes-traffic-export`, MCP `export_route_traffic`. Verified:
the export had 8 rows across `127.0.0.1` (wake 12098) and `staging.siren.local`,
`--host staging.siren.local` returned only its 4 rows, MCP returned 4 rows for
`127.0.0.1`, the dashboard route returned 200 with the attachment header, and an
unknown host returned the header only.

Wake history reuses those samples: `GET /api/routes/wakes?hours=` returns
non-null `wake_ms` samples for visible hosts, newest first; the route page shows
the last ten under Recent wakes, CLI `routes-wakes`, MCP `list_route_wakes`.
Verified: four `127.0.0.1` wakes of 12098ms from the earlier sampling run were
returned by the API, CLI, MCP, and dashboard props.

## Route table pagination

`GET /api/routes` accepts `page` (default 1) and `per_page` (default 50, max
200) alongside the application/state/TLS filters and returns `total`, `page`,
`per_page`, and `pages`. The route table shows `N hosts · page P of N` with
Previous/Next links that preserve the filters; CLI `routes` takes `--page` and
`--per-page` and prints the totals; MCP `list_routes` accepts the same fields.

Verified with four hosts at `per_page=2`: page 1 returned `127.0.0.1` and
`pr-7.siren.local`, page 2 returned `siren.local` and `staging.siren.local`
with `total 4, pages 2`. `tls=missing&per_page=1` returned only `127.0.0.1`.
Invalid `per_page` values (0, 999, `abc`) fell back to 50. Dashboard props
reported page 2 of 2, the CLI printed `4 hosts · page 2/2`, and MCP
`list_routes` with `per_page=1, page=3` returned `siren.local`.

## Route TLS removal

`DELETE /api/routes/{host}/certificate` removes a routed host's certificate
(the cert-manager Certificate plus the `crt`, `key`, `expires`, and `issuer`
keys in the gateway Secret) without touching the Environment host list or the
Domain row. It requires application write, audits `route.certificate_removed`,
returns the summary with `state: "missing"`, and returns 404 when the host is
not routed or has no certificate. The route table shows a Remove TLS button
beside renew, CLI `routes-remove-tls`, MCP `remove_route_certificate`.

Verified on kind. Removing `staging.siren.local` from the CLI cleared its four
Secret keys, deleted `stratus-cert-staging-siren-local`, rolled the gateway, and
a repeat call returned 404. The dashboard Remove TLS form returned 302 and the
dashboard Issue TLS form restored the certificate. After removal HTTPS fell
back to the wildcard default certificate (SAN `DNS:siren.local,
DNS:*.siren.local`); after reissue the SAN was `DNS:staging.siren.local`. MCP
removed `pr-7.siren.local` (missing summary) and returned 404 for an unknown
host; all of `siren.local`, `pr-7.siren.local`, and `staging.siren.local` ended
`ok`.

## Notification delivery CSV export

`GET /api/applications/{app}/notifications/export` accepts the same
`status`/`event`/`days` filters as the list, caps at 10,000 rows, and returns a
CSV attachment (`<app>-notifications.csv`) with id, event, status, attempts,
response code, error, and created time. The dashboard notifications page has an
Export CSV link preserving the current filters; the web route is the same path.

Verified against the four Siren deliveries: the unfiltered export had a header
plus 4 rows and `Content-Disposition: attachment; filename="siren-notifications.csv"`;
`status=failed` produced a header plus 2 failed rows; the logged-in dashboard
export returned 200 with 3 lines.

## Presigned bucket downloads

`GET /api/buckets/{bucket}/objects/presign?key=&expires=` builds a SigV4 query
URL (`X-Amz-Algorithm`, `Credential`, `Date`, `Expires`, `SignedHeaders=host`,
`Signature`) using the bucket's stored credentials; `expires` defaults to 900s
and is clamped to seven days. Requires application view. The dashboard object
row has a Link action that redirects to the signed URL, CLI `bucket-presign`,
MCP `presign_bucket_object`.

The signer is checked against AWS's published presigned-URL vector: canonical
request hash `3bfa2928…` and signature `aeeed9bb…` both match for
`examplebucket/test.txt` on 2013-05-24. Live plumbing was verified with a mock
S3: the API returned a URL with a 64-hex signature, fetching it returned
`presigned-ok`, CLI and MCP returned the same URL shape, and the dashboard route
302'd to a working signed URL. The bucket and mock were removed.

`GET /api/buckets/{bucket}/objects/presign-upload` signs a PUT the same way
(canonical method `PUT`, clamped expiry); the bucket page has a Presigned upload
form that opens the URL as text, CLI `bucket-presign-upload`, MCP
`presign_bucket_upload`. Verified with a mock S3: a signed PUT stored
`uploaded-ok` and the API download returned it; CLI and MCP produced URLs, and
the dashboard text page's URL accepted a PUT whose download returned `web-ok`.
The unit test confirms PUT and GET signatures differ for the same key/time.

## Bucket object copy/move UI

The bucket page now has a Copy or move object form (from key, to key, move
source) posting to the existing `/buckets/{name}/objects/copy` handler.

Verified with a mock S3 and `copy-probe2`: uploading `a.txt`, submitting the
form with `move_source=true` returned 302 to the bucket page and the mock held
only `b.txt`. The bucket and mock were removed.

## Failed-job purge

`POST /api/environments/{env}/failed-jobs/purge` requires `confirm: true` and
an optional `limit` (default 50, max 200); it deletes the oldest matching rows
without retrying and audits `environment.failed_jobs_purged`. The environment
page has a Purge form, CLI `failed-jobs-purge`, and MCP `purge_failed_jobs`.

Verified with two Siren failed rows: no confirm returned 422; the API with
`limit: 1` deleted 1; CLI purged the remaining 1; MCP on an empty table
returned `{"deleted":0}`. The table reached 0 and `queues:{default}` stayed
empty (nothing was requeued).

## Bulk failed-job retry

`POST /api/environments/{env}/failed-jobs/retry-all` requires `confirm: true`
and an optional `limit` (default 50, max 200). It retries the oldest matching
rows one by one, pushing each payload and forgetting the row, and returns
`retried`, `failed`, and per-job `errors`; the environment page has a Retry all
form, CLI `failed-jobs-retry-all`, and MCP `retry_all_failed_jobs`.

Verified with three Siren failed rows: no confirm returned 422; the API with
`limit: 2` retried 2 with 0 errors, CLI retried the remaining 1, and MCP on an
empty table returned `retried: 0`. The `failed_jobs` table reached 0 rows and
`queues:{default}` held the 3 payloads, which were removed with `lrem`
(length 0).

## Bucket credential health

The application resources page now marks buckets whose `<name>-env` Secret is
missing or lacks `AWS_ACCESS_KEY_ID`/`AWS_SECRET_ACCESS_KEY` with a red
"credentials missing" link, and the bucket page shows a warning banner until
keys are set. Both pages derive this from the Secret at render time; the
existing Settings and credentials form / `PATCH /buckets/{name}` fixes it.

Verified with `health-probe`: after deleting its `health-probe-env` Secret, the
resources page props showed `credentials_ready: false` and the bucket page
`credentials_ready: false`; PATCHing new keys recreated the Secret and a reload
showed `true`. The bucket and its Secret were deleted.

## Organization usage export history

The organization page shows the five most recent
`exports.organization_uploaded` audit entries: created time, bucket, object
key, and record count. This is derived from the audit log, so no extra table
or migration is needed.

Verified with `local`: after setting `export_bucket=org-hist-probe` and running
`exports:run --days 30`, the page props contained the new row
(`org-hist-probe`, `exports/organizations/local/usage/2026-12-07.csv`, 6
records) ahead of an earlier run. The organization bucket was cleared, the
temporary bucket and Secret were deleted, and the mock was stopped.

## Per-organization usage exports

Organizations have an optional `export_bucket` (Bucket CR name) in the
organization settings. The daily 05:00 export task now also iterates
organizations with one and uploads their 30-day usage report to
`exports/organizations/<org-slug>/usage/<date>.csv`, auditing
`exports.organization_uploaded`. A missing/broken bucket is reported per
organization without stopping the others; the platform `STRATUS_EXPORT_BUCKET`
path (usage + audit) still runs alongside it. Migration
`2027_01_06_000000_add_export_bucket_to_organizations_table` adds the column.

Verified with `local`: setting `export_bucket=org-export-probe` in the
organization settings and running `exports:run --days 30` (no platform bucket)
reported 1 organization upload. The mock S3 received
`exports/organizations/local/usage/2026-12-07.csv` (154 bytes) with the Siren
compute row and `__total__`; the audit log recorded the upload. Clearing the
bucket, deleting it, and stopping the mock left no Secret and an empty
`export_bucket`.

## Domain DNS verification from the dashboard

The environment Domains list now has a Verify DNS button (and a CNAME/A-record
hint). The web route `POST /domains/{hostname}/verify` runs the existing
resolver check, sets the Domain status to `verified` when the hostname
resolves and `pending` otherwise, then returns to the environment page. The
API and CLI/MCP verification already existed.

Verified on staging: adding `example.com` and verifying returned `verified`;
adding `does-not-exist.invalid` and verifying returned `pending`. A logged-in
dashboard POST to `/domains/web-verify.invalid/verify` returned 302 to
`/environments/staging`. Both domains were deleted, the gateway rolled, the
18084/18443 port-forwards were recreated, staging/HTTPS returned 200, and no
per-domain cert secret remained.

## Bucket settings and credential rotation

`PATCH /api/buckets/{bucket}` updates `endpoint`, `region`, `bucket_name`,
`path_style`, and/or rotates credentials. Credentials must be supplied as a
pair (422 otherwise), an empty body is 422, and the `<name>-env` Secret is
rewritten with the merged AWS values. The bucket page has a Settings and
credentials form; CLI `bucket-update` and MCP `update_bucket` do the same.

Verified with `rot-bucket`: metadata-only update to `http://b.example`,
`data-b`, `eu-west-1`, path-style false changed the row and the Secret while
preserving `KEY_A`; rotating to `KEY_B`/`SECRET_B` changed both Secret keys;
supplying only an access key returned 422 and `{}` returned 422. CLI changed
the region to `us-west-2` and MCP changed the bucket name to `data-c`, with the
Secret reflecting both and `KEY_B` retained. Deleting the bucket removed the
`rot-bucket-env` Secret.

## Import dry-run

`POST /api/applications/import/preview` takes the same organization, manifest,
slug, name, and prefix as import (without `confirm`) and returns the planned
application, environment (with hosts and domains), resource, and bucket names
plus an `exists` flag for each, a `conflicts` list, and `creatable`. It writes
nothing. CLI `app-import --dry-run` and MCP `import_application` with
`dry_run: true` call it.

Verified with the Siren export: previewing as `siren-prev`/prefix `pv-`
returned `creatable: true`, environments `pv-siren-pr-7`, `pv-production`,
`pv-staging`, and no conflicts. Previewing with slug `siren` and a manifest
environment `aging` under prefix `st` returned `creatable: false` and conflicts
`application siren exists`, `environment staging exists`. CLI printed the same
creatable summary and MCP returned 3 environments; no `siren-prev` application
was created.

## Slow-query statistics reset

`POST /api/databases/{db}/slow-queries/reset` requires database write and
`confirm: true`, calls `pg_stat_statements_reset()`, and audits
`database.slow_queries_reset`. The database page has a Reset slow-query stats
button; CLI `database-slow-queries-reset` and MCP
`reset_database_slow_queries` do the same.

Verified with `slow-reset` (1 GiB): after `pg_sleep(0.1)` the slow-query list
had 3 rows; no confirm returned 422; confirm returned `{"reset":true}` and the
list became 0 rows. CLI and MCP resets succeeded, and the database/PVC/Service/
Secret were deleted.

## Database query termination

Activity rows now include the PostgreSQL backend PID. `POST
/api/databases/{db}/activity/{pid}/terminate` requires `confirm: true`, checks
that the PID belongs to a non-self backend in that database (404 otherwise),
calls `pg_terminate_backend`, and audits `database.query_terminated`. The
active-queries table has a Terminate button, and CLI `database-terminate` /
MCP `terminate_database_query` do the same. The activity parser accepts both
the new six-field rows and legacy five-field output.

Verified with `term-probe`: a `select pg_sleep(300)` connection appeared with
PID 98. Terminating without confirm returned 422; with confirm it returned
`{"terminated":true}` and the query vanished (the psql client reported
"connection to server was lost"). An unknown PID returned 404. CLI terminated
PID 141 and MCP terminated PID 176, each after a fresh sleep query; no
`pg_sleep` row remained, and the database/pod/PVC/Service/Secret were deleted.

## Scheduled usage/audit exports

`exports:run` (and the daily 05:00 `exports_uploaded_scheduled` task) writes
`exports/usage/<date>.csv` and `exports/audit/<date>.csv` to the Bucket CR
named by `STRATUS_EXPORT_BUCKET` or `--bucket`. Usage uses the 30-day report
(application/kind/unit/quantity/daily average/forecast plus a `__total__` row);
audit uses the same columns as the CSV download for the window. CSV fields are
quoted when they contain commas, quotes, or newlines, and the run audits
`exports.uploaded` with both keys and record counts. With no bucket
configured it logs and exits without error.

Verified against a mock S3 and a temporary `export-probe` bucket:
`exports:run --days 30` uploaded
`exports/usage/2026-12-07.csv` and `exports/audit/2026-12-07.csv` (79 KB, 638
audit events). The usage CSV contained the Siren compute row and a `__total__`
row; the audit CSV started with the expected header and real events;
`schedule:list` showed `exports_uploaded_scheduled` at `0 5 * * *`; and
`GET /api/audit-logs?action=exports.uploaded` returned the recorded run with
both keys. The bucket and its secret were deleted and the mock stopped.

## Application export manifest

`GET /api/applications/{app}/export` returns a versioned JSON manifest with the
application's repository/runtime/build settings, each environment's CR spec
and domains, a `previews` array (pull request, branch, host, status, preview
environment slug), and Database/Cache/Queue CRs plus Bucket metadata (names,
endpoints, and bucket names; no S3 credentials). Unless `include_secrets=true`,
keys ending in `_KEY` or containing `SECRET`/`TOKEN`/`PASSWORD`/`PRIVATE`/
`CREDENTIAL` become `[redacted]`, URL userinfo becomes
`scheme://[redacted]@host`, and the notification webhook URL is omitted. The
dashboard link downloads the manifest as an attachment with the same
redaction; CLI `app-export` writes it to stdout or `--output`; MCP
`export_application` returns it.

Verified for Siren: the API returned version 1 with environments `production`,
`staging`, and `siren-pr-7`; `APP_KEY` was `[redacted]` and `DATABASE_URL` was
`postgres://[redacted]@stratus-postgres:5432/siren`; all resource collections
were present. `include_secrets=true` returned a real `APP_KEY` value. CLI wrote
`/tmp/siren-export.json` (3 environments, `include_secrets: false`), MCP
returned the same 3 environments, and the dashboard route returned 200 with
`Content-Disposition: attachment; filename="siren-export.json"` and the
redacted key. Temporary export files were removed.

The preview metadata was verified separately: the Siren manifest carried one
entry for PR 7 (`branch: pr-7`, `host: pr-7.siren.local`, `status: ready`,
`environment: siren-pr-7`) alongside the three environment entries.

## Notification delivery filters

`GET /api/applications/{app}/notifications` now accepts `status`
(`delivered`/`failed`), `event`, and `days` in addition to `limit`/`offset`,
and returns an `x-total-count` header. The application page links to
`/applications/{app}/notifications`, a dashboard page with the same filters,
Prev/Next pagination, error text, and the existing retry action. CLI
`notifications` takes `--status`, `--event`, and `--days`; MCP
`list_notification_deliveries` accepts the same arguments.

Verified against the four existing Siren deliveries (2 delivered, 2 failed):
`status=delivered` and `status=failed` each returned 2 rows with
`x-total-count: 2`; `event=preview.created&status=delivered` returned 1;
`limit=1&offset=1` returned one row with the total still 4; an unknown status
returned 422. CLI `--status failed --limit 2` printed both failed rows, and
MCP returned the single delivered `preview.created` row. The dashboard page
for `status=failed&limit=1` reported `total: 2`, one failed delivery, and the
same totals on the second page.

## Domain certificate status

The environment Domains list now shows each certificate's issuer, days
remaining, and `ok`/`due` (≤30 days)/`expired`/`missing` state. Issuance
stores `<host>.issuer` in the gateway certificate secret for both the local CA
and the cert-manager path (cert-manager stores its issuerRef name), and
`show()` falls back to `Stratus Local CA` for older secrets. Domain deletion
removes the `.issuer` key along with `.crt`, `.key`, and `.expires`. A unit
test covers the 90/20/-1-day classifications.

Verified on staging with `cert-probe3.siren.local` issued through the
`stratus-ca` cert-manager issuer: the certificate API returned issuer
`stratus-ca` and expiry `2027-03-07`, and the environment page props contained
`{"hostname":"cert-probe3.siren.local","issuer":"stratus-ca","days_remaining":89,"state":"ok"}`.
Deleting the domain left no `cert-probe3` keys in
`stratus-gateway-certificates` and removed the cert-manager secret. Issuing
and removing certificates rolls the gateway Deployment, which drops the
host `18084`/`18443` port-forwards; both were recreated and prod/staging/HTTPS
returned 200 again. The first
probe exposed that deletion initially left the new `.issuer` key behind; the
remove path was fixed and the repeated add/delete cycle confirmed all keys and
secrets are gone.

## Deployment comparison page

The environment Deployments page has From/To selects for the 50 most recent
deployments and submits to `GET /environments/{env}/deployments/compare`, which
renders `Environments/Compare` with image, digest, and commit rows marked
same/changed. Both IDs must belong to that environment; a deployment from
another environment returns 404. The comparison JSON is built by a shared
service used by both the dashboard and `GET /api/deployments/compare`.

Verified with staging deployments 91 and 90: the page returned 200 and
reported all values as same; the page form action is present in the compiled
Deployments page. Comparing staging 90 against production deployment 2
returned 404.

## Backup clone into a new database

`POST /api/databases/{db}/backups/{backup}/clone` requires `confirm: true` and
a lowercase DNS-style name. It reads the source Database CR, applies
application and usage quotas, refuses an existing name or an unfinished
backup, creates a new CR with the source engine/version/storage/extensions,
then starts a restore Job. The restore Job now waits with
`pg_isready -h <clone>` before dropping and recreating `public`, so it works
against a database that is still provisioning. The dashboard backups row has a
name field plus Clone; CLI `database-clone-backup` and MCP
`clone_database_from_backup` expose the same call. While here, every backup
handler now enforces database grants (view for index/schedule/download, write
for store/cleanup/verify/restore/destroy); previously most of them skipped the
resource check.

Verified with `clone-src` (1 GiB) holding `items(1, alpha), (2, beta)`:
validation returned 422 without confirm and 422 for `Clone_Dst`; CLI cloned
into `clone-dst`; the new Deployment became ready and the restore Job
completed. Selecting from `clone-dst` returned both rows. A duplicate clone
attempt returned 409. MCP cloned the same backup into `clone-mcp`, whose
restore Job succeeded and whose table had 2 rows. All three databases, the
backup, and both restore/cleanup Jobs were deleted; no pods, PVCs, Services,
Secrets, or Jobs remained.

## Cache pattern delete

`POST /api/caches/{cache}/keys/delete-pattern` requires `confirm: true` and a
non-empty pattern that is not a bare `*`. It scans up to 1,000 matching keys,
deletes them with `valkey-cli --scan | head | xargs DEL`, and returns
`deleted` plus `more` (whether at least one matching key remains). The cache
page has a matching form; CLI `cache-delete-pattern` and MCP
`delete_cache_pattern` do the same.

Verified with `pattern-probe` (256 MB, the minimum): `session:1`,
`session:2`, and `other` were present. No confirm → 422; pattern `*` → 422;
`session:*` deleted 2 and `other` remained. With `bulk:a/b/c` and `limit: 1`
the API deleted one key and returned `more: true`. CLI deleted `cli:*` (2 keys)
and MCP deleted `mcp:*` (2 keys); three keys remained (`other` plus two bulk
keys), as expected. The cache and its PVC/Service/Secret were deleted.

## Database slow queries

Primary database Deployments now start with
`-c shared_preload_libraries=pg_stat_statements` (Recreate strategy, so an
existing database rolls once when it picks up the new args). `GET
/api/databases/{db}/slow-queries?limit=` creates the extension if needed and
returns the top statements by `total_exec_time`: query id, calls, total/mean
milliseconds, rows, and the normalized statement text. The database page shows
the top ten; CLI `database-slow-queries` and MCP `database_slow_queries` expose
the same data. A database that is asleep or not preloaded returns 503 with the
psql error.

Verified with `slow-probe` (1 GiB): after the rollout,
`show shared_preload_libraries` returned `pg_stat_statements`. Two
`select count(*) from generate_series(1, 300000)` calls and one
`select pg_sleep(0.2)` produced API rows ordered by total time
(`pg_sleep` 211.3 ms, generate_series 31.5 ms across 2 calls); CLI printed the
same ranking and MCP returned `available: true` with the `pg_sleep` statement
first. The dashboard page rendered `"slow_queries":{"available":true,...}` with
the same rows. The database and its PVC/Service/Secret were deleted, leaving
no resources.

## Failed queue jobs

`GET /api/environments/{env}/failed-jobs` reads the environment's
`failed_jobs` table by running `psql` inside its database pod, so the control
plane does not need network reachability to the tenant database. The row shape
is read with `to_jsonb`, which supports both Laravel Rust (`job_id`, `error`)
and Laravel PHP (`uuid`, `exception`). A missing table returns
`available: false` instead of an error. `POST .../failed-jobs/{job}/retry`
pushes the stored payload onto `queues:{queue}` in the environment's Valkey
(execing `redis-cli` in the cache pod for in-cluster URLs, or connecting
directly for external Redis) and then forgets the row. `POST .../forget`
requires `confirm: true`. The environment page lists the newest ten jobs with
exception text plus Retry/Forget forms; CLI and MCP expose the same three
operations.

Verified against the real Siren `failed_jobs` table, whose live schema
(`job_id`, `error`, `failed_at`) differs from Laravel PHP's — the query was
changed to `to_jsonb` after that check. Three rows were inserted. The API
returned `total: 3` newest first with multi-line errors preserved; CLI
`failed-jobs` printed them, `failed-job-retry staging 1` pushed the payload to
`queues:{default}` (length 0 → 1) and removed the row. MCP listed the
remaining rows, retried job 2, and forgot job 3; the table reached 0 rows and
the queue length 2. Forgetting without confirm returned 422. The dashboard
`/environments/staging` page rendered with
`"failed_jobs":{"available":true,"total":0,"jobs":[]}`. Cleanup removed both
payloads with `lrem` (queue length 0) and the table again has 0 rows.

## Read-replica promotion

`POST /api/databases/{db}/promote-replica` takes a replica index and
`confirm: true`. The handler validates the index against `readReplicas`,
rejects databases with `sleepAfterSeconds`, and is one-way. The operator:
stops the old primary Deployment, waits for it to have no ready pods, restarts
the replica without `standby.signal`, mounts `<name>-wal` and `<name>-pg-hba`
so it keeps archiving WAL, then repoints the `<name>` Service once the replica
is ready as a primary. Status reports `promotedReplica` and
`promotionPhase` (`stopping-primary` → `promoting` → `promoted`). The old
primary volume is retained for manual recovery. Dashboard form, CLI
`database-promote-replica`, MCP `promote_database_replica`.

This loop also fixed a Service-selector bug: database pods all shared the same
labels, so `<name>` could route writes to a read-only replica. Primary pods
now carry `stratus.dev/component=database`, the primary/direct Services select
it, and the replica Service selects `component=replica,promoted=false`.
Operator regression tests cover both selectors.

Verified on kind with `promo-probe` (2 replicas, 1 GiB): before promotion the
`promo-probe` endpoints contained only the primary pod while
`promo-probe-replica` contained both replicas; a row inserted on the primary
appeared on replica 0 with `pg_is_in_recovery() = t`. Without confirm → 422,
index 5 → 422, promotion with `sleepAfterSeconds` set → 422. CLI promoted
replica 1; status moved `promoting` → `promoted` in about 20 seconds, the main
endpoints switched to `promo-probe-replica-1-*`, `pg_is_in_recovery()` was
`f`, the existing row was present, and an insert through
`postgres://…@promo-probe.default.svc.cluster.local:5432/stratus` succeeded.
Replica 0 reconnected and reported `streaming` in the new primary's
`pg_stat_replication`; status showed `readReplicasReady: 1` and
`promotedReplica: 1`. A second database, `mcp-promo` (1 replica), was promoted
through MCP and reached `promoted` with the Service pointing at it. Both
databases were deleted; no pods, PVCs, Services, Deployments, or Secrets
remained.

## Database maintenance
## Bucket prefix delete
## Deployment comparison

`GET /api/deployments/compare?from=&to=` loads both deployments and returns
their status/image/digest/commit/timestamps plus `same_image`, `same_digest`,
`same_commit`, and `same_environment`. CLI `deploy-compare`, MCP
`compare_deployments`.

Verified against staging deployments 91 and 90 (`siren:linux`, digest
`prebuilt`, commit `HEAD`): API and MCP reported all equality flags true, and
CLI printed both summaries.


`POST /api/buckets/{bucket}/objects/delete-prefix` requires a non-empty prefix
and `confirm: true`; it lists up to five 500-object pages, deletes each object,
returns the count, and audits `bucket.prefix_deleted`. The bucket page has a
confirm-checkbox form; CLI `bucket-delete-prefix`, MCP `delete_bucket_prefix`.

Verified against a mock S3 with `dir/a`, `dir/b`, `other`, `mcp/a`, `cli/a`:
no confirm returned 422, deleting `dir/` returned `{"deleted":2}`, `dir/a`
preview returned 502 while `other` stayed 200; CLI and MCP deleted their
prefixes. The bucket and secret were removed.


`POST /api/databases/{database}/maintenance` runs `VACUUM (ANALYZE)` or
`ANALYZE`, optionally on one table; table names are restricted to letters,
digits, `_` and `.`. The call audits `database.maintenance`; the database page
has an operation/table form; CLI `database-maintenance`, MCP
`database_maintenance`.

Verified with a temporary `maint-probe` database: `VACUUM (ANALYZE)
maint_probe` returned `VACUUM`, `pg_stat_user_tables` showed
`last_vacuum`/`last_analyze` set, invalid operations and injection-style table
names returned 422, and CLI/MCP runs succeeded. The database was removed.


`Environment.spec.forceHttps` makes the gateway return `308 Permanent Redirect`
with `Location: https://<host><path>` for plain HTTP requests, unless
`X-Forwarded-Proto: https` is present. The global `GATEWAY_REDIRECT_HTTPS`
setting still applies to every route. Dashboard select, API, CLI
(`env-update --force-https`), MCP.

Verified on staging: enabling it returned 308 with
`location: https://staging.siren.local/siren?cb=1`; `X-Forwarded-Proto: https`
returned 200, and disabling it returned 200 again.


`cache_stat_samples` records each managed cache's `used_memory`, key count, and
connected clients every five minutes (7-day retention).
`GET /api/caches/{cache}/history?hours=24` returns the samples and the cache page
draws a 24h key sparkline; `POST /api/caches/history/sample` triggers a sample;
CLI `cache-history`/`cache-sample`, MCP `get_cache_history`/`sample_cache_stats`.

Verified with a temporary `stats-probe` cache holding three keys: sampling
recorded one row with `keys=3`, non-zero memory, and one client; API, CLI, and
MCP returned the sample. The cache and sample row were removed.


`/profile` renders the signed-in user and a current/new/confirm password form.
`POST /profile/password` checks the current bcrypt hash, requires matching new
passwords, updates `password_hash`, audits `user.password_changed`, and
redirects back. The dashboard header links to Profile.

Verified with a temporary user (`old-password-123`): the profile page rendered
the email, a wrong current password returned 422, the correct change returned
302, and logging in with `new-password-123` reached `/profile` with 200. The
user was removed.


`POST /api/applications/{application}/notifications/test` sends a test event to
the app's configured webhook (recorded in notification deliveries) and/or
emails `NotificationTestMail`, then audits `notification.tested`. It returns the
channels used; no settings return 422. The app page has a "Send test
notification" button; CLI `notification-test`, MCP `test_notification`.

Verified with a local listener and `ops@example.test`: the endpoint returned
`{"webhook":...,"email":...}`, the listener received
`event: notification.test`, and the log mailer recorded
`Siren: notification test`. CLI and MCP returned the same channels; the app
settings and test deliveries were cleared.


`environment_health_samples` stores one readiness reading per environment
every five minutes (7-day retention); an environment is ready when
`status.readyReplicas > 0`. `GET /api/environments/{env}/health-history?hours=24`
returns the samples and `uptime_percent`, rendered under the environment title.
`POST /api/environments/health/sample` triggers a sample; CLI `env-health` /
`env-health-sample`, MCP `get_environment_health` / `sample_environment_health`.

Verified: a sample call recorded 4 environments; staging returned
`100.0%` uptime over one sample, and CLI/MCP returned the same values.


`POST /api/buckets/{bucket}/objects/copy` copies `from` to `to` by reading and
rewriting the object, choosing the content type from the destination extension
(JSON/CSS/JS/text/image/PDF, else octet-stream), and optionally deletes the
source when `move_source` is true. It records `bucket.object_copied` or
`bucket.object_moved`; the bucket page has a Copy/Move form, CLI
`bucket-object-copy`, MCP `copy_bucket_object`.

Verified against a mock S3: `notes/old.txt` copied to `notes/new.txt` (10 bytes,
preview `hello copy`), moved to `notes/final.txt` (source preview 502, final
preview intact), and CLI/MCP copies succeeded. The bucket and secret were
removed.


`POST /api/queues/{queue}/purge` requires `confirm: true`, reads the pending
list length, deletes `queues:{<queue>}`, and returns the count; it records
`queue.purged`. The dashboard backlog section has a confirm-protected Purge
button; CLI `queue-purge --confirm`, MCP `purge_queue`.

Verified with a temporary `purge-probe` queue and three pushed jobs: a request
without confirm returned 422, the confirmed call returned
`{"purged":3}`, and `LLEN` was 0. CLI and MCP purged follow-up batches; the
queue and key were removed. Also fixed queue creation without `alertDepth`
(the CRD rejected a null value).


`GET /api/databases/{database}/extensions` reads `pg_extension` for installed
extension names and versions (the page already had a form for requested
extensions). The database page lists them; CLI `database-extensions`, MCP
`list_database_extensions`.

Verified with a temporary `extensions-probe` database after
`create extension pgcrypto`: API, CLI, and MCP all returned
`pgcrypto 1.3` and `plpgsql 1.0`; the database was removed.


`Environment.spec.rateLimitPerSecond` and `rateLimitBurst` (0/unset disables)
add a per-environment token bucket on top of the global gateway limiter. The
bucket is keyed by environment/rate/burst and client address; excess requests
return 429 with `retry-after: 1`. Dashboard inputs, API, CLI
(`env-update --rate-limit-per-second/--rate-limit-burst`), and MCP update it.

Verified on staging with 1 request/second and burst 1: three immediate requests
returned `200, 429, 429`; clearing both values returned 200 again.

## Queue backlog alerts
## Usage forecasts

Each usage total now includes `daily_average` (quantity divided by the report
window) and `monthly_forecast` (daily average × 30). The dashboard totals table
adds both columns and the CSV export adds both fields.

Verified: `/api/usage?days=7` returned compute `7200` with daily average
`1028.57` and 30-day forecast `30857.14`; the CSV header was
`application,kind,unit,quantity,daily_average,monthly_forecast`.


`Queue.spec.alertDepth` (0/empty disables) is checked every five minutes:
when the queue's Valkey depth reaches the threshold, Stratus posts the
organization webhook (`event: queue.depth`) and/or emails `QueueAlertMail`,
deduped per queue for 24 hours through `queue_alert_states`.
`POST /api/queues/alerts` triggers the pass now; CLI `queue-alerts`, MCP
`send_queue_alerts`, and the dashboard queue page exposes the depth.

Verified with a temporary `alert-probe` queue (`alertDepth=1`) and two pushed
jobs: the endpoint returned `{"sent":1}` and the log mailer recorded
`Queue alert: Local` with depth 2/threshold 1; a second call returned
`{"sent":0}` on the 24h dedupe. The queue, Valkey key, state row, and
notification email were removed.


`Environment.spec.allowedCidrs` (empty by default) is checked from the gateway's
`x-forwarded-for`/`x-real-ip` client address before maintenance, basic auth, and
routing; non-matching addresses get 403. IPv4 and IPv6 CIDRs are supported. The
dashboard has a comma-separated allowlist field, and the API/CLI
(`env-update --allowed-cidrs`)/MCP update the list.

Verified on staging with `["203.0.113.0/24"]`: `X-Forwarded-For: 203.0.113.7`
returned 200, `198.51.100.1` returned 403, and no header returned 403. Clearing
the list returned 200 without a header.


`Environment.spec.securityHeaders` (default true) controls gateway response
headers: `x-content-type-options: nosniff`, `x-frame-options: SAMEORIGIN`,
`referrer-policy: strict-origin-when-cross-origin`, a `permissions-policy`, and
HSTS. The gateway applies them per resolved target on proxied responses,
maintenance/paused pages, and cache hits; security headers are stripped from
cached entries so a toggle applies immediately. The dashboard, API,
CLI (`env-update --security-headers`), and MCP update the field.

Verified: with staging `securityHeaders=false` a fresh request had no
`referrer-policy`; setting it true returned the header plus
`permissions-policy` and `strict-transport-security`. Disabling again removed
them within one 5s route refresh. The gateway image was rebuilt/imported; stale
node tars and exited containers were pruned to make room.


`GET /api/databases/{database}/activity` requires write access and returns up
to 50 non-idle `pg_stat_activity` rows for the database: client address, state,
wait event, query duration, and a 200-character query. The database page adds an
"Active queries" table for writers; CLI `database-activity`, MCP
`database_activity`.

Verified with a temporary `activity-probe` database running `select pg_sleep(20)`:
the API returned one `active` row with `select pg_sleep(20)` at 2s, CLI showed
the `Timeout` wait event at 3s, and MCP returned the active row. The database and
PVC were removed.


`GET /api/caches/{cache}/keys/value?key=...` runs `TYPE`, `TTL`, and a
type-appropriate read (`GET`, `HGETALL`, `LRANGE 0 49`, `SRANDMEMBER 50`,
`ZRANGE 0 49 WITHSCORES`) in the cache pod and returns type, TTL, `exists`, and
a 16 KiB value preview. The cache page adds View/Close links and a `<pre>`
panel; CLI `cache-key-get`, MCP `get_cache_key`.

Verified with a temporary `value-probe` cache: string `user:1` returned
`string 120 "alice"`, hash `cart:9` returned `item\nsku`, list `jobs:1`
returned `one\ntwo` through the API; CLI and MCP matched. The cache was
removed.


`GET /api/buckets/{bucket}/objects/preview?key=...` reads the object and returns
UTF-8 text truncated to 64 KiB with `truncated`/`size_bytes`; objects with NUL
bytes, invalid UTF-8, or control characters return 415. The bucket page adds a
"View" link that opens a plain-text web route; CLI `bucket-object-preview`,
MCP `preview_bucket_object`.

Verified against a local mock S3 endpoint with a temporary `preview-probe`
bucket: the API returned `hello from s3\n` (14 bytes), CLI printed the text,
and MCP returned the same preview. The bucket record and secret were removed
and the mock stopped.


`notification_deliveries.payload` stores the serialized request body on every
webhook attempt. `POST /api/notification-deliveries/{id}/retry` re-sends that
payload to the stored URL through the same three-attempt loop and records a new
delivery row; CLI `notification-retry`, MCP `retry_notification_delivery`.
Deliveries without a payload return 422. The application page lists the 20
latest deliveries with status, code, attempts, and a Retry button backed by the
same endpoint.

Verified against a local HTTP listener: a seeded failed delivery retried as a
new row with `delivered:200:1`, the listener received
`{"application":"siren","event":"deployment.succeeded"}`, and CLI retry
created another delivered row. The application page rendered the delivery JSON
under "Notification deliveries". The probe rows and listener were removed.


`GET /api/databases/{database}/tables` executes `pg_stat_user_tables`, returning
schema, table, live row estimate, total relation size in bytes, and a
human-readable size for up to 50 tables, largest first. The database page lists
them under "Tables"; CLI `database-tables`, MCP `list_database_tables`.

Verified with a temporary `tables-probe` database: a `probe_table` with 12 rows
returned `probe_table | 12 | 32 kB` through the API, CLI, and MCP; the database
and its PVC/Deployment were removed afterward.


`POST /api/deployments/prune` (CLI `deployments-prune`, MCP
`prune_deployments`) deletes terminal deployments (`succeeded`, `failed`,
`cancelled`, `rolled_back`) older than `older_than_days` (default
`STRATUS_DEPLOYMENT_RETENTION_DAYS` 30), except the newest succeeded
deployment per environment. `deployments:prune` runs daily at 03:15 and
`--dry-run` reports without deleting; `0` disables it.

Verified with three 60-day-old staging rows: the dry run reported
`2 matched, 0 deleted, 1 kept`; the real run deleted the failed row, kept the
succeeded and active rows, and the CLI dry run then reported `1 matched,
1 kept`. The probe rows were removed.


`organizations.usage_alert_threshold` (0-100, default 80) selects the quota
percentage that triggers the webhook and `UsageAlertMail`; the payload now
carries the threshold and the email renders it. `POST /api/usage/alerts`
triggers the alert pass on demand (audit `usage.alerts_sent`); CLI
`usage-alerts`, MCP `send_usage_alerts`, dashboard threshold field.

Verified: with local's threshold set to 0, `notification_email` set, and
`usage_alerted_at` cleared, the endpoint returned `{"sent":1}` and the log
mailer recorded `Usage alert: Local` with "at or above 0%" and the four meter
rows. The threshold, email, and alert timestamp were restored.


`GET /api/caches/{cache}/keys?pattern=*&limit=50` runs a `SCAN` plus `TYPE`
and `TTL` inside the cache pod (limit 1-200) and returns key/type/TTL;
`DELETE /api/caches/{cache}/keys?key=...` removes one key and records
`cache.key_deleted`. The cache page has a pattern search, key table, and
per-key delete; CLI `cache-keys` / `cache-key-delete`; MCP `list_cache_keys`
/ `delete_cache_key`.

Verified with a temporary `keys-probe` cache: three keys were written in the
pod, the API and CLI returned `user:1|string|-1`, MCP returned `cart:9` with
its TTL, deleting `other:1` returned `{"deleted":true}` and `EXISTS` was 0,
then the cache and its Deployment were removed.


`queue_depth_samples` stores one row per queue per sample; the scheduled
sampler runs every five minutes and prunes rows older than
`STRATUS_QUEUE_HISTORY_DAYS` (7). `POST /api/queues/history/sample` triggers
it on demand, `GET /api/queues/{queue}/history?hours=24` returns samples
oldest first, and the queue page draws a sparkline; CLI `queue-history` /
`queue-sample`, MCP `get_queue_history` / `sample_queue_depths`.

Verified with a temporary `history-probe` queue named `historyprobe`: three
pushed Valkey jobs produced `{"sampled":1}`, the history returned one sample
at depth 3 through the API, CLI, and MCP, and the queue/key were removed
afterward.


Queue create accepts `min_workers` and `max_workers` (min is clamped to max),
update can change either bound, and the autoscaler/operator keep
`desiredWorkers` inside them. The dashboard queue page edits both bounds and
shows `desired (min, max)`.

Verified through the API: `bounds-probe` was created with min 2 / max 3 and
the CR stored both (`2 3`); CLI `queue-update --min-workers 1` changed the CR
to `1 3`; deleting the queue removed its Deployment.

## Scheduler run-now

`POST /api/environments/{environment}/scheduler/run` runs the environment's
`schedulerCommand` (default `./app schedule:run`) as a one-off Job through the
command runner, so it gets the environment image, non-secret variables, and
secret/linked-resource env. It records `scheduler.ran`, returns the Job name,
and appears in the environment commands list; the dashboard environment page
has a "Run scheduler now" button, plus CLI `scheduler-run` and MCP
`run_scheduler`.

Verified: with staging's `schedulerCommand` temporarily set to
`["echo","scheduler-run-ok"]`, the API queued
`staging-command-1796596641520407000`, its log printed `scheduler-run-ok`,
and the Job was deleted afterward. CLI and MCP queued equivalent Jobs; all
test Jobs were removed.


`POST /api/queues/{queue}/pause` sets `spec.paused=true` and
`desiredWorkers=0`; the operator renders the worker Deployment at 0
replicas, and the autoscaler skips paused queues. Resume clears the flag and
restores `desiredWorkers` to `minWorkers`. The dashboard queue page toggles
the same endpoints; CLI `queue-pause`/`queue-resume`; MCP
`pause_queue`/`resume_queue`.

Verified with a temporary `pause-probe` Queue on staging: the Deployment
started at 1 replica, pause set it to 0 and the autoscaler left
`desiredWorkers=0`, resume returned it to 1, and deleting the Queue removed
the Deployment.

## Deploy commands

`Environment.spec.deployCommand` runs a one-shot Job with the new image before
the image takes traffic. The Job receives the environment's `env` values plus
the `-secrets` and linked-resource `-env` Secrets, uses the same image as the
release, and is deleted with background propagation when it finishes. A failure
marks the deployment `deploy_failed` and leaves the old pods serving; the audit
log records `deployment.commands` with the command and a log tail.

Verified against staging:

- `deploy_command: echo deploy-command-ok` ran in a Job, the deployment
  succeeded, the Job/Pod were removed, and audit metadata contained
  `{"command":"echo deploy-command-ok","output":"deploy-command-ok"}`
- `deploy_command: exit 1` produced `deploy_failed` with
  `failure_reason=deploy command failed` and no leftover Job
- empty string and JSON null clear the field; CLI `--deploy-command` and the MCP
  `update_environment` field update it

## cert-manager issuer bridge

Setting `STRATUS_CERT_MANAGER_ISSUER` switches certificate issuance from the
built-in local CA to cert-manager:

- the control plane applies a `cert-manager.io/v1` `Certificate` CR with the
  domain as a DNS SAN, a 90-day duration, and a 30-day renewal window;
- it waits for the `Ready` condition, reads the generated `tls.crt`/`tls.key`
  Secret, copies them into `stratus-gateway-certificates` as
  `<domain>.crt`/`.key`, stores `status.notAfter`, and rolls the gateway;
- deleting a domain deletes the `Certificate` and removes the gateway keys.

In the dev cluster cert-manager **v1.17.1** was installed, the existing
`stratus-ca` was copied to a `stratus-ca-tls` Secret in the `cert-manager`
namespace, and a `stratus-ca` ClusterIssuer was created. Verified with
`cm.example.test` added to staging: the Certificate reached `Ready=True`, the
gateway Secret gained the three domain keys, HTTPS returned **200**, and
`openssl` showed `issuer=CN=Stratus Local CA` with the correct SAN. Deleting the
domain removed the Certificate and keys and rolled the gateway back to the
wildcard certificate.

## Automatic rollout rollback

The deploy job compares the Deployment's pod-template image with the release
image before accepting readiness, so a stale ReplicaSet cannot make a deploy
look successful. If the new image does not become ready within 180 seconds (or
the Deployment reports a progress deadline), the job patches the Environment
back to the previous succeeded release's image, waits for readiness, notifies
`deployment.rolled_back`, and stores a failure reason that includes the
rollback target.

Verified on staging by deploying the nonexistent `siren:missing` image:

- the deployment stayed `health_checking` while the old pod kept serving
- after the 180-second timeout it became `health_failed` with
  `failure_reason=...; rolled back to siren:linux`
- the Environment image returned to `siren:linux`, the rollout reported
  `complete`, and a single 1/1 pod remained
- staging stayed **200** with the old pod throughout

## External object storage buckets

Applications can attach external S3-compatible buckets. Creating a bucket
writes a `<name>-env` Secret with `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY`,
`AWS_DEFAULT_REGION`, `AWS_ENDPOINT_URL`, `AWS_BUCKET`,
`AWS_USE_PATH_STYLE_ENDPOINT`, and `FILESYSTEM_DISK=s3`; the bucket metadata
(name, endpoint, bucket, region, path style) lives in the `buckets` table. The
credential values never appear in API responses. Linking the bucket name through
`Environment.spec.resources` makes the operator inject that Secret into web
pods, queue workers, and deploy-command Jobs.

API: `GET/POST /api/applications/{application}/buckets`,
`GET/DELETE /api/buckets/{bucket}`. Dashboard resources page lists and attaches
buckets; CLI `buckets`/`bucket-create`/`bucket-delete`; MCP matching tools.

Verified with `siren-uploads` (`https://s3.example.test`, path style):

- the `siren-uploads-env` Secret contained all seven keys with the supplied
  values
- a `bucket-env` environment linked to it showed `siren-uploads-env` in its
  Deployment `envFrom`, and `printenv AWS_BUCKET` in the pod returned
  `siren-uploads`
- CLI and MCP listed/created/deleted buckets; deleting the bucket removed the
  Secret and environment cleanup left no CRs

## Database connection pooling

Setting `poolSize` on a Database adds a PgBouncer sidecar
(`edoburu/pgbouncer:v1.23.1-p2`) listening on **6432**, exposes a
`postgres-pooled` Service port, and adds `DATABASE_POOL_URL` to the database's
`-env` Secret alongside `DATABASE_URL`. It uses transaction pooling,
`scram-sha-256`, and `max_client_conn = pool size × 20`. Pooled databases stay
awake (the wake proxy only handles 5432).

Verified with `pool-db` (`pool_size=10`):

- the Deployment ran both `postgres` and `pgbouncer` containers and reached 2/2
- the Service exposed 5432 and 6432; `DATABASE_POOL_URL` pointed at
  `pool-db...:6432`
- `psql -h pool-db -p 6432 -U stratus -d stratus -c 'select 1'` returned **1**
- the Database status became `ready=true`; deleting it removed the Deployment,
  Service, and Pods

## Log search and time windows

`GET /api/environments/{environment}/logs` accepts `tail` (1-5000), `container`,
`since_seconds` (1-604800), and a case-insensitive `grep` substring. Filtering
happens after the Kubernetes `tail_lines` / `since_seconds` fetch. The dashboard
environment now links to `/environments/{slug}/logs`, which renders the same
filters and the log output. CLI `logs --grep --since-seconds`; MCP `logs` accepts
the same fields.

Verified on staging (single startup line): the plain tail returned it,
`grep=Server` matched, `grep=zzz-no-match` returned an empty body, and
`since_seconds=604800` returned the line while `3600` did not (the pod is older
than an hour). CLI and MCP returned the matching line, and the dashboard page
ran with `props.logs` and `props.grep`.

## Usage CSV export

`GET /api/usage/export?days=7&organization=...` returns
`text/csv` with `application,kind,unit,quantity` rows plus `__total__` rows and
a `Content-Disposition` attachment name. The dashboard Usage page links to it;
CLI `usage-export` writes a file with `--output`; MCP `export_usage` returns the
CSV text.

Verified: the endpoint returned the CSV headers/attachment, `siren,compute,
replica_seconds,3600` plus the `__total__` row, the CLI wrote the same file, and
MCP returned the same two lines.

## Environment events

`GET /api/environments/{environment}/events` lists recent Kubernetes Events
whose involved object is the environment or an object whose name starts with
`<environment>-` (Deployments, ReplicaSets, pods). Rows include type, reason,
message, count, involved kind/name, and first/last timestamps, newest first.
Dashboard `/environments/{slug}/events` shows the table; CLI `events`; MCP
`list_environment_events`.

Verified after a staging restart: the API returned 20 events including
`Killing`, `SuccessfulDelete`, `ScalingReplicaSet`, `Scheduled`, and `Pulled`;
the dashboard page rendered 39 rows, and CLI/MCP returned the same stream.

## Environment awake windows

`Environment.spec.awakeStartUtc`/`awakeEndUtc` (`HH:MM`, UTC) define hours when
the web Deployment should run. The operator compares the current UTC minute
against the window (windows that cross midnight wrap) and sets replicas to 0
outside it, or the normal desired replicas inside it. Environments with a
window requeue every 60 seconds so the transition happens without a change.
Scale-to-zero wake still applies inside the window.

Verified on staging: setting a window one hour ahead scaled the Deployment to
**0**; setting `00:00-23:59` returned it to **1**; clearing both fields returned
to the normal replica count. CLI `--awake-start-utc/--awake-end-utc` and MCP
fields update it.

## Dashboard user management

`/users` lists dashboard users with `password set` state, creates a user (name,
email, optional password), sets/replaces a password, and deletes a user.
Creation and password changes hash with bcrypt; deleting a user also removes
organization memberships. This complements the organization member picker and
the existing `/api/users` endpoints, CLI `users`, and MCP user tools.

Verified: created `ui-user@example.test` from the page (**302**), the list showed
`has_password=true`, the new user logged in with email/password (**302**, then
dashboard **200**), a password change allowed the new password to log in, and
deleting the user returned **302**.

## Usage threshold alerts

Organizations can set `notification_url`; after each `usage:collect`, any metered
kind at **≥80%** of its rolling 30-day cap produces one webhook per organization
per 24 hours:

```json
{"event":"usage.threshold","organization":{"id":1,"slug":"local"},
 "alerts":[{"kind":"compute","unit":"replica_seconds","used":7200,"limit":4000,"percent":180}]}
```

Successful sends set `usage_alerted_at` and record `usage.alert_sent`; HTTP
failures record `usage.alert_failed`. Dashboard quota form, API, CLI
`org-update --notification-url`, and MCP `update_organization` expose the URL.

Verified with a local webhook receiver, `notification_url` set, and
`max_compute_seconds=4000`: `usage:collect` sent one alert at 180%, the receiver
logged the payload, the audit event matched, and an immediate second collect
sent **0** (24-hour dedupe). The fields were cleared afterward.

## Audit date filters

`GET /api/audit-logs` (and `/export`) accept `days` alongside action, subject,
actor, and `before_id`, filtering on `created_at`. The dashboard audit page has
a Days field, CLI `audit --days`, and MCP `list_audit_logs.days`.

Verified with `days=1` and `days=3650`: both returned 355 events because all
events in this fresh local DB are from today; the dashboard page rendered
`props.days=1` and 200 rows, CLI returned 355, and MCP returned 355.

## Dashboard API tokens

`/tokens` lists tokens with scopes, bound user, expiry, and last use; creates a
token (name, read/write scopes, optional expiry and user) and shows the
plaintext once; rotates (new plaintext shown once, old hash invalidated); and
revokes. Web routes bind `{api_token}` so the model resolves correctly.

Verified: created `ui-token` (scopes `read,write`, plaintext shown), the token
returned API **200**; rotating showed a new plaintext (old token **401**, new
**200**); revoking redirected **302** and the new token returned **401**.

## Environment linked resources

The environment page now shows the current `spec.resources` list and a
comma-separated editor. Saving patches the CR; the operator injects each
`<name>-env` Secret into the web Deployment, queue workers, and deploy-command
Jobs. This is the dashboard path for linking databases, caches, queues, and
external S3 buckets.

Verified on a throwaway `link-env`: saving `fake-a, fake-b` returned **302**, the
CR held `["fake-a","fake-b"]`, and the Deployment `envFrom` listed
`fake-a-env`/`fake-b-env`; deleting the environment removed it.

## Application settings editor

The application page has a settings form for repository, branch, and the
deployment notifications URL. Saving PATCHes the application (empty
notifications clears it) and redirects back to the app page.

Verified on a throwaway `settings-lab`: saving repository/branch/webhook
returned **302** and the API showed the new values; saving an empty
notifications URL cleared it to null; deleting the app removed it.

## MCP resources and prompts for usage/buckets

MCP now exposes `stratus://usage` (7-day report) and
`stratus://applications/{slug}/buckets`, plus an `inspect_usage` prompt. The
resources list advertises them and `resources/read` fetches the JSON.

Verified: `resources/list` returned `stratus://usage` and the bucket resource
(5 resources total), reading `stratus://usage` returned the 7-day report, and
`prompts/list` included `inspect_usage` alongside the existing prompts.

## MCP environment events/log resources

MCP also advertises `stratus://environments/{slug}/events` and
`.../logs` for each environment listed by `/applications/{slug}/environments`,
and `resources/read` proxies the events API and log tail.

Verified: `resources/list` returned 11 resources including staging events/logs;
reading events returned 40 rows and reading logs returned the Siren startup
line.

## Audit CSV from the dashboard

The audit page has a Download CSV link that carries the current action, actor,
and days filters to `/api/audit-logs/export`. Verified: the built asset contains
the link, and `export?days=1&actor=bob@example.test` returned `text/csv` with the
matching header/rows.

## MCP current usage and organization resources

MCP also advertises `stratus://usage/current` and `stratus://organizations`,
with read handlers proxying `/usage/current` and `/organizations`.

Verified: `resources/list` returned 13 resources including both, reading
current usage returned 3 live rows, and reading organizations returned the
local organization.

## Authenticated health probe

`GET /api/health` (bearer required) counts organizations to prove database
connectivity and returns `{status, database, organizations, version}`; database
errors return **503**. Verified: **200** with the dev token, **401** without, and
the JSON reported the local organization.

## Database read replicas

Databases accept `readReplicas` (0–5). The operator gives each replica its own
PVC and Deployment, clones it with `pg_basebackup -R`, appends a
`primary_conninfo`, and puts the set behind `<name>-replica`. Linked
environments receive `DATABASE_REPLICA_URL`; status reports
`readReplicasReady`. A dashboard field edits the count, and CLI/MCP accept
`--read-replicas` / `read_replicas`.

Verified on a throwaway `replica-lab` (1 replica): the replica Deployment
became ready with `pg_is_in_recovery() = t`, a row inserted on the primary was
visible on the replica, and the status reported `readReplicasReady: 1`. The
`replica-lab-env` Secret contained `DATABASE_REPLICA_URL`. Scaling to 0 through
the CLI removed the replica Deployment, Service, and PVC; deleting the database
removed the rest.

## Environment instance sizing

Environments accept `cpuRequest`, `cpuLimit`, `memoryRequest`, and
`memoryLimit` (Kubernetes quantities). The operator sets them on the app and
scheduler containers; the dashboard has an Instance sizing form, and CLI/MCP
accept the same fields. Invalid values return **422**.

Verified on a throwaway `sizing-lab`: create with requests `100m`/`128Mi` and
limits `500m`/`384Mi` produced matching container resources; a CLI
`--cpu-limit 750m --memory-limit 512Mi` updated limits without dropping
requests; `--cpu-request not-a-quantity` returned **422**; delete removed the
Deployment.

## Deployment concurrency guard and recovery

Only one deployment may be active per environment. The control plane checks
the latest status before enqueueing, and a PostgreSQL partial unique index
(`deployments_active_environment_unique`) rejects a racing insert with **409**.
The legacy `POST /environments/{slug}/deployments` stub (which queued rows
without running a job) was removed; `GET` still lists deployments.

`maintenance:recover-deployments` cancels non-terminal deployments with no
status update for 30 minutes (configurable with `STRATUS_DEPLOY_STALE_MINUTES`)
so a restarted control plane cannot block an environment forever; it runs every
five minutes.

Verified: two simultaneous `POST /deploy` calls returned **200** and **409**;
the winning deployment reached `succeeded` and staging stayed **200**. A queued
row backdated one hour was reported by `--dry-run`, cancelled by the command,
and recorded the abandonment reason. `POST /deployments` now returns **405**.

## Organization invitations

Admins create an email invitation and receive a one-time
`/invitations/{token}` link (7-day expiry; only the SHA-256 hash is stored).
The public accept page collects a name and password, creates the user and
organization membership, marks the invitation accepted, and signs the user in.
Invitation emails are rendered from `resources/views/mail/invitation.html` and
sent through the configured mailer (the local `log` mailer by default; Resend
with `MAIL_MAILER=resend` and `RESEND_API_KEY`).
The organization page lists pending invitations with resend and revoke
buttons; resend regenerates the token/expiry so the old link stops working.
CLI and MCP expose invite/list/resend/revoke.

Verified: invited `carol@example.test`, opened the link (**200**), accepted with
a password (**302**, session dashboard **200**), and saw her membership through
the API. A second invite was revoked (**204**); CLI invite/list and MCP
`list_invitations` returned the pending rows. Resending an invitation made the
old link show the Invalid page and the new link the Accept page. The log
mailer recorded the email with the recipient, subject, and link. The test user
and invitations were removed.

## One-off environment commands

`POST /environments/{slug}/commands` runs a shell command as a Kubernetes Job in
the environment's image, with its non-secret variables, environment secrets,
and linked-resource secrets. Jobs carry `stratus.dev/command` labels, expose
list/logs/delete endpoints, auto-delete after an hour, and appear on the
environment page with a log viewer. CLI `env-run`/`env-commands` and MCP
`run_command`/`list_commands`/`command_logs`/`delete_command` mirror the API.

Verified on staging: `/app/siren --help` ran to `succeeded`, the API returned
the help output, the dashboard log page rendered it (**200**), and deleting the
Job returned **204**. A deliberately missing binary failed as expected.

## Bucket object browser

Attached buckets get a SigV4 client over their endpoint and `<name>-env`
credentials. `GET/PUT/DELETE /buckets/{name}/objects` list (prefix filter),
upload text, download, and delete; the dashboard page shows the listing with
upload, download, and delete controls. CLI (`bucket-objects`, `bucket-put`,
`bucket-object-get`, `bucket-object-delete`) and MCP tools mirror the API.

`PUT /buckets/{bucket}/objects/raw` accepts binary bodies up to 25 MB with the
request content type; the bucket page has a file picker and the CLI has
`bucket-put-file`. Listings accept `limit` (1–1000) and `continuation_token`
and return `next_token`; the bucket page links to the next page.

Verified against a local RustFS endpoint: created `stratus-lab`, listed it
empty, uploaded `notes/hello.txt` (listed with size 8 and timestamp), and
deleted it (**204**). The dashboard upload (`web/hello.txt`), CLI upload
(`cli/hello.txt`), and MCP list/delete all worked. A second object downloaded
identically through the API, the dashboard session, CLI, and MCP. Binary files
(2 KB via API, 1 KB via CLI) round-tripped byte-for-byte. Five objects listed
in three pages (2/2/1) with `limit=2` and continuation tokens. The bucket
record, RustFS container, and images were removed afterwards.

## Backup uploads to attached buckets

`POST /databases/{db}/backups/{backup}/upload` requires a succeeded backup Job,
reads the dump through the existing reader pod, and PUTs it as
`backups/<database>/<backup>.sql` to an attached bucket. The reader pod name is
unique per call so two uploads cannot collide while a pod terminates. The
backups page has an inline bucket field, and CLI/MCP mirror the API.

Verified against RustFS: a 724-byte `backup-lab` dump uploaded twice in a row
(both **200**) and appeared in the bucket listing; an unfinished/failed backup
was refused with a clear message. The database, bucket, Jobs, container, and
images were removed.

## Canary deployments

`canaryImage`/`canaryReplicas` on the Environment CR make the operator run a
separate `<env>-canary` Deployment and Service with the same env/secrets and
readiness probe. The gateway watches the CR and sends requests carrying
`x-stratus-canary: 1` (or the `stratus-canary=1` cookie) to the canary Service,
plus a configurable `canaryWeight` percentage of ordinary traffic, adding
`x-stratus-canary: true` to canary responses; the cache key separates the two. `GET/POST /environments/{slug}/canary` show/start it,
`/canary/promote` sets the primary image and clears the canary, and `DELETE`
aborts. The environment page has start/promote/abort controls; CLI and MCP
mirror them.

Verified: started a `staging-canary` (1/1, `canaryReadyReplicas: 1`); the
gateway returned **200** with `x-stratus-canary: true` for the header and the
cookie, and no header for normal requests. With weight **100** ordinary
requests also carried the marker; weight **0** only forced requests did. Promote set `spec.image` and removed
the canary Deployment/Service; a second start + abort also cleaned up.

## Live log streaming

`GET /environments/{slug}/logs/stream` resolves a running pod and follows its
logs through the Kubernetes API (`log_stream`, adapted with
`tokio-util` compatibility) as a plain-text chunked response. The logs page has
a Stream live/Stop button that appends chunks to the view; the API equivalent
works with a bearer token.

Verified on staging: the stream delivered the startup line and stayed open
until curl's timeout; a line written to the pod's stdout appeared in the
stream within seconds.

## Maintenance mode

`maintenance`/`maintenanceMessage` on the Environment CR make the gateway
answer every request for that environment's hosts with a **503** HTML page
(escaped message, `retry-after: 3600`, `cache-control: no-store`) before auth,
wake, or proxying. The environment page toggles it with an optional message;
API (`GET/POST/DELETE /environments/{slug}/maintenance`), CLI, and MCP mirror
the control.

Verified on staging: enabling returned **503** with the custom message through
the gateway while the control-plane API stayed **200**; disabling restored
**200**. CLI and MCP reported the same state.

## Post-deploy commands

`postDeployCommand` on the Environment CR runs as a one-shot Job with the new
image, non-secret variables, environment secrets, and linked-resource secrets
after health checks pass. Success finishes the deployment; failure records
`post_deploy_failed` but keeps the new image live (the app is already serving).
The environment page, API/CLI/MCP accept the field (empty clears it).

Verified on staging: a deploy with `echo post-deploy-ok` created a completed
`staging-post-*` Job whose logs showed the line and finished `succeeded`; a
deploy with `exit 7` recorded `post_deploy_failed` while staging stayed **200**.
The field and Jobs were cleaned up.

## Environment pause and resume

`paused` on the Environment CR scales the Deployment to zero, suspends the
scheduler CronJob, removes the HPA and canary, and keeps everything else in
place. The gateway returns a **503** paused page (`retry-after: 300`) for that
host, and deploy/rollback/retry return **409** until resumed. The environment
page has Pause/Resume, and API/CLI/MCP mirror it.

Verified on staging: pause dropped replicas to 0 and the gateway served the
paused page; a deploy attempt returned **409**; MCP resume brought one pod
ready and the gateway returned **200**.

## Database users

`GET/POST /databases/{db}/users` lists/creates extra logins; each role is
created with `psql` inside the database pod (local socket, owner password never
leaves the pod) and its credentials live in a `<db>-user-<name>` Secret with a
`postgres://` URL. Read-only gets `SELECT` on public tables plus default
privileges; read-write adds insert/update/delete and sequences. Dropping a user
runs `DROP OWNED BY` then `DROP ROLE` and deletes the Secret. The database page,
CLI, and MCP expose the same.

Verified on `users-lab`: `reader` could select the owner's row but an insert
failed, while `writer` inserted successfully; list on API/CLI/MCP and the
dashboard matched. Invalid names returned **422**. Dropping users removed their
grants and Secrets, and the database was deleted.

## Deploy lock

`deployLocked` on the Environment CR makes deploy, rollback, retry, and canary
promote return **409** with a clear message; starting a canary and other
operations stay available. Dashboard, API, CLI, and MCP toggle it.

Verified: locking staging returned **409** on deploy; MCP unlock allowed the
deploy, which reached `succeeded` and staging stayed **200**.

## Safe environment clones

Cloning copies the source spec (variables, resource links, image, scaling) but
resets `paused`, `deployLocked`, `maintenance`/`maintenanceMessage`, and the
canary fields so an operational state is never inherited. `copy_secrets`
(optional) copies `<source>-secrets` into the clone; the dashboard, API, CLI,
and MCP accept it.

Verified: paused + locked staging cloned with `copy_secrets` produced a clone
with all flags false, the marker secret present, and a ready Deployment (1/1).
Deleting the clone and resuming/unlocking staging restored 200.

## Gateway Prometheus metrics

Setting `GATEWAY_METRICS_ADDR` serves `/metrics` on a separate listener (the
chart uses `:9090` and adds a `metrics` container/service port). Counters cover
requests and status classes, cache hits, canary traffic, maintenance and paused
pages, rate limiting, upstream errors, WebSocket upgrades, and wakes; a gauge
reports the configured route count.

Verified on the deployed gateway: `/metrics` exposed the counters and route
gauge; normal requests increased `requests_total`/`responses_2xx_total`, and a
maintenance request incremented `maintenance_responses_total`.

## Cache statistics and flush

`GET /caches/{name}/stats` runs `valkey-cli INFO` in the cache pod and returns
memory, keys, connected clients, commands, hits/misses, and uptime.
`POST /caches/{name}/flush` runs `FLUSHDB` and audits the action. The cache page
shows the stats with a flush button; CLI and MCP mirror both.

Verified on a throwaway `cache-lab`: seeded a key, stats reported `keys=1` and
memory, flush removed the key (`keys=0`), and the dashboard/CLI/MCP matched.
The cache and its volume were deleted.

## Database statistics

`GET /databases/{name}/stats` runs one `psql` query in the database pod for the
database name and size, connection/active counts, public table count, cache-hit
ratio, uptime, replication count, and replica lag bytes. The database page
shows the values; CLI and MCP mirror the API.

Verified on `stats-lab`: reported a 7.8 MB size, 1 connection, 1 table, ~93%
cache hit, 0 replicas through API/dashboard/CLI/MCP; the database was deleted.
`lag-lab` with a read replica reported `replicas=1` and 0 bytes of lag.

## Application build configuration

Applications store `root_directory`, `framework`, and newline-separated
`build_commands`. Deploy plans prefer the application commands over
`STRATUS_BUILD_COMMANDS`, and `GET /applications/{slug}/build-plan` renders the
resulting Dockerfile so the contract is debuggable. The application settings
form, CLI, and MCP update them.

Verified: two build commands on Siren appeared in the rendered plan
(`echo build-one && echo build-two`); clearing the field restored the default
plan with no custom commands.

## Deployment approvals

`requireApproval` on the Environment CR holds a deploy as a `queued` row with
`approved_at` null and the requested image stored, without starting the job.
The deployments page lists Approve/Reject for pending rows; approval releases
the same deployment through the normal job (status `queued` → build → live),
and rejection marks it `cancelled` with "rejected by approver". When the
application has a `notifications_email`, the pending deploy also emails that
address with a review link. API/CLI/MCP mirror both actions.

Verified on staging: a deploy returned `awaiting_approval` and remained queued
with no rollout; the approver email was logged with the deployment id and
review link; approve ran it to `succeeded`; reject cancelled a second one
while staging stayed **200**.

## Database and cache restart

`POST /databases/{name}/restart` and `/caches/{name}/restart` delete the
workload's pods; the operator's Deployment recreates them. Both endpoints audit
the action and return the deleted pod names. Detail pages, CLI, and MCP expose
the buttons.

Verified on `restart-lab`: restart replaced the pod (new name), readiness
returned true, and database stats showed a fresh uptime; the database was
deleted.

## Deployment notification email

`notifications_email` on an application sends a rendered `DeploymentMail`
through Laravel mail on succeeded/failed/cancelled/rolled-back, after the
webhook. The default `log` mailer writes it; Resend delivers with
`MAIL_MAILER=resend` and `RESEND_API_KEY`. The application settings form and
CLI/MCP set the address.

Verified: a staging deploy logged `siren: deployment succeeded` to
`ops@example.test` with the image and environment.

## Usage alert email

`notification_email` on the organization receives a rendered `UsageAlertMail`
listing every quota at or above 80%, in addition to the webhook. The hourly
alert pass and the `usage:alerts` command share one 24-hour dedupe stamp.

Verified: a 1-second compute limit produced one alert email listing compute at
720000% and set `usage_alerted_at`; the limit and email were cleared after.

## Usage digest email

`usage:digest` (scheduled daily at 09:00) sends a rendered `UsageDigestMail`
with the 30-day used/limit/percent table to every organization that sets
`notification_email`; `POST /usage/digest`, the CLI, and MCP trigger it on
demand.

Verified: the log mailer recorded `Local: usage digest` with compute,
database, cache, and queue rows to the configured address; the CLI trigger
returned `1 usage digest(s) sent`.

## Audit subject filters

The audit API already accepted `subject_type`/`subject_id`; the dashboard now
exposes them alongside action, actor, and days, and the CSV link carries all
filters.

Verified: `environment`/`staging` returned only matching events in the API,
the dashboard page, and the CSV export.

## MCP deployment resource

`stratus://environments/{slug}/deployments` advertises the 20 latest
deployments for each environment and reads them through the control-plane API.

Verified: the resource list returned 16 resources including staging
deployments, and reading it returned 20 rows. Adding application
database/cache/queue/member, release, and organization member/invitation
resources brought the list to 25.

## Per-domain TLS (SNI)

`GATEWAY_TLS_CERT_DIR` points at a directory of `<domain>.crt` / `<domain>.key`
pairs (a Secret mounted at `/certs`). The gateway builds a rustls
`ResolvesServerCert` that matches the SNI name exactly, then a `*.<rest>`
wildcard, and falls back to the default certificate. The chart exposes it via
`gateway.tls.certificatesSecret`.

Verified in kind with a self-signed certificate for `app.example.test`: the TLS
handshake for that name served `CN=app.example.test` while
`staging.siren.local` kept the wildcard certificate and both returned **200**.
The custom host was routed to staging (Siren itself answered **400** because it
does not trust that Host header — tenant apps must allow their custom domains).
Certificate issuance is still manual; cert-manager/ACME integration is not
implemented.

## Automated certificate issuance

The control plane issues per-domain certificates from a local CA and the
gateway serves them without a manual certificate file drop:

- The CA (`ca.crt`/`ca.key`) lives in the `stratus-ca` Secret and is generated
  on first use.
- `POST /api/domains/{domain}/certificate` (CLI `domain-certificate-issue`, MCP
  `issue_domain_certificate`) signs a 90-day certificate with the domain as a
  SAN and writes `<domain>.crt`, `<domain>.key`, and `<domain>.expires` into
  `stratus-gateway-certificates`.
- Adding a domain through the API or dashboard issues automatically
  (`STRATUS_AUTO_CERTIFICATES`, default on); deleting a domain removes its keys.
- The control plane rolls the gateway Deployment on every issue/renew, so the
  gateway reloads `/certs` and the SNI resolver picks up the new certificate.
- `maintenance:renew-certificates` runs daily at **03:45** and renews anything
  expiring within 30 days.

Verified live: adding `auto.example.test` to staging issued the certificate
automatically and the new gateway pod logged `loaded per-domain TLS
certificates certificates=1`; `openssl s_client -servername auto.example.test`
showed `subject=CN=auto.example.test`, `issuer=CN=Stratus Local CA`, and the SAN;
`https://auto.example.test:18443/up` returned **200**. Renewing changed the
serial from `58E0C613A10FF3D1` to `8840B0C6699A2EFF` after the rollout. Deleting
the domain removed its keys and the gateway fell back to the wildcard
certificate. CLI and MCP certificate calls returned `Stratus Local CA`.

## TLS termination

Set `GATEWAY_TLS_ADDR` (for example `0.0.0.0:8443`), `GATEWAY_TLS_CERT`, and
`GATEWAY_TLS_KEY` to terminate HTTPS in the gateway; `GATEWAY_REDIRECT_HTTPS=1`
turns the HTTP listener into a `308` redirect (health checks keep answering).
The chart mounts `gateway.tls.secretName` at `/tls` and adds a service port when
`gateway.tls.enabled` is true. WebSockets upgrade through the TLS listener.

Verified in kind with a self-signed `*.siren.local` secret:

- `https://staging.siren.local:18443/siren` → **200** with the Siren HTML
- the Siren asset over TLS returned `x-cache: miss` then `hit`
- `wss://ws.siren.local:18443/app/siren-key` → **101 Switching Protocols**
- plain HTTP on `18084` still returns **200**; `/healthz` stays reachable

## Response caching

The gateway keeps a bounded in-memory cache (`GATEWAY_CACHE_BYTES`, default
64 MiB) of anonymous `GET` responses. It only stores responses that opt in with
`Cache-Control: public, max-age/s-maxage`, never stores `Set-Cookie` or
`private`/`no-store` responses, and bypasses the cache entirely for requests
carrying `Cookie` or `Authorization`. Fingerprint assets whose app omits
`Cache-Control` fall back to `GATEWAY_CACHE_STATIC_TTL_SECONDS` (default 300).
Hits are marked `x-cache: hit`, misses `x-cache: miss`.

Verified against the live kind gateway: `/build/assets/app-BmSfDilM.js` (344,827
bytes) returned `miss` then `hit` with identical bytes and ETag; `/siren` HTML
stayed `miss` (no public directive, not a static suffix); a request with a
`Cookie` header produced no cache header at all.

## Organization force delete

`DELETE /api/organizations/{organization}?force=true` cascades every
application through the shared deletion service (previews, branches,
environments, resources, notifications). Without `force`, a non-empty
organization returns **409**.

Verified with API, CLI, and MCP: a temp org/app/cache disappeared; the no-force
attempt returned **409**.

## Token rotation

`POST /api/tokens/{token}/rotate` replaces the hash, clears `last_used_at`, keeps
name/scopes/expiry, and returns the new plaintext once. CLI `tokens` and
`token-rotate`.

Verified: the old token returned **401**, the new token **200**, and the rotated
token was deleted afterward.

## Domain verification

`POST /api/domains/{domain}/verify` resolves the hostname and sets `verified`
when it resolves, otherwise `pending`. CLI `domain-verify`, MCP `verify_domain`.

Verified: `localhost` became `verified`; `no-such-host.invalid` stayed
`pending`; both domains were removed.

## Rollback to a specific release

`POST /api/environments/{environment}/rollback` accepts an optional
`{"release": <deployment id>}`. Without it, the latest succeeded release is
used. The release must belong to the environment, be `succeeded`, and have a
stored image; otherwise the API returns **404** or **409**. CLI
`rollback --release`, MCP `rollback_environment` with `release`.

Verified: a cancelled release returned **409**, an unknown id **404**, and
release 18 queued deployment 55 which succeeded. CLI queued 56 and MCP queued 57;
both succeeded and staging stayed **200**.

## Deployment failure reasons

Build, rollout, health, post-deploy, and cancellation failures now persist
`failure_reason` (and `finished_at`) on the Deployment. `stratus deployment`
prints it.

Verified: a cancelled deployment reported `cancelled`.

## API tokens and auth

- `POST /api/tokens` creates a token, returned once
- `GET /api/tokens` lists metadata (never the hash)
- `DELETE /api/tokens/{id}` revokes
- With `STRATUS_AUTH_REQUIRED=true`, every API route requires a bearer token
  except webhooks (their own signatures) and the bootstrap token creation when
  the table is empty
- Token hashes are SHA-256; `last_used_at` updates on use
- CLI `stratus auth --name ...`

Verified: no token **401**, bootstrap token created, valid token **200**, bad
token **401**, GitLab webhook still **200** without a bearer token.

## Dashboard sessions

`STRATUS_DASHBOARD_PASSWORD` gates every web route except `/login` and `/up`.
`GET /login` renders a server-side form with a CSRF field; `POST /login`
compares the password in constant time, regenerates the session, and stores a
session flag. `POST /logout` invalidates the session. Unset the variable to
leave the dashboard open.

Verified: guest `/` **302 → /login**; login page **200**; wrong password
**302 → /login** and still a guest; missing CSRF **419**; correct password
**302 → /**; authenticated `/` **200** with the `Dashboard` Inertia component;
logout **302 → /login** and `/` a guest again. API auth and `/up` were unchanged.

## Release history

`GET /api/environments/{environment}/releases` lists succeeded deployments with
image, digest, commit, and timestamp. CLI `releases`, MCP `list_releases`.

Verified against staging's indexed releases.

## Environment clone

`POST /api/environments/{environment}/clone` copies the source CR spec (env,
resources, scheduler, image, branch) into a new environment with a new host.
CLI `env-clone`, MCP `clone_environment`.

Verified: cloned staging, Deployment became ready, `/up` **200**, then deleted.
Environment secrets are not copied.

## Remaining M1 gaps

- **Shared Reverb presence**: three replicas work with gateway fan-out and
  sticky WebSocket routing; shared presence state needs Redis-backed scaling in
  the upstream Reverb crate.
- **Full Siren BuildKit build**: smoke builds work end-to-end; a complete Rust
  build needs more disk than the local machine has free.
- **Publicly trusted ACME**: the cert-manager bridge ships and the local CA
  issuer is verified; a real domain/DNS is needed for public trust.
- **Multi-node/HA**: validation is on a single-node kind cluster; control-plane
  replicas, shared cache, and node failure are not exercised.
- **Canary automation**: start/promote/abort and weighted routing are manual;
  automated analysis and rollback are not implemented.

## Resource state

- Disk: **~4.9 GB free**
- Kind cluster, Postgres, Valkey, operator, control plane (dashboard built),
  Siren, gateway, and 3 Reverb replicas running
- Staging and preview #7 serving; production scale-to-zero
- API auth enabled; dev token at `/tmp/stratus-token`
- Smoke Deployment still running as an operator test

## Audit webhook subscriptions (loop 275)

`audit_subscriptions` rows belong to an organization and carry a URL, an
action filter (`*`, exact actions, or `prefix.*`), an optional HMAC-SHA256
secret, an active flag, and a `last_audit_id` cursor seeded with the newest
event at creation. The five-minute `audit_subscriptions` task resolves each
audit subject to its organization — organization slug, application, environment
or preview, Database/Cache/Queue CR through `spec.application`, bucket,
deployment through its environment, and gateway host — then posts matching
batches (up to 500) as `audit.events`. Requests carry
`X-Stratus-Event: audit.events`, `X-Stratus-Subscription`, and, when a secret is
set, `X-Stratus-Signature: sha256=...`. A failed delivery returns 502 and does
not move the cursor, so the batch is retried on the next run.

Verified live with a local receiver:

- A `member.*` subscription received `member.added` and `member.removed` for
  the Local organization; the HMAC header matched a recomputed
  `sha256=...` over the raw body.
- A `deployment.*` subscription received 0 for the same events while its
  cursor advanced, proving the action filter.
- Pointing the webhook at a closed port returned **502**; the cursor stayed at
  the last delivered id; restoring the URL delivered the pending event.
- Pausing the subscription held its events until `--active`; invalid patterns
  such as `NOPE.*` returned **422**.
- `test` delivered a synthetic `audit.subscription_test` without moving the
  cursor; `dispatch` delivered pending events on demand.
- The dashboard organization page rendered the section and its create/test/
  send/delete forms (session + CSRF) returned **302**; API, CLI (all six
  commands), and MCP (`list/create/update/delete/test/dispatch_audit_subscription`,
  **204 tools**) matched.
- `POST /api/scheduled-runs/audit_subscriptions/run` recorded a succeeded run,
  and the task appears on `/schedules`.

## Typed presigned uploads (loop 276)

`GET /api/buckets/{bucket}/objects/presign-upload` accepts an optional
`content_type`. The service trims and collapses whitespace, requires a
printable `type/subtype` value, and signs `content-type;host` instead of `host`
alone, so the URL only works when the client sends the same `Content-Type`.
The response returns the normalized `content_type`; an invalid value returns
**422**.

Verified live with a throwaway `presign-lab` bucket:

- `content_type=text/plain; charset=utf-8` produced
  `X-Amz-SignedHeaders=content-type%3Bhost` and
  `"content_type":"text/plain; charset=utf-8"`.
- An independent Python SigV4 implementation reproduced the signature exactly
  from the URL and canonical headers.
- The untyped URL signed only `host` and produced a different signature; two
  different types also differed.
- `content_type=nope` returned **422** with `content type must look like
  type/subtype`.
- CLI `bucket-presign-upload --content-type` and MCP
  `presign_bucket_upload` (`content_type`) returned typed URLs; the CLI
  surfaced the **422**.
- The dashboard Presigned upload form has a Content-Type field; the bucket and
  its `<name>-env` Secret were deleted after the check.

## Search result highlighting (loop 277)

The dashboard search page highlights every case-insensitive occurrence of the
query inside application names/slugs, environment names/slugs, managed-resource
names and owners, bucket names and owners, and domain hostnames. A shared
`resources/js/components/Highlight.tsx` splits the plain string and wraps
matches in `<mark>`; it never builds HTML from input, so a query cannot inject
markup. The API and CLI shapes are unchanged.

Verified with a server-side React render and the live page:

- `<Highlight text="Staging Siren" query="sir" />` rendered
  `Staging <mark …>Sir</mark>en`.
- `<Highlight text="<script>alert(1)</script>" query="script" />` escaped the
  angle brackets and emitted no `<script>` tag.
- `/search?q=siren` returned **200**, the Inertia props contained
  `"query":"siren"` and 2 results, and the rebuilt bundle
  (`app-CYp5Y63y.js`) contains the highlight classes.

## Alert clear history (loop 278)

The route alert history endpoint (`GET /api/routes/alerts/history`) and the
routes page now include dedupe-window clears alongside sends and failures.
`route.alert_state_cleared` carries the host, kind, and deleted count;
`route.alert_states_cleared` carries the deleted count. The page labels them
`cleared` and `cleared all`, and the CLI prints both with their detail.

Verified live:

- `DELETE /api/routes/alerts/states/lab.example.test?confirm=true&kind=errors_5xx`
  returned **200** with `deleted: 0` and recorded `route.alert_state_cleared`.
- `DELETE /api/routes/alerts/states?confirm=true` returned **200** with
  `deleted: 0`; no live dedupe windows existed before the check.
- `GET /api/routes/alerts/history?limit=5` returned both clear actions; CLI
  `routes-alerts-history` rendered `cleared` / `cleared-all` with
  `0 window(s)` and the kind.
- The live `/routes` page returned **200** and its Inertia props began with
  `route.alert_states_cleared`, `route.alert_state_cleared`.

## Retention preview (loop 279)

`/schedules` accepts `preview_days` and renders a dry run of the four retention
tasks: audit events, deployment history, preview cleanup, and metric samples.
The same numbers come from `GET /api/scheduled-runs/retention-preview?days=N`
(platform admin), CLI `schedules-retention-preview`, and MCP
`preview_retention`. Deployment results expose `matched`, `would_delete`, and
`kept_latest`, because the retention rule always keeps each environment's
newest successful deployment.

Verified live with throwaway backdated rows (2 audit events, 1 deployment, 1
preview, 1 route sample):

- The 30-day preview reported audit 2, deployments `matched=1`,
  `would_delete=0`, `kept_latest=1`, previews 1 (with the synthetic
  `siren #424242` row), and metric samples 1.
- `GET /api/audit-logs`, the deployments list, previews, and the route sample
  count were unchanged after the preview; the database still held every row.
- CLI printed the same would-delete table; MCP returned `dry_run: true` and
  the same counts (205 tools total).
- `/schedules?preview_days=30` returned **200** and its Inertia props carried
  the retention object.
- All four throwaway rows were deleted afterward and the preview returned
  zeros.

## Import plan download (loop 280)

The import preview page now has a **Download plan (JSON)** button. It POSTs the
same manifest, organization, slug, name, and prefix to
`/applications/import/preview/download`, which runs the existing dry-run plan
and returns it as an `import-plan.json` attachment. No application,
environment, resource, bucket, or credential is written.

Verified live with Siren's export manifest and a new `siren-import-lab` slug:

- The download returned **200** with `content-type: application/json` and
  `content-disposition: attachment; filename="import-plan.json"`.
- The body contained the full plan: slug `siren-import-lab`, `creatable: true`,
  no conflicts, and environments `lab-production` / `lab-staging`.
- Invalid JSON returned **422** (`manifest must be valid JSON`).
- `GET /api/applications` still listed only `siren`.
- The normal preview POST still returned **200** with the same plan, and the
  built dashboard bundle contains the download action.

## Duration CSV buckets (loop 281)

The deployment-duration CSV now ends each row with `duration_bucket`, using the
same boundaries as the dashboard histogram: `under_5s`, `under_30s`,
`under_2m`, `under_10m`, and `over_10m`. The boundary function has unit tests
at 0/4/5/29/30/119/120/599/600 seconds.

Verified live:

- `GET /api/environments/staging/deployments/durations/export?days=3650`
  returned **200** and the header
  `id,status,image,started_at,finished_at,duration_seconds,duration_bucket`.
- All 33 existing rows matched the expected bucket for their duration.
- A synthetic 90-second deployment exported as `under_2m`; the CSV also
  contained `under_5s` and `under_10m` rows. The synthetic row was deleted
  afterward.

## Password reset (loop 282)

Dashboard users can reset their password by email. `/forgot-password` always
answers with the same copy, and only mints a token when the email belongs to a
user with a password. Tokens are 48 random alphanumerics; only their SHA-256
hash is stored, they expire after 60 minutes, resends within 60 seconds are
skipped, and issuing a new token deletes older ones. The email is
`PasswordResetMail` through the configured mailer (log locally). A successful
reset updates the bcrypt hash, deletes every reset token for the email, audits
`user.password_reset`, and sends the user to `/login?reset=1`, where the login
page shows a success banner and links to the reset flow.

Verified live with `reset-lab@example.test`:

- Creating the user and requesting a reset returned **200** with the neutral
  "if that email has an account" copy.
- The log mailer emitted
  `http://127.0.0.1:8000/reset-password/dDnf…?email=reset-lab%40example.test`.
- The reset page rendered the form; submitting `newpassword456` returned
  **302 → /login?reset=1**.
- Logging in with the new password returned **302 → /**; the old password
  returned **302 → /login**; reusing the token redirected back to the reset
  page, and an invalid token rendered the expired page.
- `GET /api/audit-logs?action=user.password_reset` showed the reset for user
  17; the user and all reset rows were deleted afterward.

## Audit delivery history (loop 283)

`GET /api/organizations/{org}/audit-subscriptions/{id}/deliveries` returns the
latest `audit.subscription_delivered` / `audit.subscription_failed` records for
one subscription, newest first, with the status code, event count, and error.
The organization page shows the latest ten across its subscriptions as
"Recent deliveries"; CLI `audit-subscription-deliveries` and MCP
`list_audit_subscription_deliveries` expose the same list (**206 tools**).

Verified live with a `member.*` webhook:

- Dispatching `member.added` delivered one batch (HTTP **200**, 1 event).
- Pointing the webhook at a closed port and removing the membership produced a
  **502** dispatch; the deliveries list showed the failed attempt with
  `Connection refused`.
- Restoring the URL and dispatching again delivered the pending event; the
  list showed delivered then failed, newest first.
- CLI, MCP, and the organization page props matched; the subscription, user,
  and receiver were removed afterward.

## Database user rotation (loop 284)

`POST /api/databases/{db}/users/{user}/rotate` reads the user's Secret for its
privileges, generates a new password, runs
`ALTER ROLE "<name>" WITH LOGIN PASSWORD '…'`, merge-patches the Secret's
`password` and `url`, and audits `database_user.rotated`. The dashboard user
row has a Rotate button, CLI uses `database-user-rotate --user`, and MCP adds
`rotate_database_user` (**207 tools**). Underscore role names now map to
hyphenated Secret suffixes (`lab_user` → `…-user-lab-user`), fixing the
RFC 1123 rejection.

Verified live with a `rotate-lab` database:

- Creating `lab_user` (read-write) succeeded and stored a Secret.
- Rotation changed the SCRAM hash in `pg_authid` and the Secret password.
- From a fresh pod over `scram-sha-256`, the old password failed with
  `password authentication failed`, while the new password returned `1`.
- CLI and MCP rotations returned URLs matching the Secret; the dashboard
  database page returned **200** and the bundle contains the Rotate action.
- Dropping the user and deleting the database removed the pods, Secrets, PVC,
  and any Jobs.

## Email two-step verification (loop 285)

Dashboard users can turn on two-step verification from `/profile`. When it is
on, a correct email/password login stores only a pending user id in the session,
mints a six-digit code (hashed with the app key and user id, valid 10 minutes,
five attempts, 60-second resend throttle), emails `LoginCodeMail`, and redirects
to `/two-factor`. A valid code promotes the pending session to a signed-in one
and deletes the code. Resend and cancel are on the same page; disabling two-step
verification clears outstanding codes. Enable/disable are audited.

Verified live with throwaway users:

- Enabling on `/profile` set `two_factor_enabled` and recorded
  `user.two_factor_enabled`.
- Signing in returned **302 → /two-factor**; the log mailer carried the code.
- A wrong code redirected back to `/two-factor`; the correct code returned
  **302 → /**, `/` returned **200**, and `login_codes` was empty.
- The profile page then showed the flag on; disabling returned **302**, cleared
  the flag/codes, and recorded `user.two_factor_disabled`.
- After disabling, email/password signed in without the code step. Users were
  deleted afterward.

## Signed notification webhooks (loop 286)

Applications can store a write-only `notifications_secret`. Deployment and
lifecycle notifications (including preview create/delete and the notification
test) then send `X-Stratus-Signature: sha256=<HMAC>` over the exact body and
`X-Stratus-Event`. The secret is never serialized back: API responses and the
dashboard props omit it and expose only a `has_notifications_secret` flag. The
dashboard has a secret field plus a clear checkbox; CLI uses
`--webhook-secret`/`--clear-webhook-secret`; MCP adds `notifications_secret` to
`update_application`. The CLI now skips unset optional fields so unrelated
`app-update` calls no longer clear the notification URL/email.

Verified live with a local receiver:

- Setting `appsecret` and calling `/applications/siren/notifications/test`
  produced a signature matching a recomputed HMAC; the application JSON did not
  contain the secret.
- `app-update --clear-webhook-secret` kept `notifications_url` and removed the
  signature header; the dashboard page then reported
  `has_notifications_secret: false`.
- MCP set `mcpsecret`; the next event's signature matched.
- URL and secret were cleared after the check.

## Cache auto-upsize (loop 287)

When a cache's last three five-minute samples are all at or above 90% of
`sizeMb`, the next check raises `sizeMb` by 50% (capped at 8 GB). The
five-minute `cache_auto_upsize` task, `POST /api/caches/{cache}/auto-upsize`
(dry-run aware), CLI `cache-auto-upsize --dry-run`, and MCP
`auto_upsize_cache` share one decision function. Upsizes use the existing CR
update path and audit `cache.upsized`; the dashboard cache page explains the
rule.

Verified live with `upsize-lab` (256 MB):

- Three synthetic samples at 99% returned
  `target_mb: 384, upsize: true` in dry-run while `spec.sizeMb` stayed 256.
- The real call set `spec.sizeMb` to 384 and audited
  `{"from_mb":256,"to_mb":384,"used_percent":99}`.
- CLI and MCP dry runs reported 384 → 576 from new 96% samples without
  changing the spec.
- `POST /api/scheduled-runs/cache_auto_upsize/run` recorded a succeeded run and
  raised the spec to 576.
- Deleting the cache and the six synthetic samples removed its pods and PVC.

## Signed notification retries (loop 288)

`notification_deliveries` now stores the HMAC secret used for the original
attempt (skipped from serialization). `notifications::retry` re-sends the
stored payload with that secret, so a retry stays verifiable even after the
application's current secret is cleared or rotated. New deliveries created by a
retry keep the secret too.

Verified live:

- With `retrysecret` set, `notification.test` delivered a valid signature.
- Clearing the application secret and retrying delivery 22 through
  `POST /api/notification-deliveries/22/retry` delivered again with a valid
  `retrysecret` signature (new delivery 23).
- Both rows stored a secret internally; API delivery rows exposed no secret
  field. The URL/secret were cleared and the two test rows deleted.

## Certificate expiry alerts (loop 289)

A daily 04:30 `certificate_alerts` task walks Domain rows, reads each host's
certificate from the gateway secret, and emails/webhooks the owning
application when the certificate is at or below `STRATUS_CERT_ALERT_DAYS`
(default 14). Alerts dedupe per host for 24 hours through the audit log
(`certificate.expiry_alert`). `POST /api/certificates/alerts?days=` overrides
the window per run (platform admin); CLI `certificates-alerts --days` and MCP
`send_certificate_alerts` match (**209 tools**).

Verified live with a synthetic 5-day certificate on
`expiry-lab.siren.local`:

- The first 14-day run sent one `certificate.expiring` webhook with
  `days_remaining: 4` and audited `certificate.expiry_alert`.
- A second run sent 0 (dedupe); CLI and MCP also returned 0.
- `POST /api/scheduled-runs/certificate_alerts/run` recorded a succeeded run.
- The domain row and both certificate secret keys were removed afterward.

## Environment health alerts (loop 290)

A five-minute `environment_health_alerts` task alerts the owning application
when an unpaused, non-scale-to-zero environment has three consecutive unready
readiness samples. It sends a signed `environment.unhealthy` webhook and/or an
email, dedupes per environment for one hour through the audit log, and records
`environment.health_alert`. `POST /api/health/alerts` (platform admin), CLI
`health-alerts`, and MCP `send_environment_health_alerts` run it on demand
(**210 tools**).

Verified live with three synthetic unready staging samples:

- The first run sent one webhook with `unready_samples: 3` and audited
  `environment.health_alert`.
- A second run, the CLI, and MCP sent 0 (dedupe).
- `POST /api/scheduled-runs/environment_health_alerts/run` recorded a succeeded
  run. The synthetic samples and the webhook URL were removed.

## Scheduled replica scaling (loop 291)

The Environment CR now accepts `scheduledReplicas`, `scheduleStartUtc`, and
`scheduleEndUtc` (daily UTC window, overnight windows included). The operator
uses the scheduled count inside the window and the base `replicas` outside,
requeues at least every minute while a schedule exists, and leaves CPU
autoscaling in charge when `maxReplicas` is set. API, dashboard, CLI
(`--scheduled-replicas`, `--schedule-start-utc`, `--schedule-end-utc`), and MCP
edit the fields; 0 clears the schedule. The CRD schema was applied and the
operator restarted.

Verified live on staging:

- PATCHing 2 replicas with `00:00`–`23:59` scaled `deploy/staging` from 1 to 2
  within one operator pass.
- CLI and MCP set the schedule again; the Deployment returned to 2 and the CR
  showed `scheduledReplicas: 2`, `scheduleStartUtc: 00:00`.
- Clearing with `--scheduled-replicas 0` restored `deploy/staging` to 1 and
  emptied all three CR fields.
- `/environments/staging` returned **200** with `scheduledReplicas` in its
  props; the built bundle contains the schedule fields.

## Idempotent deploys (loop 292)

`POST /api/environments/{env}/deploy` accepts an `Idempotency-Key` header (255
characters max). A replay returns the original deployment with
`idempotent_replay: true`; the deployments table has a unique
`(environment_id, idempotency_key)` partial index, and a unique violation is
re-checked for the key before reporting the usual active-deployment conflict.
CLI `deploy --idempotency-key` and MCP `deploy.idempotency_key` pass the header;
OpenAPI documents it.

Verified live on staging:

- The first deploy with `idem-lab-…` created deployment 98; the second returned
  deployment 98 with `idempotent_replay: true`, and the environment's
  deployment count grew by exactly one (42 → 43).
- The CLI and MCP replays both returned deployment 98 (MCP reported replay).
- Deployment 98 was deleted afterward; staging remained **200**.

## Queue alert state management (loop 293)

Queue backlog alerts dedupe through `queue_alert_states` for 24 hours. Those
windows are now visible and clearable: `GET /api/queues/alerts/states`,
`DELETE /api/queues/alerts/states/{queue}?confirm=true`, and
`DELETE /api/queues/alerts/states?confirm=true` (platform admin, audited as
`queue.alert_state_cleared` / `queue.alert_states_cleared`). CLI
`queues-alerts-states`, `queue-alert-state-clear`, and
`queue-alert-states-clear-all`, plus MCP equivalents (**213 tools**), expose the
same. The queue page shows the last alert timestamp with a Clear action.

Verified live with synthetic states:

- The API and CLI listed `alert-lab` and `other-lab`; CLI cleared one
  (audited) and MCP listed the remaining state then cleared all.
- The queue page showed `alert_state.alerted_at`; its Clear form returned
  **302** and emptied the table.
- Both audit actions were present; queue and state rows were removed.

## Idempotent application creation (loop 294)

`POST /api/applications` accepts an `Idempotency-Key` header (255 characters
max). A replay returns the original application even if the replay body names a
different slug; the applications table has a unique
`(organization_id, idempotency_key)` partial index. CLI `ship
--idempotency-key` passes the header, and OpenAPI documents it (no MCP creation
tool exists).

Verified live:

- Two POSTs with one key returned app id 41; the row stored the key and the
  second response was the same app.
- CLI `ship --idempotency-key` created `idem-cli` (app id 42). An API replay
  with a different name/slug still returned id 42.
- Both apps were deleted (cascading environments) and no App or Environment
  CRs remained.

## Audit webhook pause/resume (loop 295)

The organization page's audit webhook rows now have Pause/Resume. The web
action flips `active`, audits `audit.subscription_paused` or
`audit.subscription_resumed`, and leaves `last_audit_id` alone so events wait
for the resume instead of being skipped.

Verified live with a throwaway subscription:

- Pause returned **302** and the API reported `active: false`; resume returned
  **302** and `active: true`.
- Both audit actions were present; the subscription was deleted afterward.

## Environment recovery alerts (loop 296)

When an environment that previously alerted (`environment.health_alert`) now
reports a ready sample and has no newer recovery, the health pass sends
`environment.healthy` and audits `environment.recovered`. This bypasses the
one-hour unhealthy dedupe so recovery is immediate; the shared
`EnvironmentHealthMail` renders the recovered copy when `samples == 0`.

Verified live on staging:

- With an earlier alert in the audit log, a ready sample produced one
  `environment.healthy` webhook and `environment.recovered` audit entry.
- The unhealthy pass in the same run was deduped (0 sent), proving recovery is
  not blocked by the alert window.
- Synthetic samples were deleted and the webhook URL cleared.

## Idempotent managed-resource creation (loop 297)

`POST /applications/{app}/{databases,caches,queues,buckets}` accepts an
`Idempotency-Key` header. A successful creation stores the response in
`resource_idempotency_keys`; a retry with the same key and kind replays that
body with `idempotent_replay: true` before quota checks run, so a retry cannot
fail on a quota the first request consumed. Reusing a key for a different
resource kind returns **409**. Bucket retries never rewrite the `<name>-env`
Secret or insert a second row; a concurrent same-name race also replays when
the key matches.

Verified live against the running control plane:

- Database, cache, queue, and bucket: first call **200**, retry **200** with
  `idempotent_replay: true`; exactly one CR (or one bucket row) existed.
- A retry with a *different* name and the same key returned the original name,
  proving the stored response (not `apply`) answered the call.
- Reusing a database key for a cache returned **409** ("already used to create
  a database"); the failed cache creation stored no key.
- CLI `database-create --idempotency-key` and MCP `create_database` with
  `idempotency_key` both replayed the original resource.
- Test databases, cache, queue, bucket, Secret, and all `loop297%` key rows
  were deleted; prod/staging/PR 7/HTTPS stayed **200**, API **401/200**.

## Managed-resource audit lifecycle and key retention (loop 298)

`ResourceTarget::apply` now checks whether the CR exists and records
`<kind>.created` or `<kind>.updated` (previously a single `<kind>.upserted`),
so audit filters and webhook subscriptions can target creation specifically.
`update` and `delete` already emitted `.updated`/`.deleted`. A new
`maintenance:prune-idempotency` task deletes `resource_idempotency_keys` rows
older than `STRATUS_IDEMPOTENCY_RETENTION_DAYS` (default 30) at 03:05, appears
in `TASKS`, can be run through `POST /scheduled-runs/{task}/run`, and is counted
in the retention preview.

Verified live:

- Creating, updating, and deleting a database produced exactly one each of
  `database.created`, `database.updated`, `database.deleted`.
- Re-applying an existing queue with a new idempotency key produced
  `queue.created` then `queue.updated` (not a second `created`).
- `maintenance:prune-idempotency --dry-run` reported **2**; the retention
  preview (`days=30`) reported the same; running the scheduled task returned
  `succeeded` and deleted both 31/40-day-old rows while keeping the fresh row.
- `/schedules?preview_days=30` rendered the new task and retention row.
- Test CRs and keys were removed; prod/staging/PR 7/HTTPS stayed **200**, API
  **401/200**.

## System audit actors and resource activity timelines (loop 299)

Scheduled tasks run inside `audit::with_actor("system:<task>")`, and deploy
jobs inside `system:deploy`, so background writes no longer look like API
calls. The database, cache, and queue dashboard pages now render the last 20
audit rows for that resource through `audit::subject_history` (matching subject
types case-insensitively), with when, actor, action, and metadata.

Verified live:

- Running `cache_auto_upsize` with three high-memory samples upscaled
  `audit-cache-299` from 256 MB to 384 MB and recorded
  `cache.upsized` with actor **`system:cache_auto_upsize`**; the CR update it
  performed was also audited under the same actor.
- The `/databases/audit-db-299`, `/caches/audit-cache-299`, and
  `/queues/audit-queue-299` props carried the expected timelines
  (`database.created`/`.updated` by the user, `cache.created` by the user,
  `cache.updated`/`.upsized` by the system actor, `queue.created`).
- Test CRs and cache samples were deleted; prod/staging/PR 7/HTTPS stayed
  **200**, API **401/200**.

## Database-user credential audit (loop 300)

Creating, rotating, and deleting a database user now records
`database.user_created` (with privileges), `database.user_rotated`, and
`database.user_deleted` under the database subject. Metadata contains only the
user name; the password URL is never logged.

Verified live on a throwaway Postgres database:

- Create returned **200** and audited `{ "user": "audit_user_300",
  "privileges": "read-write" }`.
- Rotate returned **200** and audited only `{ "user": "audit_user_300" }` (a
  first cut accidentally logged the whole user object with its URL; that row
  was deleted and the handler fixed before the final check).
- Delete returned **204** and audited the user name.
- The database and its audit rows were removed; prod/staging/PR 7/HTTPS
  stayed **200**, API **401/200**.

## Resource activity CSV (loop 301)

The audit timeline on the database, cache, and queue pages can be downloaded as
CSV from the web and JSON API paths (`/{resources}/{name}/activity.csv`).
Columns are `created_at,actor,action,metadata`, quoted with the shared
`csv_field` helper; the response sets `text/csv` and an attachment filename.

Verified live:

- All three endpoints returned header + rows; metadata JSON was quoted and its
  inner quotes doubled (`""storageGb"":2`).
- Content type and `content-disposition: attachment; filename="<name>-activity.csv"`
  were correct.
- The built dashboard bundle includes the Activity header "Download CSV" link
  for each page.
- Test resources and their audit rows were deleted; prod/staging/PR 7/HTTPS
  stayed **200**, API **401/200**.

## Bucket activity timeline (loop 302)

The bucket page now renders its last 20 audit entries (create/update/delete and
object operations) through the shared `AuditTimeline`, with a CSV download at
`GET /buckets/{bucket}/activity.csv` (web and API). Subject type `bucket`
matches the events the bucket handlers already record.

Verified live with a throwaway bucket:

- Create and update produced `bucket.created` and `bucket.updated`; the CSV
  returned both rows with quoted metadata and
  `content-disposition: attachment; filename="audit-bucket-302-activity.csv"`.
- The page props carried the same two entries.
- The bucket, its `<name>-env` Secret, and its audit rows were deleted.

## Environment activity timeline (loop 303)

The environment page renders its last 20 audit entries through the shared
`AuditTimeline` and offers `GET /environments/{environment}/activity.csv` on
the web and JSON API. It covers deploy, update, health, recovery, and command
events recorded under the environment slug.

Verified live on `staging`:

- The CSV returned the header plus `environment.recovered`,
  `deployment.queued`, and `environment.updated` rows, with
  `content-disposition: attachment; filename="staging-activity.csv"`.
- The page props carried the same entries and the built bundle includes the
  download link.

## Resource activity from the CLI and MCP (loop 304)

The activity CSV endpoints are reachable outside the dashboard:

- CLI: `stratus resource-activity <database|cache|queue|bucket|environment>
  <name> [--output file]`.
- MCP: `export_resource_activity` with `kind` and `name` returns the CSV text.
- Tool count is now **214**.

Verified live:

- `stratus resource-activity environment staging` printed the header and
  `environment.recovered`; `--output /tmp/act.csv` wrote 18.7 KB.
- `stratus resource-activity database audit-db-304` printed
  `database.created`.
- The MCP tool over stdio returned the same CSV lines for that database.
- The test database and its audit row were deleted.

## Audit webhook redelivery (loop 305)

`POST /organizations/{org}/audit-subscriptions/{id}/redeliver` re-sends the
newest event matching the subscription's action filter (or a specific
`event_id`) without moving the cursor. The payload adds `"redelivery": true`
and the attempt is audited as `audit.subscription_redelivered` or
`audit.subscription_redelivery_failed`. The dashboard has a Redeliver button;
CLI `audit-subscription-redeliver` and MCP `redeliver_audit_subscription` do
the same (MCP now 215 tools).

Also fixed: the delivery resolver compared subject types exactly, while managed
resources record `Database`/`Cache`/`Queue`; subscriptions filtered to
`database.*` never matched. `organization_for` now lowercases the subject type,
so those events resolve and deliver.

Verified live:

- Created a subscription for `database.*` pointing at a local hook and a
  throwaway database; re-sending its `database.created` event by id returned
  `200`, and the hook received `redelivery: true` with event 1108.
- "Latest" redelivery (no event id) sent the same event; the audit log recorded
  `audit.subscription_redelivered` twice with organization `local`.
- CLI and MCP calls both returned the same result.
- Subscription, database, hook, and test audit rows were deleted.

## Application audit and profile activity (loop 306)

`PATCH /applications/{app}` now records one `application.updated` event with a
`changes` object (secret values reduced to a boolean), and the application page
shows its audit timeline with a CSV download. The signed-in user's `/profile`
page lists their last 20 audit events (with subject) and downloads
`/profile/activity.csv`.

Also fixed the health mail template: `environment-health.html` had lost its
`{% endblock %}` in loop 296, so every health-alert email failed to render.

Verified live:

- Setting and clearing `notifications_email` on `siren` produced two
  `application.updated` rows with the expected `changes`, visible in the CSV
  (`siren-activity.csv`) and the page props.
- Logged in as a throwaway user; `/profile` showed its synthetic
  `application.updated` entry with subject `application:siren`, and
  `/profile/activity.csv` returned the matching row.
- A synthetic environment with three unready samples sent one health alert;
  the log shows the rendered email (`"... is unhealthy"`) and no template
  error. The environment, samples, test user, and audit rows were deleted.

## Per-organization audit retention (loop 307)

Organizations can set `audit_retention_days` (1 to the platform window) through
the quotas form, `PATCH /organizations/{org}`, CLI `org-update
--audit-retention-days`, and MCP `update_organization`. The daily audit prune
now loads organizations with a custom window, resolves each old event to its
owning organization (case-insensitive subject matching), and deletes it past
that organization's cutoff.

Also fixed CLI `org-update`: unset fields were serialized as `null` and cleared
quotas/notifications; they are now omitted.

Verified live:

- `audit_retention_days: 200` returned **422** ("must be 1-90 days"); `30`
  returned **200**. A 40-day and a 5-day synthetic `application` event for
  `siren` were pruned, leaving only the 5-day event.
- The quotas form set `45` (302) and cleared it (302), leaving other quotas and
  the usage alert threshold unchanged.
- CLI `org-update local --audit-retention-days 50` set 50 and kept the alert
  threshold at 80; MCP set 60; the setting was cleared afterwards.

## Audit webhook actor filters (loop 308)

Audit subscriptions now carry `actors` patterns (default `*`, prefix patterns
such as `system:*`, or exact emails) alongside `actions`. Dispatch and
redelivery require both to match. Exposed in the dashboard (column and form),
API store/update, CLI `--actors`, and MCP.

Verified live with a local hook:

- An invalid actors value was rejected with **422**; `system:*` was accepted.
- After a user `cache.updated`, a system `cache.updated`, and a system
  `cache.upsized`, dispatch delivered exactly the two system events and
  skipped the user event.
- CLI `audit-subscription-create --actors ops@example.com` stored the filter;
  MCP `update_audit_subscription` changed it back to `*`.
- Test subscriptions, cache, samples, hook, and audit rows were removed.

## Organization activity timeline (loop 309)

The organization page renders the organization-wide audit stream through the
shared `AuditTimeline` (with subjects) and downloads it at
`GET /organizations/{organization}/activity.csv` (web and API). Events are
resolved to the organization with the same resolver used by audit webhooks, so
application, environment, resource, bucket, deployment, and host subjects are
all included.

Verified live on `local`:

- The CSV returned `application.updated`, `environment.recovered`, and
  `deployment.queued` rows with an attachment filename.
- The page props carried the same entries with subject types/ids.

## Inline audit webhook editing (loop 310)

Each audit webhook row on the organization page has an inline form for its URL,
action filters, and actor filters, posting to
`POST /organizations/{org}/audit-subscriptions/{id}/update` (web) and reusing
the API update validation.

Verified live with a throwaway subscription:

- Editing URL, actions (`cache.*,database.created`), and actors (`system:*`)
  returned **302**; the API then reported the new values.
- The subscription and its audit rows were deleted.

## API token expiry reminders (loop 311)

A daily 04:45 task emails the owner of each API token expiring within
`STRATUS_TOKEN_EXPIRY_ALERT_DAYS` (default 7), audits `token.expiry_alert`, and
dedupes per token for 24 hours. It appears on the schedules page and can be run
on demand; the mail template is `mail.token-expiry`.

Verified live with a throwaway token expiring in three days:

- The first run logged one "API token expiring: expiry-test-token" email and
  audited `{ "token": "expiry-test-token", "user": "alice@example.test",
  "days": 3 }`.
- The second run sent nothing (24-hour dedupe).
- The token and its audit row were deleted.

## Organization activity from the CLI and MCP (loop 312)

`stratus org-activity <organization> [--output file]` downloads the
organization CSV stream, and MCP `export_organization_activity` returns it as
text. MCP now exposes **216 tools**.

Verified live on `local`: the CLI printed the header and an
`environment.recovered` row; the MCP tool returned the same lines.

## Token expiry visibility (loop 313)

The tokens page shows `days_remaining` for each expiring token with an amber
badge at seven days or fewer, plus "expires today" and "expired"; the tokens
JSON API carries the same value.

Verified live with two throwaway tokens: the page props reported `-2` for an
expired token and `3` for one expiring in three days. Both rows were deleted.

## Token staleness badges (loop 314)

The tokens page flags tokens unused for 30+ days (or never used since creation)
with an amber "unused N day(s)" badge; the tokens JSON API carries
`days_since_used` and `stale`.

Verified live: a token created 40 days ago with no use reported `stale: true`
and 40 days; one used 5 days ago reported `stale: false` and 5 days. Both rows
were deleted.

## Per-host route activity (loop 315)

Each row in the route table links to `/routes?host=<host>`, which renders the
host's last 20 audit events (certificate issuance/removal, alert state clears,
expiry alerts) through `AuditTimeline`, with a CSV download at
`GET /routes/{host}/activity.csv` (web and API).

Verified live for `staging.siren.local`: the page props reported the selected
host and the synthetic `route.certificate_issued` event plus alert-state rows;
the CSV returned both. The synthetic row was deleted.

## Deployment approval reminders (loop 316)

A daily 08:30 task emails the application's alert address for deployments that
have waited longer than `STRATUS_APPROVAL_REMINDER_HOURS` (default 12) with
`approved_at` empty and status `queued`. It audits
`deployment.approval_reminder` and dedupes per deployment for 24 hours.

Verified live with a synthetic queued deployment two days old:

- The first run logged one "needs approval" email and the audit row with
  application/environment metadata.
- The second run sent nothing (24-hour dedupe).
- The deployment and its audit row were deleted, and the alert email cleared.

## Deployment waiting badge (loop 317)

Queued deployments without `approved_at` show an amber "waiting Nh" badge in
the environment deployments list, computed from `created_at`.

Verified live with a synthetic queued deployment five hours old: the page props
reported status `queued` and `approved_at: null`, and the built bundle contains
the badge. The row was deleted.

## Environment CSV exports (loop 318)

Readiness samples and Kubernetes events download as CSV from
`/environments/{environment}/health-history/export?hours=N` and
`/environments/{environment}/events/export?limit=N` (web and API), with links on
the environment and events pages.

Verified live:

- Two synthetic readiness samples produced `sampled_at,ready` rows with an
  attachment filename.
- A synthetic Kubernetes event (`staging-test` deployment) appeared in the
  events CSV with type, reason, message, count, and last-seen columns.
- Samples and the event were deleted.

## Audit log pagination (loop 319)

The audit page shows 200 events per page with "Older events" (`before_id`) and
"Back to newest" links, preserving action/actor/subject/day filters.

Verified live with 210 synthetic rows: the first page reported 200 events and
`next_before` 1156; the second page started at id 1155 (all older). The
synthetic rows were deleted.

## Wildcard audit filters (loop 320)

The audit page, JSON API, and CSV export accept a trailing `*` in `action` and
`actor` (`cache.*`, `system:*`) and translate it to a `LIKE prefix%` filter.

Verified live after a system cache up-size:

- `GET /api/audit-logs?actor=system:*` returned only `system:cache_auto_upsize`.
- `GET /api/audit-logs?action=cache.*` returned `cache.created`, `.updated`,
  `.upsized`, `.deleted`.
- `/audit?actor=system:*` rendered only system actors.
- The test cache, samples, and its audit rows were deleted.

## Slow-query and cache-key CSV (loops 321-322)

`GET /databases/{database}/slow-queries/export` and
`GET /caches/{cache}/keys/export?pattern=*&limit=N` return CSV reports with
download links on the database and cache pages.

Verified live:

- A ready Postgres database returned `query,calls,total_ms,mean_ms,rows` with
  real `pg_stat_statements` rows and an attachment filename.
- A ready cache with `csv:demo` and `csv:counter` returned both keys as
  `string` with `-1` TTL.
- The database, cache, and their audit rows were deleted.

## Timeline links to the audit log (loop 323)

Each resource activity timeline now shows "Open in audit log" with a
`subject_id` filter next to its CSV download. The built bundle contains the
link; no backend change.

## Automatic domain verification (loop 324)

A daily 05:30 task resolves every pending custom domain, marks resolvable ones
`verified`, and audits `domain.verified` with `automatic: true` under
`system:domain_verification`.

Verified live with two synthetic pending domains: `localhost` became verified
with the audit row, while `does-not-exist.invalid` stayed pending. Both rows and
the audit entry were deleted.

## Domain lifecycle audit (loop 325)

Custom domains record `domain.created` (environment and kind),
`domain.verified` (manual, `automatic: false`), and `domain.deleted`.

Verified live with a throwaway `localhost` domain: create, manual verify
(`verified`), and delete produced the three audit rows. The domain and rows were
deleted.

## Domain org resolution and verified emails (loops 326-327)

The audit webhook resolver maps `domain` subjects to their organization via the
domain's environment, and falls back to `metadata.environment` when the domain
row is gone, so `domain.deleted` still reaches org timelines/subscriptions. A
verified domain (manual or automatic) emails the application alert address once
per transition (`mail.domain-verified`); repeat manual verifications do not
send again.

Verified live:

- After creating and deleting `localhost`, the organization CSV contained both
  `domain.created` and `domain.deleted`.
- With the alert email set, the first manual verify logged one "Domain verified:
  localhost" email and audited `notified: true`; the second audited
  `notified: false` and sent nothing.
- The domain, email setting, and audit rows were cleaned up.

## Stalled-domain alerts (loop 328)

A daily 05:45 task emails the application alert address when a pending domain
has been waiting longer than `STRATUS_DOMAIN_PENDING_ALERT_DAYS` (default 7). It
audits `domain.verification_stalled` and dedupes weekly per host.

Verified live with a pending domain ten days old:

- The first run logged one "Domain still pending" email and the audit row with
  environment/days metadata.
- The second run sent nothing (weekly dedupe).
- The domain, email setting, and audit row were removed.

## Domain check timestamps (loop 329)

The environment domains list shows "checked <updated_at>" for each domain.

Verified live: a throwaway `localhost` domain appeared with its status and an
`updated_at` in the page props. The domain and its audit rows were deleted.

## OpenAPI export coverage (loop 330)

`packages/api/openapi.yaml` now documents the resource/organization/host
activity CSVs, environment health and event exports, slow-query and cache-key
exports, and the organization `audit_retention_days` field. `ruby
YAML.load_file` parses the file.

## Route table CSV (loop 331)

`GET /routes/export` returns the filtered route table as CSV (host,
application, environment, paused, scale-to-zero, ready replicas, TLS state,
domain status, requests, 5xx, last request) with a dashboard download link.

Verified live: the endpoint returned the three real hosts with TLS `ok`/`missing`
and an attachment filename.

## Wildcard subject filters (loop 332)

Audit `subject_type` and `subject_id` now accept a trailing `*` on the page, API,
and CSV export and translate to `LIKE prefix%`.

Verified live: `subject_id=siren*` returned `siren`, `siren-imp`, `siren-mcp`,
`siren.local`; `subject_type=env*` returned `environment`.

## Host activity from the CLI and MCP (loop 333)

`stratus resource-activity host <host>` and MCP `export_resource_activity` with
`kind: "host"` download a gateway host's audit CSV.

Verified live for `staging.siren.local`: both returned the header and
`route.alert_state_cleared` rows.

## Member list CSVs (loop 334)

Environment and organization member lists download as CSV
(`/environments/{environment}/members/export`,
`/organizations/{organization}/members/export`) with user id, name, email, and
role.

Verified live: the organization export returned Alice (owner) and Bob (member);
the environment export returned the header (no explicit grants). Both set
attachment filenames.

## Token inventory CSV (loop 335)

`GET /tokens/export` returns name, scopes, user, expiry and days remaining,
last-used and idle days, and a stale flag, with a dashboard download link.

Verified live: the CLI token and two Alice tokens returned with their scopes,
last-used timestamps, and stale `false`.

## Deployment history CSV (loop 336)

`GET /environments/{environment}/deployments/export` returns id, status, commit,
image, created/approved timestamps, and duration, with a download link on the
deployments page.

Verified live on staging: the CSV returned succeeded deployments with images and
durations and an attachment filename.

## Bucket list CSV (loop 337)

`GET /applications/{application}/buckets/export` lists attached buckets from the
database (no S3 call) with endpoint, region, bucket name, path style, and
creation time, linked from the resources page.

Verified live with a throwaway bucket: the CSV returned its row and an attachment
filename. The bucket and its audit rows were deleted.

## Certificate inventory CSV (loop 338)

`GET /certificates/export` lists every routed host with issuer, expiry, days
remaining, and state, linked from the routes page.

Verified live: `127.0.0.1` was `missing`; the three Siren hosts showed
`stratus-ca`, 89 days remaining, `ok`, with an attachment filename.

## Retention preview overrides (loop 339)

The schedules retention dry-run now lists per-organization audit retention
overrides as `organization_retention: [{ organization, days }]` and renders
them under the preview table.

Verified live: setting `local` to 30 days made the preview report
`[{"organization":"local","days":30}]`; the override was cleared afterwards.

## Application inventory CSV (loop 340)

`GET /applications/export` returns the caller's visible applications with name,
slug, organization, region, runtime, branch, and repository, linked from the
dashboard.

Verified live: the CSV returned Siren's row with organization `local`, runtime
`laravel-rust`, and repository `siren`.

## Environment and organization inventory CSVs (loops 341-342)

`GET /applications/{application}/environments/export` lists environments
(name, slug, branch, status, created) and `GET /organizations/export` lists the
caller's organizations (name, slug, audit retention, created), each linked from
its page.

Verified live: the environment CSV returned Siren's PR #7, production, and
staging rows; the organization CSV returned `Local`.

## Operational CSVs (loops 343-345)

Database backups, pending invitations, scheduled task runs, users, and audit
webhook deliveries export as CSV from the web and API, each linked from its
page.

Verified live:

- Backups exported the header for a throwaway database (no backup Jobs).
- A throwaway invitation appeared with email, role, expiry, and created time.
- Scheduled runs returned recent task history rows.
- Users returned Alice and Bob; deliveries returned the header (none pending).
- Test database, invitation, and audit rows were deleted.

## OpenAPI inventory exports (loop 346)

OpenAPI now documents the application/environment/organization lists, member,
invitation, delivery, deployment, user, token, backup, bucket, route,
certificate, and scheduled-run CSVs. `ruby YAML.load_file` parses the spec.

## Redeliveries in delivery history (loop 347)

`audit.subscription_redelivered` and `audit.subscription_redelivery_failed` are
included in the per-subscription delivery list and the organization delivery
CSV, labelled `redelivered`/`redelivery failed`.

Verified live with a local hook and a throwaway database event: redelivery
returned 200, and both the list and CSV showed `redelivered`, HTTP 200, one
event. The subscription, database, hook, and audit rows were removed.

## Queue alert-state CSV (loop 348)

`GET /queues/alerts/states/export` returns queue backlog alert dedupe windows
(queue, alerted_at), linked from the queue page.

Verified live with a synthetic state row: the CSV returned `csv-queue-348` and
the timestamp; the row was deleted.

## Release hygiene (loop 349)

Full `cargo fmt --check` and test pass across the workspace: domain 37, control
plane 97, operator 24, gateway 37, CLI 2, MCP 4, wake proxy 4 — **205 tests**.
README's gateway count was corrected from 34 to 37, and the queue alert-state
export was added to OpenAPI.

## WWW→apex redirect (loop 350)

Docker Hub pulls worked again, so the gateway image was rebuilt (`gateway:linux`,
121 MB) and imported into the kind node; the deployment rolled cleanly.

The gateway now redirects `www.<host>` permanently (308) to the routed apex
when the apex is an explicit route and `www` is not routed itself. Scheme, port,
path, and query are preserved; WebSocket upgrades are never redirected.

Verified live:

- staging chain over HTTP: `www.staging.siren.local:18084/siren?tab=1` → 308 →
  `staging.siren.local:18084/siren?tab=1` → **200**, 1 redirect.
- staging chain over HTTPS: `www.staging.siren.local:18443/siren` → 308 →
  `https://staging.siren.local:18443/siren` → **200**, 1 redirect.
- production: `www.siren.local:18084/siren?x=1` → **308**,
  `location: http://siren.local:18084/siren?x=1`; over TLS → **308**,
  `location: https://siren.local/siren`.
- `www.unknown.local` → **404** (no route; no redirect).
- Gateway tests **41** (was 37).

## Full Siren BuildKit build (loop 351)

Docker Hub pulls worked again. Installed `buildctl` 0.35.1 (`brew install
buildkit`), ran a rootless `moby/buildkit` daemon (insecure Zot registry config)
and `zot` on `:5050`, and built the Rust + Node base image from
`deploy/images/rust` (pushed as `host.docker.internal:5050/stratus/rust:1.100-bookworm`).

Then `POST /api/environments/staging/deploy` with no image built the complete
Siren app through the control plane: `npm ci && npm run build && cargo build
--release` → push `host.docker.internal:5050/siren:manual` (1.0 GB image).

- Cold build ~14 min; node pulled the image in 18 s.
- The first rollout failed readiness: the generated Dockerfile never set the
  bind address, so Laravel Rust listened on `127.0.0.1:8000` while the platform
  probes `0.0.0.0:8080`. The `siren:linux` fixture bakes those env vars; the
  generated image did not.
- Fix: `render_dockerfile_with_base` now emits `ENV SERVER_HOST=0.0.0.0`,
  `ENV SERVER_PORT=<port>`, and `RUN chown -R 1000:1000 /workspace`; domain
  tests assert all three. The control-plane binary was rebuilt and restarted.
- Verified live with `SERVER_HOST`/`SERVER_PORT` set on staging: deployment 104
  rolled out `host.docker.internal:5050/siren:manual` (digest `sha256:cadaf24b…`);
  `/siren`, `/`, and `/up` return **200**, and the `www.`→apex chain still works.
- With ~8 GB of host headroom the full rebuild succeeded: `npm ci && npm run
  build && cargo build --release` → manifest `sha256:3a26a305…`. The registry
  config carries `SERVER_HOST=0.0.0.0` and `SERVER_PORT=8080`.
- Restaged with the env vars removed from the CR: the pod logs `Server running
  at http://0.0.0.0:8080` and `/siren`, `/`, and `/up` return **200**, proving
  the generated image is self-contained.
- Operational gotcha: containerd kept the old digest under the same tag, so the
  first same-tag redeploy reused `cadaf24` (no ENV). An explicit `crictl pull`
  fetched `3a26a305`; a same-tag rebuild needs that or an image digest.

## Env-var deletion via the API (loop 352)

`PATCH /environments/{environment}` with an `env` map used a JSON merge patch,
so a key removed from the submitted map stayed on the CR. The handler now
computes a deletion-aware patch: keys that exist today but are absent from the
new map are sent as `null` (merge-patch deletion).

Verified live on staging: adding `TEST_UNSET=1` raised the CR env to 21 keys;
PATCHing the original 20-key map removed it (CR back to 20, `APP_URL` and
`FEATURE_FLAG` intact) and the Deployment env no longer contains it. Staging
stayed **200**. Control-plane tests are now **99**.

## Automatic canary analysis and rollback (loop 353)

The gateway now attributes a response to the canary: `route_request` sets a
`CanaryFlag` when it selects the canary upstream, and the metrics middleware
records per-host `stratus_gateway_host_canary_requests_total` and
`stratus_gateway_host_canary_responses_5xx_total`.

The control plane reads those counters through the gateway service proxy and
compares the canary error rate with the baseline (total − canary). The canary
API response and the environment page show the analysis; a minute scheduled
task (`canary_analysis`) aborts a canary when it has at least
`STRATUS_CANARY_MIN_REQUESTS` (20) requests and an error rate above
`STRATUS_CANARY_MAX_ERROR_RATE` (0.10) and the baseline by 5 points.

Verified live on staging:

- Started a canary with `siren:missing` (the pod cannot pull), weight 0.
- 26 requests with `x-stratus-canary: 1` returned **502**; the gateway counters
  reported 26 canary requests / 26 canary 5xx.
- `GET /api/environments/staging/canary` returned `verdict: regressing`
  (canary 100%, baseline 0%), and the environment page rendered it.
- `POST /api/scheduled-runs/canary_analysis/run` cleared the canary image,
  removed its Deployment, audited `canary.aborted` with `automated: true` and
  the metrics, and staging stayed **200**.

## Unique build tags (loop 354)

Every manual BuildKit deploy previously tagged the image `manual`, so a
rebuild produced the same image string and the Deployment never rolled; the
node kept the old digest. Manual builds now tag `manual-<deployment id>`.

Verified through the same BuildKit path with a tiny Node dummy app (the disk
was too tight for a full Rust rebuild; the full build was verified in loop 351):

- deploy 142 pushed `host.docker.internal:5050/siren:manual-142`; the CR and
  Deployment both took the new tag and a new ReplicaSet rolled out;
- `/up` returned `ok` from the dummy image, and the deployment succeeded;
- deploy 143 restored `host.docker.internal:5050/siren:manual` (the real built
  Siren) and staging returned **200**.

## Canary auto-promote (loop 355)

`POST /environments/{env}/canary` accepts `auto_promote`. The start handler
snapshots the host's current canary counters into the CR
(`canaryStartRequests` / `canaryStart5xx`), so the analysis only counts traffic
from this canary run, and the minute `canary_analysis` task promotes a healthy
canary after `STRATUS_CANARY_PROMOTE_REQUESTS` (default 100) requests.

Verified live on staging:

- Started `siren:linux` with `auto_promote` (the snapshot recorded the earlier
  test's 132 requests / 26 errors, so they were ignored).
- 105 canary requests returned **200**; the analysis read 105 canary requests,
  0 errors, `healthy`.
- `POST /api/scheduled-runs/canary_analysis/run` promoted `siren:linux`:
  staging's image changed, the canary fields cleared, the canary Deployment
  was removed, and `canary.promoted` was audited with `automated: true` and
  `image: siren:linux`.
- Deployment 144 restored `host.docker.internal:5050/siren:manual`; staging
  returned **200** with no `SERVER_HOST`/`SERVER_PORT` env vars.

## Siren 0.2.0 redeploy (loop 356)

Siren moved to `laravel-rust 0.2.0`. The `laravel-rust-reverb` 0.2.0 crate is
byte-identical to 0.1.4 (a `diff -ru` of the sources is empty), so the Reverb
server behavior is unchanged; the release is a framework-wide version bump.

- Full BuildKit build produced `host.docker.internal:5050/siren:manual-180`.
  The 0.2.0 dependency tree needs ~12 GB of headroom; local caches were cleaned
  first (`cajonvegano/.npm-cache`, `audio-dev/build`, knopman `.pnpm-store`,
  `vendor`, and `web/dist`).
- The deploy command `./siren migrate --force` failed: the generated image
  installs the binary at `/usr/local/bin/siren`, not in `/workspace`. Staging's
  deploy command is now `/usr/local/bin/siren migrate --force`.
- Deployment 181 ran the migrations and rolled out `manual-180`; staging is
  **200**.
- The Reverb CR still pointed at `siren:linux` with `./siren reverb:start`; it
  now uses `host.docker.internal:5050/siren:manual-180` with
  `/usr/local/bin/siren reverb:start`. All 3 replicas rolled, and
  `GET /up` through the gateway returns `{"health":"OK"}`.
- prod / staging / PR 7 / HTTPS all **200**.

## Runtime deploy default and paths (loop 357)

The generated image installs the binary at `/usr/local/bin/{binary}`, but the
runtime spec and the Siren CRs used `./{binary}`. `BuildSpec` now exposes
`install_path`, `deploy_command`, and `start_command`; `BuildPlan` carries the
default `deploy_command`, and `DeployJob` uses it when the environment has no
explicit command. Prebuilt images still require an explicit command because
their layout is unknown (the Siren fixture's binary is at `/app/siren`).

The runtime spec now says `/usr/local/bin/{binary}` for both deploy and start,
and the build-plan API returns `deploy_command`
(`/usr/local/bin/siren migrate --force`). Control-plane tests are **109**
(total **221**). Staging keeps its explicit command for the prebuilt image.

While doing this: the control plane has **no Reverb provisioning code**. The
operator reconciles a `Reverb` CR and the gateway routes it, but `siren-reverb`
was created manually. Managed Reverb attach/detach is the next M1 gap.

## Managed Reverb provisioning (loop 359)

The control plane now creates the `Reverb` CR itself. `POST
/environments/{environment}/reverb` reads the environment's image and deploy
command, derives the binary (`/usr/local/bin/{binary}`), mints or reuses
`REVERB_APP_ID/KEY/SECRET`, creates `<environment>-reverb`, and injects
`BROADCAST_CONNECTION=reverb` plus `REVERB_*`/`VITE_REVERB_*` into the
environment. `DELETE` removes the CR and the variables. The gateway picks up
the new host on its next Reverb sync, and the operator creates the
Deployment/Service.

Verified on `staging`: the hand-made `siren-reverb` CR was deleted, then
`stratus reverb staging --enable` created `staging-reverb`
(`ws.siren.local`, 1 replica) and reused the existing key/secret. `GET /up`
through the gateway returned `{"health":"OK"}` and staging stayed **200**.
`--disable` deleted the CR, removed every `REVERB_*` variable, and the host
returned **404**. Re-enabling minted a fresh key/secret shared by the CR and
the app (both rolled), and the host was healthy again. The dashboard
environment page shows the state and an enable/disable form; the API exposes
`GET/POST/DELETE`, the CLI `stratus reverb`, and MCP `get_reverb` /
`enable_reverb` / `disable_reverb`.

Tests are **227** (control plane 115, +6) and MCP exposes **219** tools.

## Reverb lifecycle safety (loop 360)

Managed Reverb now cleans up after itself. Deleting an environment removes its
`<env>-reverb` CR (the CR is not owned by the Environment, so it used to leak).
An hourly `prune_reverbs` task deletes any `<name>-reverb` whose environment no
longer exists, and `POST /api/reverbs/prune` runs the same sweep on demand
(platform admin; CLI `stratus reverb-prune`, MCP `prune_reverbs`).

Cloning an environment copies the environment spec, so it used to copy the
source `BROADCAST_CONNECTION`/`REVERB_*` variables and broadcast with the
source credentials. The clone now strips those variables and provisions its own
Reverb CR with fresh credentials and a per-slug host
(`ws.<clone>.<base domain>`).

Verified live: a planted `ghost-reverb` CR was pruned while `staging-reverb`
stayed; cloning `staging` to `staging-clone` produced
`staging-clone-reverb` with a new key and `ws.staging-clone.siren.local`
(health OK) while staging's key was unchanged; deleting the clone removed its
CR and pods. Control-plane tests are **117** (total **229**), MCP **220 tools**.

## Unique Reverb hosts (loop 361)

Two environments could claim the same WebSocket host: the default was always
`ws.<base domain>`. `attach` now lists the existing `Reverb` CRs, keeps an
explicit host only when it is free (otherwise **409** with the claimant), and
falls back to the environment-scoped `ws.<env>.<base>` when the short host is
taken. Re-attaching keeps the environment's own host.

Verified live: staging kept `ws.siren.local`; a clone (`host-test`) got **409**
when asked for `ws.siren.local`; after `--disable`, `--enable` without a host
picked `ws.host-test.siren.local` (health OK). Deleting the clone removed its
CR and pods. Control-plane tests are **119** (total **231**).

## Reverb in application export/import (loop 362)

The export now carries a top-level `reverbs` array (`environment`, `hosts`,
`replicas`, never the secret), and import re-provisions managed Reverb for each
matching environment. Imported specs have their `REVERB_*` /
`BROADCAST_CONNECTION` variables stripped first, so the source credentials are
never copied; the importer tries the exported host and falls back to a unique
one on **409**. Application deletion also removes each environment's Reverb CR.

Verified live: the Siren export listed `staging`/`ws.siren.local`; importing a
minimal manifest created `reverb-import-staging-reverb` with a fresh key,
`KEEP_ME` preserved, and `ws.reverb-import-staging.siren.local` (health OK,
because the short host was taken). Deleting the imported application removed
the CR and pods. Control-plane tests are **120** (total **232**).

### Import preview parity (loop 363)

The dry-run import preview now lists planned Reverb resources with their target
environment, CR name, requested host, `host_conflict`, replicas, and `exists`.
A conflicting host does not make the import non-creatable because the execute
path falls back to a unique host.

Verified on the Siren manifest: the preview reported
`reverb-import-staging-reverb`, host `ws.siren.local`, `host_conflict: true`,
and `creatable: true`.

### Import CLI summaries (loop 364)

`stratus app-import` now reports the planned/imported Reverb count in both the
dry-run line (`1 reverb(s)`) and the execute summary, matching the API's
`reverbs` field.

### Import preview dashboard parity (loop 365)

The dashboard import preview now lists planned Reverb resources with their CR
name, host, a "host in use → fallback" note, replicas, and existence, and the
summary line includes the Reverb count. Verified by posting the Siren manifest
to `/applications/import/preview` and checking the Inertia props.

### Managed Reverb complete

Reverb now covers provisioning, disable/destroy cleanup, hourly orphan sweep,
clone provisioning, unique-host selection, export/import, and preview parity
across the API, CLI, MCP, and dashboard.

## Reverb parity: Pusher variables and allowed origins (loop 366)

Research against Laravel Cloud's managed WebSockets showed three parity items:
inject `PUSHER_*` alongside `REVERB_*` for non-Laravel SDKs, support allowed
origins, and decide the cluster-vs-per-environment topology. The first two are
implemented; the topology is recorded in
`docs/adr/0006-managed-reverb-topology.md`.

Enable now also sets `REVERB_APP_ALLOWED_ORIGINS` on the `Reverb` CR. Values are
normalized to the `Origin` host Reverb compares (`https://app.example.com:443`
becomes `app.example.com`; `*.example.com` and `*` pass through). The API, CLI
(`--allowed-origins`), MCP, and dashboard expose it.

Verified live on staging with `127.0.0.1,staging.siren.local`:

- Origin `http://evil.test` -> `pusher:error` 4009 `Origin not allowed`
- Origin `http://127.0.0.1:18084` -> `pusher:connection_established`
- Origin `http://staging.siren.local` -> `pusher:connection_established`
- staging **200**, `ws.siren.local` `/up` OK
- The app environment now carries `PUSHER_APP_ID/KEY/SECRET`,
  `PUSHER_HOST/PORT/SCHEME` alongside the `REVERB_*` variables.

Control-plane tests are **122** (total **234**).

## Public deploy hooks (loop 367)

Laravel Cloud, Vercel, and Coolify all expose a URL that starts a deployment
from CI. Each environment now has one:

- `GET` / `POST` / `DELETE /environments/{environment}/deploy-hook` manage it.
- `POST /api/webhooks/deploy/{token}` is public (excluded from API auth like the
  Git webhooks) and uses the token as the credential.
- The CLI (`stratus deploy-hook`), MCP (`get/rotate/revoke_deploy_hook`), and
  the dashboard environment page surface it.

The hook builds the environment's configured branch and runs the same guards as
the authenticated deploy endpoint (paused, deploy-locked, deployment in
progress, compute quota). Tokens are stored so the dashboard can show the URL;
rotate if one leaks.

Verified live: rotating returned a URL; a bad token returned **404**; the valid
token queued deployment 182 (its build failed because BuildKit is stopped);
revoking made the URL **404**; rotating again restored it and the dashboard
shows the URL. Tests are **236** (control plane **124**), MCP **223 tools**.

Gotcha: the `migrations!` macro compiles the directory at build time, but Cargo
does not always re-expand it when only a file is added. Touch `src/app.rs` (or
clean the crate) after adding a migration, then run `migrate --force`.

## Gateway cache purge (loop 368)

The gateway cached public responses but had no way to clear them, so a deploy
could serve stale HTML until the TTL. The control plane now exposes
`POST /environments/{environment}/purge-cache` (CLI `stratus purge-cache`, MCP
`purge_environment_cache`, dashboard button). It stamps
`stratus.dev/cache-purged-at` on the Environment; the gateway watches that
annotation and the `spec.image`, purging each host's entries when either
changes, so deploys purge automatically too.

`ResponseCache::purge_host` removes keys for one host only: `a.example.com`
never matches `a.example.com.evil`.

Verified live with a throwaway cacheable app:

- first GET `x-cache: miss`, second `x-cache: hit`
- annotating the Environment purged it: gateway log `removed=1`, next GET
  `x-cache: miss`
- staging's API purge path logged `removed=0` because its HTML sets session
  cookies, so it is (correctly) not cached
- the throwaway Environment and image were deleted; pods and disk were restored

Gateway tests are **42**, total **237**, MCP **224 tools**. The gateway image
was rebuilt and imported (`gateway:linux`); restart the 18084/18443
port-forwards after the rollout.

## Gateway cache tags (loop 369)

Purging a whole host is too blunt for an app that renders a sitemap, a blog
index, and individual pages: a deploy of one page should not cold-start the
other 400. Apps can now tag responses (`Cache-Tag: sitemap`), and the purge
endpoint takes an optional tag.

The gateway indexes `Cache-Tag`/`Cache-Tags` on every cached response (comma or
whitespace separated, deduped, 32 tags × 64 chars maximum) and
`ResponseCache::purge_tag(host, tag)` removes only that host's matching
entries. Tags are host-scoped, so two environments that both tag `sitemap`
never purge each other.

`POST /environments/{env}/purge-cache?tag=page-a` stamps
`stratus.dev/cache-purge-tag` as `tag@stamp`; a tag-only change purges that tag
instead of the host, while image or host changes still purge everything. CLI
`stratus purge-cache --tag`, MCP `purge_environment_cache` with `tag`, and a
dashboard tag field all use the same path. Tags are validated to
`[A-Za-z0-9._:-]{1,64}` and rejected with **422** otherwise.

Verified live with a throwaway tagged app:

- `/page-a` and `/page-b` both `miss` → `hit`; untagged `/plain` cached too
- tag purge `page-a`: log `gateway cache tag purged host="tag-test.local"
  tag="page-a" removed=1`; `/page-a` `miss`, `/page-b` and `/plain` still `hit`
- invalid tag (`has space`) → **422**
- full purge → `removed=3`, both pages and the plain path `miss`
- MCP `purge_environment_cache {tag: "page-b"}` → `removed=1`, next GET `miss`
- the throwaway app, environment, image, and CRs were deleted

Gateway tests are **45**, total **241**, MCP **224 tools**. The gateway image
was rebuilt in Docker (a local macOS `cargo build --release` produces a Mach-O
binary and crashloops with `Exec format error` inside the Linux container).

## Deploy-hook rate limiting (loop 370)

The deploy hook is public by design, which also made it an unbounded way to
queue work. Each hook now carries a fixed one-minute window
(`deploy_hooks.window_started_at` / `window_count`): the 11th request in a
minute answers **429** with `Retry-After` and a JSON body, and every answer
carries `x-ratelimit-limit` / `x-ratelimit-remaining` so CI can back off.

The limit is 10/minute per hook, configurable with
`STRATUS_DEPLOY_HOOK_RATE_LIMIT`. Requests with a valid token count even when a
guard refuses them later (paused, quotas, deploy lock) — the point is to stop a
runaway loop, not to reward failing calls. Unknown tokens still 404 before any
accounting.

Verified live against a paused throwaway environment:

- status shows `rate_limit_per_minute: 10`
- ten POSTs → **409** `environment is paused`, the eleventh → **429**
  `retry-after: 59` with `{"error":"deploy hook rate limit exceeded"}`
- the guard response carries `x-ratelimit-limit: 10`,
  `x-ratelimit-remaining: 9`
- the throwaway app and environment were deleted

Control-plane tests are **130**, total **242**, MCP **224 tools**. The migration
is `2027_01_22_000000_add_rate_limit_to_deploy_hooks`.

## Cache purge by URL (loop 371)

Tags handle "purge everything that mentions the sitemap", but a page that
forgot its tag still needed a host-wide flush. `POST
/environments/{env}/purge-cache?path=/blog?page=2` stamps
`stratus.dev/cache-purge-path` and `stratus.dev/cache-purge-path-at`, and the
gateway removes exactly that key (plus its canary variant) on each host.
`tag` and `path` are mutually exclusive (**422**); a path must start with `/`,
stay under 512 characters, and contain no whitespace.

Verified live with a throwaway app:

- `/page-a`, `/page-a?x=1`, `/page-b` all `miss` → `hit`
- `purge-cache --path '/page-a?x=1'` → log `gateway cache path purged
  host="path-test.local" path="/page-a?x=1" removed=1`; that URL went `miss`
  while `/page-a` and `/page-b` stayed `hit`
- MCP `purge_environment_cache {path: "/page-b"}` → `/page-b` `miss`
- full purge afterwards still cleared the host (`removed=3`), so the full
  marker keeps precedence over tag/path markers
- **422** for `path=sitemap`, `tag=a&path=/b`, and a path with a space
- the throwaway app, environment, image, and CRs were deleted

Gateway tests are **46**, total **248**, MCP **224 tools**.

## Environment doctor (loop 372)

`docs/05` §3.6 and the runtime spec listed doctor rules that had never been
built. `GET /environments/{env}/doctor` now evaluates them from the environment
spec only (no cluster or app introspection), so the environment page can render
a report on every load.

Blockers: `APP_DEBUG` on in a production-like env; missing `APP_KEY`;
`SEARCH_ENGINE=database` with no Postgres resource. Warnings: `SERVER_HOST`
not `0.0.0.0`; `QUEUE_CONNECTION=database` with more than one replica;
`BROADCAST_CONNECTION=log` while Reverb is attached. Info: ephemeral
filesystem and the `X-Forwarded-*` trust reminder.

Surfaces: dashboard panel (severity badge and check list), `stratus doctor`
(exits non-zero on blockers), MCP `environment_doctor`, OpenAPI.

Verified live:

- staging: status `ok`, two info checks
- a throwaway environment with `APP_DEBUG=true`, no `APP_KEY`, and
  `SEARCH_ENGINE=database` reported three blockers and the CLI exited **1**
- `QUEUE_CONNECTION=database` with `replicas: 3` reported the warning and the
  CLI exited **0**
- MCP returned the same report; throwaway apps and environments were deleted

Control-plane tests are **137**, total **254**, MCP **225 tools**.

## Staged configuration: variables (loop 373)

`docs/00` §6.5 calls the deploy the commit point: a config change marks the
environment as changed and the deploy applies it with the image. Variables
were applied to the CR immediately, so the running environment could drift
from the last deployment.

Variable edits are now staged in `environments.settings.pending` (a JSON merge
patch shaped for future settings): the applied CR keeps the old value, the API
returns `variables` (applied), `effective` (what the next deploy applies),
`pending`, and a `summary`; `GET/DELETE /environments/{env}/pending` exposes
and discards the patch. Staging drops no-op edits, so "change then revert"
leaves nothing pending.

Deploy merges the patch with the image in a single CR patch, so the operator
rolls out once and the release captures code and config together. Deploy
commands run before the rollout, so the staged variables are passed into the
command Job directly. The patch is cleared only if it still matches what was
applied, so an edit made during the rollout is not lost.

Verified live with a prebuilt throwaway image:

- `GREETING=hello` applied; staging `GREETING=staged` left the CR and the pod at
  `hello`, while `pending` showed the change
- `stratus deploy --image pending-test:local` (deployment **183**) succeeded,
  the CR and pod moved to `staged`, and the pending patch cleared
- staging the applied value again produced no pending change
- staging then `DELETE /pending` restored an empty patch and left the CR at
  `staged`
- the throwaway app, environment, and image were deleted

This covers variables; resources, commands, and compute still apply
immediately (next loop). Control-plane tests are **143**, total **260**.

## Staged configuration: rollout settings (loop 374)

Loop 373 staged variables; the rest of the environment spec still applied
immediately. Settings that only take effect with new pods now stage too:
`resources`, `scheduler`/`schedulerCommand`, `deployCommand`,
`postDeployCommand`, awake windows, health probes, and CPU/memory sizing.
Operational and edge switches keep applying now: scaling
(`replicas`, autoscaling, schedule window), scale-to-zero, sleep timeout,
approval gate, CIDRs, rate limits, HTTPS, security headers, host, and branch.

The pending patch is the same merge patch; values equal to the applied spec are
dropped, and the deploy still applies image + config in one CR patch.

Verified live with a prebuilt image:

- PATCH `{health_period_seconds: 5, resources: ["demo-db"], force_https: true}`
  left `forceHttps=true` on the CR immediately while `healthPeriodSeconds` and
  `resources` waited as pending (`summary.total = 2`)
- deployment **184** applied both: CR showed `healthPeriodSeconds=5` and
  `resources=["demo-db"]`, and the pending patch cleared
- the throwaway app, environment, and image were deleted

Control-plane tests are **143**, total **260**.

## Deployment config snapshots and config-aware rollback (loop 375)

A deployment captured code but not configuration, so rolling back swapped the
image and left whatever env/resources were current. `docs/00` §6.5 calls the
deployment immutable and reproducible, and `docs/05` §4 step 10 expects an env
snapshot on rollback.

`roll_out` now reads the applied spec back and the job stores the
configuration subset (`env`, resources, commands, awake windows, probes, CPU
and memory) on the deployment. Rollback restages that snapshot before
deploying the release's image, and the automatic health-failure rollback
restores the previous config too.

Verified live with a prebuilt image:

- deployment **185** snapshot: `{"scheduler":false,"healthPath":"/",
  "healthPeriodSeconds":3}`
- staging `health_period_seconds=7` and deploying **186** moved the CR to 7 and
  snapshotted 7
- rollback to release 185 (deployment **188**) restored the CR to 3,
  snapshotted 3, and cleared the staged patch
- the first rollback attempt exposed a stale-row bug: `start_deployment` read
  the environment before the rollback staged the snapshot, so nothing applied
  (deployment 187). `start_deployment` now reloads the row first; 187 is kept
  as the failed attempt in the record.
- the throwaway app, environment, and image were deleted

Control-plane tests are **143**, total **260**.

## Configuration diff in deployment compare (loop 376)

Releases snapshot their config (loop 375) but compare only showed image,
digest, and commit, so "what changed in this release" was invisible when the
image was the same (a config-only deploy).

`GET /deployments/compare` now returns a `config` block: `available`, `same`,
and a `changes` list with flattened `env.KEY` entries plus every other config
key. Deployments from before snapshots report `available: false` rather than a
misleading "no changes". The dashboard compare page renders the list.

Verified live:

- deployments 189 → 190 (same image): `env.APP_ENV` staging → production,
  `env.NEW` unset → `"x"`, `healthPeriodSeconds` 3 → 7
- the throwaway app, environment, and image were deleted

Control-plane tests are **146**, total **263**.

## Slack notifications (loop 377)

Deployment notifications went to an HMAC-signed webhook or email; Slack
incoming webhooks expect `{"text": ...}`, so they were not directly usable.
Applications now take a Slack webhook URL; deployment events post a one-line
summary (`app/env: deployment succeeded`) and the test endpoint posts a sample.
Slack deliveries are recorded in the delivery log with retries like every other
channel, and the HMAC secret is not applied to them.

Verified live with a local HTTP sink:

- PATCH the Slack URL, `POST /applications/{app}/notifications/test` →
  `{"text":"This is a Stratus notification test."}`
- a deploy of an environment with no image failed the build and posted
  `{"text":"slack-test/slack-env: deployment build_failed"}`
- the delivery log shows both as `delivered`
- the throwaway application, environment, and sink were removed

Control-plane tests are **147**, total **264**.

## Masked environment variables (loop 378)

Every variable value was returned in the clear, so `APP_KEY`, Pusher/Reverb
secrets, and database passwords were visible to anyone with view access (and in
the dashboard HTML). Sensitive keys (`*_KEY`, `*SECRET*`, `*TOKEN*`,
`*PASSWORD*`, `*PRIVATE*`, `*CREDENTIAL*`) now come back masked
(`••••••••`) with a `masked_keys` list; pending staged values are masked too.

Revealing requires **manage** access, is audited as
`environment.variables_revealed`, and works through the API (`?reveal=true`),
CLI (`env-vars --reveal`), MCP (`list_env_vars {reveal: true}`), and the
dashboard link.

Verified on staging:

- default API: `APP_KEY: ••••••••`, `APP_ENV: production`, six masked keys
  (APP_KEY, PUSHER_*, REVERB_*, VITE_REVERB_APP_KEY)
- `?reveal=true` returned the real key and `revealed: true`
- CLI and MCP masked by default and revealed on request
- audit log rows `environment.variables_revealed` for each reveal

Control-plane tests are **149**, total **266**.

## Staged secrets stay out of the database (loop 379)

Staging stored the whole pending patch in `environments.settings`, so editing
`APP_KEY` or a password wrote the secret into Postgres. Sensitive keys now take
a different path: the value goes straight into the environment's Kubernetes
Secret, the database stores only `pending.secrets: { KEY: true }`, and the
deploy drops the CR copy (`env[KEY] = null`) so the Secret value wins when the
pods restart. Plain variables keep using the staged spec patch.

Verified live with a throwaway app that echoes `APP_SECRET`:

- created with `env.APP_SECRET=cr-v1` and Secret `APP_SECRET=secret-v1`; pod
  served `cr-v1` (explicit env beats `envFrom`)
- staging `APP_SECRET=staged-v2` wrote the Secret and stored only the name:
  `settings = {"pending":{"secrets":{"APP_SECRET":true}}}`, `pending` empty,
  `pending_secrets: ["APP_SECRET"]`; CR and pod still `cr-v1`
- deployment **192** removed the CR copy, the pod served `staged-v2`, and the
  pending marker cleared
- the throwaway app, environment, and image were deleted

Control-plane tests are **151**, total **268**.

## Log drains (loop 380)

Logs only existed in the Kubernetes API, so a self-hosted install could not ship
them anywhere. Applications now take a drain URL; a minute task pulls new lines
per environment (`since_seconds` from a per-environment cursor) and POSTs
`{"application","environment","lines"}`. Drains are pull-based, so the control
plane holds no long-lived tail connections and a restart only delays a batch.

Up to 500 lines per environment per run, a 900-second cap after an outage, and
a 60-second first window. `POST /applications/{app}/log-drain/run` drains one
application on demand. The cursor lives in `environments.settings.logDrainedAt`.

Verified live with a local sink:

- a throwaway app served requests and logged each one
- `POST /log-drain/run` delivered 3 lines in one payload
- a second run delivered 0 (cursor)
- `schedule:run` executed `app::console::tracking::log_drains` (28 ms) and
  delivered the next batch; the run is recorded as `log_drains`/`succeeded`
- the throwaway app, environment, and sink were removed

Control-plane tests are **155**, total **272**.

## Promote spec secrets into the Secret (loop 381)

Apps created with `env.APP_KEY` (and any other sensitive key) kept the value in
the plaintext CR spec. The doctor now warns with `secret_in_spec`, and
`POST /environments/{env}/secrets/promote` (CLI `secrets-promote`, MCP
`promote_environment_secrets`) moves those values into the environment's
Kubernetes Secret and stages `env[KEY] = null` so the next deploy drops the CR
copy.

The doctor's `missing_app_key` check now also accepts an `APP_KEY` that lives in
the Secret, so promotion does not turn into a false blocker.

Verified live on a throwaway app:

- created with `env.APP_KEY=base64:cr-key`; doctor warned `secret_in_spec`
- `secrets-promote` wrote the Secret and staged
  `{"secrets":{"APP_KEY":true},"env":{"APP_KEY":null}}`
- deployment **193** removed the CR copy, the pod still served the key from the
  Secret, and the doctor returned **ok**
- staging reports the warning for its six spec-resident keys (actionable, not
  applied automatically)
- the throwaway app, environment, Secret, and image were deleted

Control-plane tests are **158**, total **275**.

## Organization-wide secrets (loop 382)

App-level secrets existed, but nothing shared across an organization's
environments. Environments now carry `spec.organization`; the operator injects
`org-<slug>-secrets` as the lowest-priority `envFrom` source, then managed
resource secrets, then the environment's own secret (explicit `env` still
wins). That also fixed the old order, where resource secrets overrode the
environment secret, contradicting the documented precedence.

`GET/PUT /organizations/{org}/secrets` and `DELETE .../secrets/{key}` manage the
Secret (values never enter the database); CLI `org-secrets`, `org-secret-set`,
`org-secret-delete`, MCP `list_org_secrets`/`set_org_secret`/`unset_org_secret`
follow.

Verified live with the throwaway echo app:

- `PUT` org secret `ORG_GREETING=hello-org`; a new environment received
  `spec.organization=local` and served `org=hello-org` with nothing defined on
  the environment
- updating the org secret and restarting the deployment served `hello-org-2`
- adding an environment secret with the same key served `env-wins`, confirming
  precedence
- the CRD (`organization` field) was applied to the cluster before the env was
  created; the throwaway app, environment, and org secret were deleted

Control-plane tests are **158**, operator **25**, total **276**, MCP **229
tools**.

## Snapshot leakage fix and config view (loop 383)

The deployment config snapshot (loop 375) was serialized raw in the API and the
compare diff, so a viewer could read `APP_KEY` from a release. `config` is now
`#[serde(skip)]` on the model; the API and the deployment page expose a masked
snapshot (`sensitive_key` values → `••••••••`), and compare diffs mask
`env.<SENSITIVE>` values on both sides. The deployment page also renders the
snapshot.

Verified live:

- a deployment with `APP_KEY=base64:secret` returned
  `{"env":{"APP_ENV":"production","APP_KEY":"••••••••"},...}` from
  `GET /deployments/{id}`
- the raw model no longer serializes `config`
- unit tests cover snapshot masking and diff masking
- the throwaway app, environment, and image were deleted

Control-plane tests are **160**, total **278**.

## Organization secrets in the dashboard (loop 384)

Loop 382 shipped organization secrets through the API/CLI/MCP only. The
organization page now lists the key names, adds a `key`/`value` pair, and
removes keys; values never leave the Secret. The page treats dashboard-password
sessions like admins, the same way audit subscriptions do.

Verified through a logged-in session:

- the page props reported `can_manage_secrets: true`
- adding `UI_TEST` returned 302 and the reloaded page showed
  `"org_secrets":["UI_TEST"]`
- removing it returned the page to `"org_secrets":[]`
- the (empty) `org-local-secrets` Secret was deleted afterwards

Control-plane tests are **160**, total **278**.

## Browsable API reference (loop 385)

The OpenAPI document existed but was only readable from the repo. `/docs` now
renders it from the copy embedded in the control-plane binary: operations
grouped by tag or first path segment, with methods, paths, and summaries, plus
a link to `/docs/openapi.yaml` for generators and clients. No CDN or external
asset is needed, so an air-gapped install still gets the reference.

Embedding adds `serde_yaml` to the control plane; a test asserts the embedded
document parses and exposes more than 200 operations.

Verified live:

- `/docs` → **200**, ~42 KB, sections `applications`, `audit-logs`, ... and the
  cache purge operations
- `/docs/openapi.yaml` → **200**, starts with `openapi: 3.1.0`

Control-plane tests are **162**, total **280**.

## CLI repo defaults (loop 386)

`docs/04` promised a `.stratus` repo config; the CLI required flags for
everything. `stratus deploy`, `logs`, and `env-vars` now accept the environment
from a `.stratus` file searched upwards from the working directory, and
`api_url` in that file replaces the default control-plane URL:

```
env = staging
api_url = http://127.0.0.1:8000
```

Explicit arguments and `STRATUS_*` environment variables still win.

Verified live:

- from a directory with `.stratus`, `STRATUS_TOKEN=… stratus env-vars` listed
  staging without `--api-url` or an environment argument
- from `/tmp` (no config) the same command failed with
  `pass <environment> or set env = <slug> in .stratus`
- CLI tests cover the parser

CLI tests are **3**, total **281**.

## Staged-change badge on the application page (loop 387)

Staged configuration was only visible inside an environment. The application
page now shows `<n> staged` next to each environment whose pending patch is
non-empty, so a stack with changes waiting for a deploy is visible at a glance.

Verified through a logged-in session:

- staging reported `"pending":{"staging":1}` after staging a health change
- `DELETE /environments/staging/pending` returned `"pending":{}` again
- staging was left with no pending changes

Control-plane tests are **162**, total **281**.

## Pull-request comments for previews (loop 388)

Previews were created from GitHub/GitLab webhooks, but the pull request never
learned the URL. When `STRATUS_GITHUB_TOKEN` is set, the GitHub webhook now
comments the preview URL on `opened`, `reopened`, and `ready_for_review`, and
comments "Stratus preview removed." on close. `synchronize` does not comment, so
pushes do not spam the thread. Comment failures are logged and never fail the
webhook. `STRATUS_GITHUB_API` overrides the API base for tests.

Verified against a local API sink:

- a signed `pull_request opened` event returned `preview_created` for
  `pr-77.siren.local` and the sink received
  `POST /repos/flakolefluk/siren/issues/77/comments` with
  `{"body":"Stratus preview: http://pr-77.siren.local:18084"}`
- the `closed` event returned `preview_deleted` and posted
  `{"body":"Stratus preview removed."}`
- the preview CR, environment, and pods were gone afterwards; the temporary
  `STRATUS_GITHUB_*` env vars were removed and the control plane restarted
- control-plane tests stay **162**, total **281**

## TypeScript client and OpenAPI cleanup (loop 389)

`packages/api-client` was a README. Generating the TypeScript client exposed
two invalid parts of the OpenAPI document — duplicate `paths` keys for
`/routes/alerts/states` and `/buckets/{bucket}` — which strict parsers reject
the same way `openapi-typescript` does. Both are merged, and
`src/schema.d.ts` now generates cleanly from the 225-path document.

The package adds a typed `createClient({ baseUrl, token })` wrapper and a
`paths` export, with `npm run generate` / `npm run typecheck`.

Verified:

- `npm run generate` → `schema.d.ts` (327 KB) with no parser errors
- `npm run typecheck` passes
- `/docs` still renders (225 paths) after the spec fix and control-plane
  rebuild
- `make yaml` accepts the document; control-plane tests stay **162**, total
  **281**

## Staged-change details (loop 390)

The staged banner showed only a count. It now lists what is waiting — variable
and secret keys, or the name of each other section:
`1 staged change — applied on the next deploy: healthPeriodSeconds.` The values
stay masked for sensitive keys.

Verified by staging `health_period_seconds=9` on staging, loading the
environment page with a logged-in session (prop present, page 200), then
discarding the change; the TypeScript check and production build pass.

Control-plane tests are **162**, total **281**.

## Organization secrets on existing environments (loop 391)

Organization secrets only applied to environments created after the feature.
The three existing Siren environments (`staging`, `production`, `siren-pr-7`)
were patched with `spec.organization: local`, so they now inherit the same
secret source.

Verified:

- all three CRs report `organization=local`
- staging rolled out (1/1 ready) and still serves **200** on
  `staging.siren.local`
- production and PR 7 stay at 0 replicas (scale to zero), so patching did not
  wake them
- no organization secrets are currently set, so behaviour is unchanged until
  one is added

Totals unchanged: control plane **162**, total **281**.

## README refresh and CLI staged column (loops 392-393)

The README's status section still quoted 109 control-plane tests, 41 gateway
tests, and 216 MCP tools, and its feature list predated staging, drains,
doctor, org secrets, the TypeScript client, and `/docs`. It now reflects
**281 tests**, 229 tools, and those features.

`stratus envs` also gained a `STAGED` column, counted from the environment's
`settings.pending` patch, so the CLI matches the dashboard badge.

Verified:

- staging with a staged change shows `STAGED 1`; after discarding it shows `0`
- CLI tests cover the counter (4 tests)
- totals: control plane **162**, CLI **4**, total **282**

## Preview webhook guide (loop 394)

The preview and PR-comment wiring lived only in the loop log. `docs/11` now
documents the webhook endpoints and authentication, the application/repository
match, every preview environment variable with its default, the event matrix,
and a local-sink verification recipe.

No code changed; totals stay at **282** tests.


## Private registry pull credentials (loop 395)

Environments can now pull an image from a private registry. `PUT
/api/environments/{env}/registry` with `{server, username, password}` writes a
`<env>-registry` Secret of type `kubernetes.io/dockerconfigjson` (the server is
kept on a `stratus.dev/registry-server` annotation) and patches
`spec.imagePullSecrets`. `DELETE` removes both. The operator applies the list to
the app Deployment, canary, scheduler CronJob, and queue workers; the control
plane applies it to deploy, post-deploy, and one-off command Jobs. The
environment page has a **Private registry** section, the CLI has
`registry-set`/`registry-clear`, and MCP has `set_environment_registry`/
`clear_environment_registry`.

Verified live against a throwaway registry with Basic auth:

- `registry:2` + htpasswd on `host.docker.internal:5051` (containerd mirror
  entry added to the kind node, containerd restarted, node Ready).
- Shipped `host.docker.internal:5051/smoke:private` (the 4.4 MB httpd image
  used by earlier smoke deployments) with no credentials. The pod landed in
  `ErrImagePull` with `authorization failed: no basic auth credentials`.
- `stratus registry-set registry-test-env --server host.docker.internal:5051
  --username stratus --password …` → Secret exists with type
  `kubernetes.io/dockerconfigjson`, CR spec
  `imagePullSecrets: ["registry-test-env-registry"]`, Deployment pod template
  carries the secret, and the replacement pod pulled the image and reached
  **1/1 Running**. Audit recorded `environment.registry_credentials_set`.
- `stratus registry-clear` removed the Secret, cleared the spec field, and the
  Deployment rolled; audit recorded `environment.registry_credentials_cleared`.
- The dashboard `/environments/staging` payload carries `"registry":null`, so
  the new section renders for environments without credentials.

Cleanup: environment and application deleted (env 204, app 204), registry
container and images removed, temporary tar/htpasswd files removed. Kind is
back to the six baseline pods.

Tests: control plane **165** (3 new: valid server, spec pull secrets, command
Job mapping), operator **26** (1 new: workloads carry pull secrets). Total
**285**.

## Registry retention (loop 396)

Every build pushes `{registry}/{application}:{commit}`, and images are close to
a gigabyte. `services/registry.rs` now prunes tags through the OCI distribution
API. A tag survives when an environment's configured image uses it or when it
belongs to one of the last `keep` deployments of that application's
environments (default `STRATUS_REGISTRY_RETENTION`, 10). Everything else is
resolved to a digest (`HEAD /v2/<repo>/manifests/<tag>`) and deleted
(`DELETE /v2/<repo>/manifests/<digest>`).

Surfaces: `POST /api/registry/prune` (dry run by default; `dry_run: false`
applies), `stratus registry-prune [--application] [--keep] [--apply]`, MCP
`prune_registry`, and a daily **04:55** `maintenance:prune-registry` scheduled
task recorded under `prune_registry`. The API base is `STRATUS_REGISTRY_URL`
(default `http://$STRATUS_REGISTRY`); `STRATUS_REGISTRY_USERNAME`/`_PASSWORD`
add Basic auth.

Verified live against the dev Zot (`127.0.0.1:5050`):

- Pushed three distinct manifests for `prune-test` (`t1` gateway 124 MB, `t2`
  alpine, `t3` a small custom build) and created application `prune-test` with
  environment `prune-test-env` pinned to `.../prune-test:t1`.
- `stratus registry-prune --application prune-test --keep 0` (dry run):
  `would delete 2 tag(s) … t2, t3`; tags still present.
- `--apply`: `deleted 2 tag(s)`; `GET /v2/prune-test/tags/list` returned
  `["t1"]`; audit recorded `registry.pruned` with `keep: 0` and the deleted
  tags.
- The API dry run afterwards reported `kept: ["t1"], deleted: []`.
  `schedule:list` shows `app::console::tracking::prune_registry` at `55 4 * * *`.
- Cleanup: environment and application deleted (204/204), `t1` manifest
  deleted (202, tags then 404), Docker tags removed.

Tests: control plane **167** (2 new: image-reference parsing, retention
default). Total **287**.

## Staged domain changes (loop 397)

Custom domain add/remove used to patch `spec.hosts` immediately, bypassing the
staged-configuration model. Both now write `pending.hosts` (the complete
desired list) into `environments.settings`; the next deployment applies it in
the same patch as the image and staged variables, then clears the entry. The
domain row (and certificate work) still happens immediately; only routing waits
for the deploy. The dashboard lists "domains" among staged changes and shows a
hint in the Domains section. Pending props now carry every section (the mask
helper used to drop everything except `env`, which also hid staged secret
names from the badge).

Verified live with application `stage-dom` and environment `stage-dom-env`
(`smoke:local`, port 8080):

- Added `staged.example.test`: `spec.hosts` stayed `["stage-dom.local"]`,
  `settings.pending` was
  `{"hosts":["stage-dom.local","staged.example.test"]}`.
- `stratus deploy stage-dom-env --image smoke:local` → deployment **196
  succeeded**; `spec.hosts` became both hosts; `pending` cleared. (Deployment
  195 failed health checks first because the image was mistyped as
  `smoke:linux`; the hosts patch had still applied, which is correct — the
  patch commits with the deploy attempt.)
- Removing `staged.example.test` staged `["stage-dom.local"]`, left the CR
  host in place, and deployment **197** applied the removal.
- Dashboard `/environments/stage-dom-env` props showed
  `"pending":{"hosts":[…,"staged3.example.test"]}` and the Domains list.
- Cleanup: environment and application deleted (204/204); no pods, CRs, or
  domain rows remained.

Tests: control plane **168** (the pending-mask test now asserts nested sections
and host passthrough; a staged-hosts unit test covers the override). Total
**288**.

## External databases (loop 398)

`POST /applications/{app}/databases` now accepts `external: true` plus a `url`.
The control plane writes the URL to the `<name>-env` Secret as `DATABASE_URL`
and creates a `Database` CR with `external: true`, `externalHost`, and
`externalPort`; the operator creates no Deployment, Service, PVC, or backup
CronJob for it and reports `ready` with the external host/port. Environments
inject it exactly like a managed database (`--resources`/link), so applications
need no changes. Deleting the CR removes the platform's Secret and leaves the
external server untouched. Invalid schemes/incomplete URLs return **422**.
The resources page has an "Attach existing database" form and shows
`external postgres · host:port`; the CLI `database-create --external --url` and
MCP `create_database` gained `external`/`url`.

Verified live with application `ext-db`:

- `POST …/databases {"name":"ext-bad","external":true,"url":"redis://cache:6379"}`
  → **422** `url scheme must be postgres, postgresql, or mysql`.
- `ext-shared` with `postgres://postgres:postgres@stratus-postgres:5432/stratus`
  → **200**; CR spec carried `external: true`, `externalHost: stratus-postgres`,
  `externalPort: 5432`; status `{ready: true, host: stratus-postgres,
  port: 5432}`; no Deployment/PVC/Service named `ext-shared` existed;
  `ext-shared-env` held the URL.
- Environment `ext-db-env` with `resources: ["ext-shared"]` deployed
  `smoke:local`; `stratus env-run … --command 'sh -c "echo URL=$DATABASE_URL"'`
  succeeded and its logs printed
  `URL=postgres://postgres:postgres@stratus-postgres:5432/stratus`.
- Resources page props showed `"external":true` and
  `"externalHost":"stratus-postgres"`.
- Cleanup: deleting the database (204) removed `ext-shared-env`; environment
  and application deleted; command Job deleted; no CRs, Jobs, or pods remain.

Tests: control plane **172** (4 new: managed needs no URL, postgres/mysql
parsing with default port, unsupported/incomplete URLs, IPv6 host splitting).
Total **292**.

## Bundled object storage (loop 399)

The chart can now ship S3-compatible object storage for installs with no
external bucket provider. `objectStorage.enabled` adds a SeaweedFS StatefulSet
server (PVC, S3 gateway on 8333, credentials in a ConfigMap) and sets
`STRATUS_S3_ENDPOINT` on the control plane to
`http://stratus-object-storage.<namespace>.svc.cluster.local:8333`. Bucket
attachment no longer requires an endpoint when that variable is set; a request
endpoint still wins, and a missing endpoint without a default returns **422**
with a pointer to `STRATUS_S3_ENDPOINT`.

MinIO was the first choice, but its images are no longer pullable anonymously
from Docker Hub or quay.io (401), so the bundled store is SeaweedFS.

Verified live on kind (SeaweedFS applied directly, Helm is not installed):

- `POST /applications/object-test/buckets` with no `endpoint` → **200**, stored
  endpoint `http://stratus-object-storage:8333` (the platform default).
  (Uploads from the Mac-hosted control plane cannot resolve that cluster DNS,
  so the working round-trip used a port-forward.)
- Bucket with `endpoint: http://127.0.0.1:8333` and the bundled credentials:
  `PUT …/objects` uploaded `hello.txt` (26 bytes); `GET …/objects` listed it;
  `GET …/objects/download?key=hello.txt` returned `hello from bundled storage`.
- Cleanup: bucket and application deleted (204/204), SeaweedFS
  ConfigMap/PVC/Deployment/Service deleted, port-forward stopped, and
  `STRATUS_S3_ENDPOINT` removed from the dev control-plane environment.

Tests: control plane **173** (1 new: request endpoint wins, blank falls back).
Total **293**.

## Preview comments edit in place (loop 400)

Previews stored no comment identity, so every `opened` posted a new comment and
`synchronize` posted none. `previews.github_comment_id` (migration
`2027_01_26`) now records the comment Stratus created. The first push posts it;
`opened`/`reopened`/`ready_for_review`/`synchronize` edit that comment with the
current URL, and `closed` edits it to "Stratus preview removed." before deleting
the preview. A failed edit falls back to posting a fresh comment and storing
its id.

Verified live with a local HTTP sink (`STRATUS_GITHUB_API`), token
`STRATUS_GITHUB_TOKEN=test-token`, and a signed webhook for `acme/preview-demo`
PR 77:

- `opened` → preview `pr-77.siren.local` created; sink got
  `POST /repos/acme/preview-demo/issues/77/comments`; the row stored
  `github_comment_id = 4242`.
- `synchronize` → sink got
  `PATCH /repos/acme/preview-demo/issues/comments/4242` with the same URL; no
  second POST.
- `closed` → sink got
  `PATCH …/comments/4242 {"body":"Stratus preview removed."}` and the preview
  row was deleted.
- Cleanup: application deleted, no `pr-77` environment or pod remained, sink
  stopped, and the temporary token/API env removed from the control plane.

Migration note: `app.rs` was touched before building so `migrations!` picked up
the new file; `migrate --force` ran one migration. Tests stay at **293**
(no new unit test; the behavior is an external HTTP contract covered live).

## Capture the app's schedule and verify a scheduler run (loop 401)

The platform runs the app's scheduler but had no way to show what the app
actually schedules. `POST /environments/{env}/schedule` (dashboard: **List
scheduled tasks**) runs `<binary> schedule:list` as a one-off command Job and
returns its name; the log is available through the existing command log page.
The binary is the environment's first `schedulerCommand` entry when set,
otherwise `/usr/local/bin/{application}` (where the generated image installs
it). API route and page added; no new table.

Verified live:

- On Siren staging, `POST /api/environments/staging/schedule` queued
  `/usr/local/bin/siren schedule:list`; the Job succeeded and its log read
  `Task Schedule Next run (UTC)` / `inspire 0 * * * * 2026-12-09 03:00:00`,
  so the platform read the real app's schedule. Command Job deleted afterwards.
- Wake-on-schedule: throwaway application `sched-test` with environment
  `sched-test-env` (`smoke:local`, `scheduler: true`, scheduler command
  `sh -c "echo scheduled"`, sleep 0) produced
  `CronJob sched-test-env-scheduler` at `* * * * *` with `suspend: false`; a
  Job completed (`1/1 Complete`) within a minute without the web Deployment
  running.
- Cleanup: environment and application deleted, CronJob and Jobs removed; the
  cluster is back to its baseline pods.

Tests: control plane **175** (2 new: configured scheduler binary and runtime
fallback). Total **295**.

## OpenTelemetry traces from the control plane (loop 402)

The control plane now builds with Laravel Rust's `opentelemetry` feature, so
setting `OTEL_EXPORTER_OTLP_ENDPOINT` exports every request span over OTLP/HTTP
(`/v1/traces`). The chart exposes it under `observability`
(`otlpEndpoint`, `serviceName`, `sampler`, `sampleRatio`); an empty endpoint
leaves tracing off. The framework appends the traces path and reads the
standard `OTEL_*` variables, so no application code changed.

Verified live with an OpenTelemetry collector (`otelcol-contrib`) on
`127.0.0.1:4318` using the `debug` exporter:

- Control plane restarted with `OTEL_EXPORTER_OTLP_ENDPOINT=http://127.0.0.1:4318`,
  `OTEL_SERVICE_NAME=stratus`, `OTEL_TRACES_SAMPLER=always_on`.
- `GET /api/health` produced a span whose resource carried
  `service.name: Str(stratus)`, `telemetry.sdk.language: Str(rust)` and
  attributes `http.request.method: GET`, `http.route: /api/health`,
  `http.response.status_code: 200`.
- Cleanup: collector container and image removed, the `OTEL_*` variables
  removed from the dev control-plane environment, and the control plane
  restarted without them.

Tests stay at **295**; fmt/clippy are clean with the new feature.

## Staged deploy commands apply to the deploying release (loop 403)

Staged configuration treats `deployCommand` and `postDeployCommand` like
variables: the change is held for the next release. But `run_commands` read the
command only from the applied CR spec, which the rollout patch updates *after*
the pre-rollout command runs. A staged deploy command therefore applied one
release late (and in the common case the new image failed the old command).
`staged_or_applied` now lets a staged string win, a staged null clear it, and an
absent key fall back to the spec, for both deploy and post-deploy commands.

Found and verified while testing git builds: deployments 200/201 failed with
`/usr/local/bin/git-test: not found` (the old default `… migrate --force`);
after the fix, deployment 202 ran the staged `true` and moved on to the
rollout. The unit test covers string, null, and absent staging states.

Tests: control plane **176** (1 new). Total **296**.

## Git-source build investigation (not shipped)

Attempted to build straight from `application.repository` with BuildKit's git
context (`--opt context=<url>#<ref>`), so the clone happens inside BuildKit and
never on the control plane. Findings:

- BuildKit loads the repo, resolves the commit, and builds; the registry push
  and base-image pull work once the daemon marks `host.docker.internal:5050`
  insecure.
- **The frontend ignores the separate Dockerfile input whenever the context is
  a git URL** (with or without a `#ref`, and regardless of argument order). It
  always reads `Dockerfile` from the repository, which discards Stratus's
  generated Dockerfile and the `/usr/local/bin/{binary}` contract.
- A marker test confirmed it: local and git-context builds both produced the
  repository's `LABEL`, never the local Dockerfile's.

So git builds need an in-cluster build Job (git clone + `buildctl build` with a
local context and the generated Dockerfile mounted from a ConfigMap), not a
BuildKit git context. The source abstraction, `BuildSource::Git` args, and the
`repository`-based selection were reverted to keep the tree honest; the
staged-command fix above was kept.

## Command Jobs are removed with their environment (loop 404)

Command Jobs were labeled with their environment but were never cleaned up:
deleting an environment (or an application through the cascade) left its
one-off command Jobs, and the API's default delete orphaned their pods, so
completed pods lingered for the Job TTL. `CommandTarget::delete_for` now lists
and deletes every Job labeled `stratus.dev/command=<slug>`, and both jobs and
the single-command delete use **foreground** propagation so the pods go too.
Environment deletion and `delete_cascade` call it.

Verified live with throwaway environments:

- `cleanup-two-env`: ran `echo cleanup-two` → 1 Job + 1 pod; deleting the
  environment returned 204 and left **0** Jobs and **0** command pods.
- The same command on an application (`cleanup-app-env`) removed both when the
  application was deleted; the earlier orphaning behaviour (pods surviving Job
  deletion) was reproduced before the foreground change.
- Cleanup: all test applications deleted, no `cleanup*` pods or Jobs remain.

Tests stay at **296** (the behavior needs a cluster; the code path is covered
live).

## Error tracking with Sentry (loop 405)

The control plane initialises a Sentry client when `SENTRY_DSN` is set and adds
the `sentry-tracing` layer, so panics and error-level `tracing` events become
Sentry events. `diagnostics:error` emits one of each and flushes, giving
operators a wiring check without a deliberate outage. The chart exposes
`observability.sentryDsn` (empty disables it) and passes it as `SENTRY_DSN`.

Verified live with a local envelope sink on `127.0.0.1:8090` and
`SENTRY_DSN=http://public@127.0.0.1:8090/1`:

- `stratus-control-plane diagnostics:error` logged
  `stratus diagnostics error check="diagnostics"` and printed
  `sent a diagnostics error`.
- The sink received **2** `POST /api/1/envelope/` requests: one event for the
  tracing error (`message: "stratus diagnostics error"`, logger
  `app::console::maintenance`, tracing fields) and one for the captured message.
- The sink and DSN were removed; the dev control plane runs without Sentry.

Tests stay at **296**; fmt/clippy are clean with the new dependency.

## Community files (loop 406)

Added `CONTRIBUTING.md` (setup, checks, loop discipline, test expectations,
PR rules), `SECURITY.md` (private reporting, threat model, operator hardening),
and `CODE_OF_CONDUCT.md` (Contributor Covenant 2.1), and linked them from the
README. Docs only; tests stay at **296**.

## Git-source builds in an in-cluster Job (loop 407)

Deployments now build from an application's repository instead of requiring the
source tree on the control-plane host. `STRATUS_BUILD_IN_CLUSTER` selects the
mode: `true` (require a repository), `auto` (default; use a Job when the
repository is `owner/name` or a URL), and `false` (legacy mounted source plus
`STRATUS_BUILDKIT_ADDR`). The chart sets `build.inCluster` and the builder image.

The Job clones the environment's branch in an init container, mounts the
generated Dockerfile from a ConfigMap, starts an ephemeral rootless BuildKit
daemon in the build container through `buildctl-daemonless.sh` (image
`moby/buildkit:rootless`, privileged, uid 1000), and pushes with
`--local context=/src --local dockerfile=/dockerfile`. A buildkitd ConfigMap
enables HTTP for the registry host. The control plane polls the Job, reads the
`build` and `clone` logs, takes the digest from the pretty-printed metadata
appended to the logs, then deletes the Job, both ConfigMaps, and the short-lived
git Secret with foreground propagation. `STRATUS_GIT_TOKEN` feeds private HTTPS
clones, `STRATUS_BUILD_IMAGE` overrides the builder, and
`STRATUS_BUILD_TIMEOUT_SECS` bounds a build (default 1800).

Verified live against a tiny git-served Rust HTTP app
(`git://host.docker.internal:9418/buildtest.git`):

- Deployment **203** succeeded: the Job cloned `main`, built the generated
  Dockerfile, pushed `host.docker.internal:5050/gitbuild:manual-203`, rolled
  out, and `gitbuild.siren.local` returned `ok from git build`.
- Deployment **204** recorded `digest sha256:a403…e8b` and a non-null
  `finished_at`; Job, ConfigMaps, and Secret were gone afterwards.
- A missing repository failed the deploy with status `build_failed` and the
  clone log (`fatal: remote error: access denied or repository not exported`),
  with no leftover Job or resources.
- `auto` mode built deployment **206** from git while Siren kept its
  local-source path. The app, its CRs, and the 203/204/206 Zot tags were
  removed afterwards.

Tests are **302** (control plane 182, +6 for the Job manifest, naming, clone
URLs, mode selection, and digest parsing); fmt/clippy are clean. The full Siren
git build is still disk-gated: a cold Rust build needs roughly 12 GB of free
space, and this machine's Docker VM carries ~11 GB.

## Snapshot encryption at rest (loop 408)

Deployment config snapshots stored in Postgres are now sealed with AES-256-GCM
using `STRATUS_SECRET_KEY` (falling back to `APP_KEY` when no dedicated key is
set). New rows carry an `enc:v1:` prefix. Plaintext snapshots written before
this change still load, and decryption tries the current key,
`STRATUS_SECRET_KEY_PREVIOUS` / `APP_PREVIOUS_KEYS`, then `APP_KEY`, so enabling
or rotating the key does not strand old releases. The API and dashboard still
mask sensitive values after decryption.

Verified live on a throwaway `snapcheck` environment running `smoke:local`:

- Deployments **207** and **208** stored `enc:v1:…` in `deployments.config`;
  `psql` showed no plaintext and lengths of 151/247 bytes.
- `GET /api/deployments/208` returned the decrypted snapshot with `APP_KEY`
  masked and `APP_ENV` visible.
- `GET /api/deployments/compare?from=207&to=208` reported the added variables
  while masking both values of `APP_KEY`.
- Rolling back to release **207** created deployment **209** and read the
  sealed snapshot without error.
- The 63 older deployments with no snapshot stay readable, and the plaintext
  pass-through is unit-tested.
- The throwaway app, environment, and pods were deleted.

Tests are **307** (control plane 187, five of them for the snapshot module);
fmt/clippy are clean.

## Retained environment logs (loop 409)

Live logs vanish with the pod, so an hourly task now copies each environment's
current container logs into `log_archives` chunks in Postgres. Capture is
incremental: the next run asks Kubernetes for logs since the newest chunk, and
each chunk is capped (default 512 KB, newest bytes kept) so a noisy app cannot
blow up the database. A daily prune removes chunks older than
`STRATUS_LOG_RETENTION_DAYS` (default 7; `0` disables both). The API, CLI, and
MCP expose capture, list, read, and per-environment prune.

Verified live on staging:

- `POST /api/environments/staging/logs/archive` captured one `app` chunk
  (63 bytes: the Siren startup line); list returned the chunk metadata and the
  show endpoint returned its content.
- A second capture skipped the pod (`skipped: 1`) because no new lines appeared
  since the first chunk, proving the incremental window.
- Aging the row 30 days and `DELETE …?older_than_days=7` deleted exactly one
  chunk; the list was then empty.
- `stratus-control-plane logs:archive`, `logs:prune`, and `schedule:list`
  showed `archive_logs` hourly at :15 and `prune_log_archives` daily at 03:55.
- The CLI (`logs-archive`, `logs-archives`, `logs-archive-show`,
  `logs-archive-prune`) and the MCP tools (`archive_logs`,
  `list_log_archives`, `get_log_archive`, `prune_log_archives`) returned the
  same data.
- Test chunks were deleted afterwards; pods/Jobs returned to baseline.

Tests are **310** (control plane 190, including truncation tests); MCP exposes
**236 tools**; fmt/clippy are clean.

## Commit-pinned git builds (loop 410)

The git build Job now resolves the cloned commit and the control plane records
it on the deployment, so `commit_sha` is the actual source revision instead of
the literal `HEAD`. The build step prints `stratus-commit: <sha>` after
`git rev-parse HEAD`; the backend reads it from the Job logs and
`set_build` stores it with the image and digest. Prebuilt and local BuildKit
deployments keep the old value.

The first attempt logged nothing: the emptyDir is root-owned while the job runs
as uid 1000, so git refused with "detected dubious ownership". The build step
now uses `git -c safe.directory=/src -C /src rev-parse HEAD`.

Verified with the throwaway `commitcheck` app served over the local git daemon:

- Deployment **211** succeeded with
  `commit_sha: ad74f58d1daf540db845f69daa83703877524521`, matching the
  repository HEAD; the build log contained the same `stratus-commit:` line.
- `commitcheck.siren.local` returned `ok from commit check`; the app, pods, and
  `manual-210`/`manual-211` tags were removed afterwards.

Tests are **311** (control plane 191, including the log parser); fmt/clippy are
clean.

## Commit-pinned deploy hooks (loop 411)

Deploy requests and the public deploy hook accept an optional 7-40 character hex
`commit`. Git-source builds check out that commit before building; prebuilt
images ignore it. The deployment row starts with the requested SHA and the
build records the resolved commit, so a hook can reproduce an exact revision
even when the branch has moved on. Invalid SHAs are rejected with 422 on both
the authenticated API and the hook. The CLI (`stratus deploy --commit`) and MCP
(`deploy` with `commit`) expose the same field; the OpenAPI schema documents it.

Verified with a two-commit throwaway app (`version one` → `version two`, HEAD
at two):

- The hook built commit `d4b3e30` (version one); deployment **212** recorded
  that SHA and `pincheck.siren.local` returned `version one` while the branch
  HEAD was `7dd5da4`.
- A normal deploy built the branch head; deployment **213** recorded
  `7dd5da4` and the app returned `version two`.
- `HEAD` and `not-a-sha` were rejected with 422 by both the API and the hook.
- The app, pods, and `manual-212`/`manual-213` tags were removed afterwards.

Tests are **312** (control plane 192); fmt/clippy are clean.

## Dashboard archive panel (loop 412)

The environment logs page now shows the retained archive, not just live logs:
metadata for the latest chunks (captured time, container, source, bytes), a
plain-text view per chunk, the retention window, and a `Capture now` form. The
page props come from `log_archive::list`; the capture and content routes are
web routes with environment access checks and CSRF.

Verified with a dashboard session on staging:

- `GET /environments/staging/logs` rendered `retention_days: 7` and the
  captured chunk (`app`, 63 bytes).
- Submitting the form (`POST /environments/staging/logs/archive`) redirected
  back to the logs page.
- `GET /environments/staging/logs/archive/4` returned the Siren startup line as
  `text/plain; charset=utf-8`.
- `npm run types:check` and `npm run build` passed; the page served the new
  asset hash.

Tests stay at **312** (control plane 192); fmt/clippy are clean.

## Retained log search (loop 413)

The archive is now searchable: `GET /api/environments/{env}/logs/archive/search?q=`
does a case-insensitive `ILIKE` over chunk contents, returns matching chunks
newest-first, and adds the first matching line as a snippet plus a match count.
Wildcards are escaped, results are capped at 50, and the dashboard logs page has
a search form (`?archive_q=`) that renders the same hits. CLI
(`logs-archive-search`) and MCP (`search_log_archives`) expose it.

Verified on staging:

- Captured one chunk, then searched `Server`: one hit with the startup line as
  the snippet and `matches: 1`; `zzzz` returned an empty list.
- CLI and MCP returned the same JSON; the dashboard page rendered `archive_q`
  and the hit from the same session.
- Test chunks were deleted afterwards.

Tests are **314** (control plane 194, two for snippets/wildcard escaping);
fmt/clippy are clean. The release build ran through
`scripts/build-watchdog.py` in 3 m 13 s with no hang.

## Sealed environment variables in the CR (loop 414)

Sensitive environment values no longer sit in plaintext in the `Environment`
CR. The control plane seals them with AES-256-GCM (`enc:v1:`, shared
`crates/secrets`) on both the create path (`EnvironmentTarget::apply`) and
staged rollouts (`roll_out`), and opens them when it reads the spec for the
variables API, deploy commands, and command Jobs. The operator opens them before
building Deployments, scheduler CronJobs, queue workers, Reverb, and previews.
The chart generates and preserves `STRATUS_SECRET_KEY` and passes it to both the
control plane and operator through `stratus-secrets`; `APP_KEY` remains the
fallback. Database settings are still plaintext; this protects CR readers, not
the Postgres copy.

Verified with a throwaway `sealcheck` git app:

- Creating the environment with `API_SECRET=supersecret` and
  `APP_ENV=production` produced `API_SECRET: enc:v1:…` and a plaintext
  `APP_ENV` in the CR.
- The pod saw `API_SECRET=supersecret` and `APP_ENV=production`; the variables
  API revealed `supersecret` with `reveal=1` and masked it by default.
- A second deploy staged `OTHER_TOKEN=second`; the CR stored `enc:v1:…` and the
  pod received `second`.
- The app, pod, image tag, and git daemon were removed; staging and production
  returned 200 afterwards.

Tests are **319** (shared crate 5); fmt/clippy are clean.

## Retained log export (loop 415)

`GET /api/environments/{env}/logs/archive/export` streams retained chunks as
newline-delimited JSON (newest first, same limit cap), with
`application/x-ndjson` and an attachment filename; the logs page has a
`download NDJSON` link, and CLI (`logs-archive-export`) / MCP
(`export_log_archives`) print the same body.

Verified on staging: the API returned one line for the captured startup chunk
with the expected headers, and CLI/MCP produced the identical line. Test chunks
were deleted afterwards.

Tests stay at **319**; MCP exposes **238 tools**; fmt/clippy are clean.

## Commit field on the dashboard deploy form (loop 416)

The environment page's deploy form now accepts an optional 7-40 character hex
commit alongside the prebuilt image. It posts to the existing web deploy route,
which already validates `DeployRequest.commit` and passes it to the git build
Job. `npm run types:check` and `npm run build` pass; the API/CLI/MCP behavior was
verified in loop 411.

## Sealed environment settings in Postgres (loop 417)

Staged configuration lives in `environments.settings` under `pending`. The
stored copy now seals sensitive `env` values with the same AES-256-GCM key as
the CR (`enc:v1:`), while non-sensitive values stay readable. Reads go through
`secrets_at_rest::open_pending`/`open_env`:
`effective_env`, `pending_env`, the dashboard `pending` props, the variables
API, and `GET /api/environments/{env}/pending` (which now masks sensitive
values instead of returning them raw).

Verified on a throwaway `sealcheck` environment under the `siren` app:

- `PATCH /api/environments/sealcheck` with `DB_PASSWORD` and `PUBLIC_NOTE`
  stored `DB_PASSWORD: enc:v1:…` and `PUBLIC_NOTE: visible` in
  `environments.settings`.
- `GET …/pending` returned `••••••••` for the password; `GET …/variables`
  masked it and `?reveal=true` returned `loop417pass`.
- Deploying the existing `siren:manual-180` image applied the sealed value to
  the CR (`DB_PASSWORD: enc:v1:…`), the operator opened it for the pod
  (`printenv DB_PASSWORD` printed `loop417pass`), and the deployment cleared the
  pending patch.
- Deleting the environment removed its CR, pod, and rows.

CI now also runs `cargo fmt --check` for the control plane, operator, CLI, MCP,
and gateway; a loop-415 formatting drift was fixed.

Tests: **322** (control plane 196); fmt/clippy are clean.

## Secret rotation and reseal pass (loop 418)

`maintenance:reseal-secrets [--dry-run]` re-seals three surfaces with the
current key: staged `pending.env` in Postgres, sensitive `env` values in every
`Environment` CR (including Reverb/preview CRs), and deployment config
snapshots. Plaintext sensitive values are sealed, values sealed with
`STRATUS_SECRET_KEY_PREVIOUS` move to the current key, and values already on the
current key are untouched, so the pass is idempotent. Unopenable values are
reported rather than dropped. Because the operator decrypts to the same
plaintext, re-sealing does not change pod templates or roll out workloads.

Verified live:

- The first dry run found 12 plaintext sensitive CR values (staging,
  production, PR 7). Applying sealed them; `APP_KEY` became `enc:v1:…` and the
  staging pod still saw the original `base64:qODy…` value.
- A staging deploy (deployment 218) captured a sealed config snapshot.
- Rotated to a new `STRATUS_SECRET_KEY` with the old key in
  `STRATUS_SECRET_KEY_PREVIOUS`, restarted the control plane and operator, and
  confirmed reads still worked. The dry run then reported 12 CR values and 1
  snapshot; applying moved them to the new key, and a second dry run reported
  0.
- Dropped the previous key, restarted both processes with only the new key,
  and verified API reveal, masked deployment config, staging/production **200**,
  and `ws.siren.local` **OK**.

The dev key now lives only in `/tmp/start-cp.sh`; the operator screen uses the
same value.

Tests: **324** (control plane 197, shared secrets 6); fmt/clippy are clean.

## Per-application preview database policy (loop 419)

Applications now carry `preview_database_branch` (default `false`). When true,
`create_preview` branches the base environment's database for every new preview
unless the request sets `database_branch` explicitly; the GitHub/GitLab webhook
path uses the application setting instead of only the
`STRATUS_PREVIEW_DATABASE_BRANCH` env flag (which remains a fallback). The
dashboard application settings form exposes it as "Preview databases", and the
API/CLI/MCP update path accepts it.

Verified with the `siren` app against staging:

- Enabled the flag and created PR 999: a branch Job copied `siren` into
  `siren_pr_999`, the derived environment got
  `DATABASE_URL=…/siren_pr_999`, and its pod reached 1/1.
- Disabled the flag and created PR 998: the derived environment inherited
  `DATABASE_URL=…/siren` and no branch Job ran.
- Deleting both previews dropped `siren_pr_999` and removed the derived
  environments; the completed branch/drop Jobs were deleted.

The check also exposed a latent bug: the operator's derived preview
`Environment` serialized `Option` fields as explicit `null`, which the CRD
rejects, so any *new* preview failed to reconcile. `EnvironmentSpec` now skips
`None` fields when serializing. PR 7 (created before the stricter schema) had
hidden this.

Tests stay at **324**; fmt/clippy are clean.

## Long-term log archive sink (loop 420)

`logs:sink [--bucket NAME] [--prefix P] [--dry-run]` copies the retained log
chunks from the last `STRATUS_LOG_SINK_WINDOW_HOURS` (default 26) to an
S3-compatible bucket, one NDJSON object per chunk at
`{prefix}{environment}/{date}/{chunk}.ndjson`. The key is deterministic, so the
overlapping hourly window overwrites instead of duplicating, and a missed run
catches up while the database still holds the chunk. The sink is disabled unless
`STRATUS_LOG_SINK_BUCKET` (or `--bucket`) names a bucket resource; the scheduled
task runs at :50 past each hour. Object bodies match the export endpoint
(`captured_at`, `source`, `container`, `content`).

Verified with a throwaway bucket resource pointing at a local recording HTTP
server (path-style):

- `logs:archive` captured one staging chunk, the dry run reported 1 object and
  177 bytes, and the apply PUT
  `/logs/logs/staging/2026-12-10/8-app.ndjson` with the expected NDJSON line.
- A second run PUT the same key, leaving exactly one file.
- Without `--bucket`/`STRATUS_LOG_SINK_BUCKET` the command reports
  `enabled: false`. The bucket resource, Secret, server, files, and test chunk
  were removed afterwards.

Tests: **327** (control plane 200); fmt/clippy are clean.

## GitHub connect and repository picker (loop 421)

Organizations can store a GitHub token (sealed at rest, never serialized) from
the dashboard or API. `GET/PUT/DELETE /api/organizations/{org}/github` reports
status, validates the token against `GET /user`, and disconnects;
`GET …/github/repositories` lists pushable repositories and
`GET …/github/branches?repository=owner/name` lists branches. The application
settings page shows a repository picker backed by the connection and sets the
repository plus its default branch. In-cluster build Jobs use the organization
token for the clone (the global `STRATUS_GIT_TOKEN` remains the fallback), so
private repositories build. `STRATUS_GITHUB_API_URL` overrides the API base for
GitHub Enterprise and tests.

Verified against a local GitHub API stub:

- A bad token returned **422**; a good token connected as `octocat`, and the
  database stored `github_token` as `enc:v1:…` with `github_login=octocat`.
- Status, repositories, and branches returned the stub data; the organization
  page showed "Connected as @octocat" and the application page embedded the
  repository list.
- The application picker set `repository=acme/app` and `branch=main` (fetched
  default). A throwaway `ghcheck` deploy created a build Job that attempted an
  authenticated clone with the stored token (real GitHub rejected the test
  token), proving the token wiring; the app, environment, pod, and Job were
  removed.
- Disconnecting cleared both columns; the API base returned to the public
  default and staging/production/`ws` stayed **200/200/OK**.

Tests: **328** (control plane 201); fmt/clippy are clean.

## GitHub connection in the CLI and MCP (loop 422)

The CLI gained `github-status`, `github-connect --token`, `github-disconnect`,
`github-repos`, and `github-branches --repository owner/name`; the MCP server
exposes the same five as `get_github_connection`, `connect_github`,
`disconnect_github`, `list_github_repositories`, and `list_github_branches`.
MCP now has **243 tools**.

Verified against the local GitHub stub: the CLI connected as `@octocat`,
printed `acme/app (private)`, listed `main`/`dev`, and the MCP repository tool
returned the same JSON; MCP `disconnect_github` cleared the token. The API base
override and stub were removed afterwards, and staging/production/`ws` stayed
200/200/OK.

## Repository framework detection (loop 423)

`GET /api/organizations/{org}/github/detection?repository=owner/name` reads the
repository root and maps it to a runtime: `Cargo.toml` → `laravel-rust`
(supported), `composer.json` → `php`, `go.mod` → `go`, `Gemfile` → `ruby`,
`pyproject.toml`/`requirements.txt` → `python`, `package.json` → `node`, else
`unknown`. It also reports whether a `Dockerfile` exists. Picking a repository
from the application page runs the same detection and stores the framework when
one is found. CLI `github-detect` and MCP `detect_github_repository` expose it.

Verified against the GitHub stub: the API returned
`laravel-rust`/`supported`/`dockerfile: true`, CLI printed
`acme/app: laravel-rust (supported)`, MCP returned the same JSON, and a
throwaway `detectcheck` app picked `acme/app` and recorded
`framework=laravel-rust`. The app and connection were removed afterwards.

Tests: **329** (control plane 202); MCP **244 tools**; fmt/clippy are clean.

## Laravel Forge site import (loop 424)

`POST /api/organizations/{org}/importers/forge/preview` lists a Forge server's
sites with repository, branch, project type, and env key count;
`POST …/importers/forge/import` imports one site as an application plus a paused
`<slug>-production` environment. The importer parses the site `.env` (comments,
quotes, empty values), seals credential-like values before writing the
`Environment` CR, and routes through the existing manifest import so the app is
created transactionally with rollback. The Forge token is used for that request
only and never stored. CLI `forge-preview`/`forge-import` and MCP
`preview_forge_import`/`import_forge_site` expose the same flow;
`STRATUS_FORGE_API_URL` overrides the API base.

Verified against a local Forge stub:

- Preview returned site 7 (`Acme`, `acme/app`, `main`, 3 env keys); a bad token
  returned **502** with the Forge error.
- Import created app `acme` and environment `acme-production` with
  `paused=true`, `replicas=0`, `APP_ENV=production`, and
  `DB_PASSWORD: enc:v1:…` in the CR.
- CLI and MCP preview returned the same site; MCP now exposes **246 tools**.
- The app and environment were deleted, the stub and API override removed, and
  staging/production/`ws` stayed 200/200/OK.

Tests: **332** (control plane 205); fmt/clippy are clean.

## Heroku app import (loop 425)

`POST /api/organizations/{org}/importers/heroku/preview` lists apps the token
can see with region, stack, web URL, and config var count;
`POST …/importers/heroku/import` imports one (by id or name) as an application
with a paused `production` environment. Config vars are sealed before the CR
write. Heroku does not expose the source repository, so the imported app has no
repository and is paused until an operator picks one; the token is not stored.
CLI `heroku-preview`/`heroku-import` and MCP `preview_heroku_import`/
`import_heroku_app` expose it.

Verified against a local Heroku stub:

- Preview returned `abc` (`Acme API`, env 3); a bad token returned **502** with
  the Heroku error.
- Import by id created `acme-api` with no repository and
  `acme-api-production` paused (0 replicas) with `APP_ENV=production`,
  `PORT=5000`, and `DB_PASSWORD: enc:v1:…`.
- CLI and MCP preview returned the same app; MCP now exposes **248 tools**.
- The app was deleted, the stub/override removed, and staging/production/`ws`
  stayed 200/200/OK.

Tests: **333** (control plane 206); fmt/clippy are clean.

## Shared BuildKit cache for build Jobs (loop 426)

`build.cache.enabled` (chart) creates a `stratus-build-cache` PVC and sets
`STRATUS_BUILD_CACHE_PVC`; build Jobs mount it at `/cache` and start BuildKit
with `--root /cache/buildkit`. The cache is shared by every build Job in the
namespace, so dependency layers and the cargo target directory survive between
deployments.

Verified with a throwaway `cachecheck` repo served over `git daemon`:

- The first in-cluster build ran cold, the Job mounted the PVC, and the claim
  bound; a debug pod then showed **1.5 GB** in `/cache/buildkit`.
- A second deploy printed `#6 CACHED` and compiled in **0.08 s** using the
  mounted cache.
- The app, environment, Jobs, inspect pod, PVC, git daemon, and override were
  removed; staging/production/`ws` stayed 200/200/OK.

CI now renders the chart with `helm template` in addition to YAML parsing.

Tests: **334** (control plane 207); fmt/clippy are clean.

## Laravel Cloud application import (loop 427)

`POST /api/organizations/{org}/importers/laravel-cloud/preview` lists
applications in the token's Laravel Cloud organization with repository,
framework, and environment count; `…/import` imports one (by id or slug) with
all of its environments, branch names, and variables. The JSON:API responses
(`environment_variables`, `relationships.branch`, `included` branches) are
mapped to the Stratus manifest; variables are sealed and every environment
comes in paused. The token is used for that request only.

Verified against a local JSON:API stub:

- Preview returned `app1` (`Acme Cloud`, `acme/cloud`, `laravel`, 1 env).
- Import created `acme-cloud` and `acme-cloud-production` paused (0 replicas)
  with `APP_ENV=production` and `DB_PASSWORD: enc:v1:…`.
- CLI `cloud-preview` and MCP `preview_laravel_cloud_import` returned the same
  app; MCP now exposes **250 tools**.
- The app was deleted, the stub/override removed, and staging/production/`ws`
  stayed 200/200/OK.

Tests: **336** (control plane 209); fmt/clippy are clean.

## OIDC single sign-on (loop 428)

Setting `STRATUS_OIDC_ISSUER`, `STRATUS_OIDC_CLIENT_ID`, and
`STRATUS_OIDC_CLIENT_SECRET` enables a "Sign in with …" link on the login page
(`STRATUS_OIDC_LABEL`). `/auth/oidc` discovers the provider, stores state and a
PKCE verifier in the session, and redirects; the callback validates state,
exchanges the code (client secret post or basic), reads `userinfo` with the
access token, provisions a user plus a `member` membership in
`STRATUS_OIDC_ORGANIZATION` (or the first organization), and signs them in.
`email_verified: false` is rejected. The ID token is not parsed; the
authenticated `userinfo` response is the source of identity.

Verified against a local OIDC provider:

- The login page showed "Sign in with Local SSO"; following `/auth/oidc`
  completed the code + PKCE flow and landed on the dashboard (200).
- The user `sso@example.com` was provisioned with a `member` membership in
  `local`; `user.oidc_provisioned` and `user.oidc_login` were audited.
- A callback with a wrong state returned **400**.
- The test user, membership, audit rows, provider, and env overrides were
  removed; the login page no longer shows the SSO link, and
  staging/production/`ws` stayed 200/200/OK.

Tests: **338** (control plane 211); fmt/clippy are clean.

## GitHub OAuth App install flow (loop 429)

`STRATUS_GITHUB_OAUTH_CLIENT_ID`/`_SECRET` add a "Connect with GitHub" button to
the organization page. `/auth/github?organization=slug` checks admin access,
stores state, and redirects to GitHub's authorize URL with the `repo` scope;
`/auth/github/callback` validates state, exchanges the code, validates the token
with `GET /user`, and stores it sealed on the organization. The manual token
form remains as a fallback. Authorize/token/API bases are overridable
(`STRATUS_GITHUB_OAUTH_AUTHORIZE_URL`, `_TOKEN_URL`, `STRATUS_GITHUB_API_URL`)
for Enterprise and tests.

Verified against a local OAuth + API stub:

- The organization page embedded `"oauth": true` and rendered the button.
- Following `/auth/github?organization=local` with a dashboard session completed
  authorize → token → `/user` and landed back on the organization page showing
  `@octocat`; the database stored `github_login=octocat` and an `enc:v1:…`
  token.
- Disconnecting cleared the token; the stub and overrides were removed and
  staging/production/`ws` stayed 200/200/OK.

## Generated Rust API client (loop 430)

`packages/api-client/generate-rust.py` converts `packages/api/openapi.yaml` to
JSON with Ruby and emits one async method per `operationId` into
`packages/api-client/rust/src/lib.rs` (**302 methods**). Methods infer path
parameters from the template, accept a generic query slice and an optional JSON
body, send the bearer token, and return `serde_json::Value`; errors carry the
status and body. The crate is standalone (excluded from the root workspace) with
a generated-code CI check (`generate → fmt → git diff --exit-code`).

Verified:

- The crate builds and its integration test starts a local HTTP server, calls
  `get_pending_changes("staging")`, and asserts the generated request
  (`GET /api/environments/staging/pending`, bearer token) and JSON response.
- The `smoke` example ran against the live control plane and printed staging's
  empty pending summary.
- CI gained fmt/test/regeneration steps for the client.

Tests: **339** (generated client 1); fmt/clippy are clean.

## Log sink retention (loop 431)

`logs:sink-prune [--bucket] [--prefix] [--older-than-days] [--dry-run]` lists the
sink prefix, parses object `LastModified`, and deletes objects older than
`STRATUS_LOG_SINK_RETENTION_DAYS` (default 30; 0 disables). A daily 03:58 task
runs it; the sink itself remains optional.

Verified against a local list/delete stub with one old and one recent object:

- Dry run matched the old object (100 bytes) and deleted nothing.
- Apply deleted only
  `/logs/logs/siren/2026-11-01/1-app.ndjson`; the recent object stayed.
- The bucket resource and stub were removed.

## Build cache quota (loop 433)

`maintenance:prune-build-cache [--dry-run]` runs a short Job on the
`STRATUS_BUILD_CACHE_PVC`, measures `/cache/buildkit`, and clears it when it
exceeds `STRATUS_BUILD_CACHE_MAX_MB` (default 8000). A daily 04:10 task runs it;
the report includes size, limit, and whether it pruned. BuildKit repopulates the
cache on the next build.

Verified with a throwaway 1 GiB PVC seeded with a 2 MB file and a 1 MB limit:

- Dry run reported `size_mb=2`, `over_limit`, and left the file.
- Apply reported `pruned`; a follow-up pod saw **0** entries in
  `/cache/buildkit`.
- The PVC, seed/check pods, Job, and override were removed; staging/production/
  `ws` stayed 200/200/OK.

## GitLab connection and project picker (loop 434)

Organizations can store a GitLab personal-access token (sealed, never
serialized). `GET/PUT/DELETE /api/organizations/{org}/gitlab` reports status,
validates the token with `GET /user`, and disconnects;
`GET …/gitlab/projects` and `…/gitlab/branches?project=group/name` list
projects and branches. The organization page has a GitLab section, and the
application settings page lists projects and sets the repository to
`https://gitlab.com/{path}.git` plus its default branch. Build Jobs use a
connected GitHub or GitLab token for the clone. `STRATUS_GITLAB_API_URL`
overrides the API base.

Verified against a local GitLab stub:

- Connecting `gl-token` returned `gluser` and stored `gitlab_token` as
  `enc:v1:…`; projects and branches returned the stub data.
- The organization page showed "Connected as @gluser"; the application page
  embedded the project list and picking `acme/glapp` set
  `repository=https://gitlab.com/acme/glapp.git` and `branch=main`.
- Disconnecting cleared both columns; the stub and override were removed and
  staging/production/`ws` stayed 200/200/OK.

Tests: **340** (control plane 212); fmt/clippy are clean.

## Bitbucket connection and repository picker (loop 435)

Organizations can store a Bitbucket access token (sealed, never serialized).
`GET/PUT/DELETE /api/organizations/{org}/bitbucket` reports status, validates
the token with `GET /user`, and disconnects;
`GET …/bitbucket/repositories` and `…/bitbucket/branches?repository=workspace/name`
list repositories and branches. The organization page has a Bitbucket section,
and the application page lists repositories and sets
`https://bitbucket.org/{workspace}/{repo}.git` plus the default branch. Build
Jobs fall back to the Bitbucket token when GitHub/GitLab are not connected.
`STRATUS_BITBUCKET_API_URL` overrides the API base.

Verified against a local Bitbucket stub:

- Connecting `bb-token` returned `bbuser` and stored `bitbucket_token` as
  `enc:v1:…`; repositories and branches returned the stub data.
- Picking `acme/bbapp` set `repository=https://bitbucket.org/acme/bbapp.git`
  and `branch=main`; the organization page showed the connection.
- Disconnecting cleared both columns; the stub and override were removed and
  staging/production/`ws` stayed 200/200/OK.

Tests: **341** (control plane 213); fmt/clippy are clean.

## GitLab and Bitbucket CLI/MCP commands (loop 436)

The CLI gained `gitlab-status/connect/disconnect/projects/branches` and
`bitbucket-status/connect/disconnect/repos/branches`; MCP exposes the same ten
operations (MCP now has **260 tools**).

Verified against the live control plane with both providers disconnected: the
CLI printed "not connected" for each, and MCP `get_gitlab_connection` returned
`connected: false` with the public API base. The connect/project/branch flows
were verified through the API/UI in loops 434 and 435.

## GitLab OAuth App install (loop 437)

`STRATUS_GITLAB_OAUTH_CLIENT_ID`/`_SECRET` add a "Connect with GitLab" button to
the organization page. `/auth/gitlab?organization=slug` checks admin access,
stores state, and redirects to GitLab's authorize URL; the callback validates
state, exchanges the code, validates the token with `GET /user`, and stores it
sealed. `STRATUS_GITLAB_OAUTH_AUTHORIZE_URL`/`_TOKEN_URL` and
`STRATUS_GITLAB_API_URL` support self-managed GitLab and tests.

Verified against a local OAuth + API stub: following `/auth/gitlab` with a
dashboard session completed the flow and landed on the organization page showing
`@gluser`; the database stored `gitlab_login=gluser` and an `enc:v1:…` token.
The connection was cleared and the stub/overrides removed.

## Bitbucket OAuth consumer install (loop 438)

`STRATUS_BITBUCKET_OAUTH_CLIENT_ID`/`_SECRET` add a "Connect with Bitbucket"
button. `/auth/bitbucket?organization=slug` checks admin access, stores state,
and redirects to the consumer authorize URL; the callback validates state,
exchanges the code with HTTP Basic consumer credentials, validates the token
with `GET /user`, and stores it sealed. Authorize/token/API bases are
overridable for tests.

Verified against a local OAuth + API stub: following `/auth/bitbucket` with a
dashboard session completed and landed on the organization page showing
`@bbuser`; the database stored `bitbucket_login=bbuser` and an `enc:v1:…`
token. The connection and stub were removed.

## GitLab/Bitbucket OpenAPI coverage (loop 439)

The ten GitLab/Bitbucket provider endpoints are documented in
`packages/api/openapi.yaml`, and the generated Rust client now exposes **312
methods** (up from 302). The generation check keeps the client in sync with the
spec; the request test still passes.

## Composite GitHub Action for deploys (loop 440)

`.github/actions/stratus-deploy` triggers
`POST /api/environments/{env}/deploy` with an optional prebuilt image and commit,
prints the deployment JSON, and exports `deployment` (`id status`). It uses only
bash, curl, and python3.

Verified with a throwaway `actioncheck` app/environment: the action returned
deployment **223** (`queued`), exported `deployment=223 queued`, and the
deployment succeeded; the app and environment were deleted afterwards.

## Platform maintenance API/CLI/MCP (loop 442)

`GET /api/maintenance` reports the log-sink bucket/prefix/retention and the
build-cache PVC/limit without secrets. Platform admins can run operations on
demand: `POST /api/maintenance/log-sink` (with `dry_run`),
`…/log-sink/prune`, `…/build-cache/prune`, and `…/secrets/reseal`. The CLI adds
`ops-status`, `log-sink-run`, `log-sink-prune`, `build-cache-prune`, and
`secrets-reseal`; MCP exposes five tools (now **265 tools**).

Verified against the live control plane: status reported the defaults, the sink
and cache runs returned `enabled: false` (nothing configured), and the reseal
dry run reported 0 changes across 3 environments. CLI and MCP returned the same
JSON.

## Platform maintenance panel (loop 443)

The schedules page now shows the log-sink bucket/prefix/retention and the
build-cache PVC/limit, with "Run log sink now" and "Prune build cache" buttons
(disabled when unconfigured). The web routes call the same services as the API
and redirect back.

Verified with a dashboard session: `/schedules` embedded the `ops` props, and
both forms returned **302** redirects.

## Preview database status (loop 444)

The preview page shows the database name from the environment's `DATABASE_URL`
and whether it is a branch (`_pr_`) or shared with the base environment; the
"Refresh database branch" action only appears for branched databases.

Verified with PR 7: the page embedded
`"database":{"name":"siren","branched":false}` and rendered successfully.

## SSO and 2FA flags in the user list (loop 445)

The users page now marks accounts as `SSO` when they have no dashboard password
(provisioned by OIDC) and shows whether email two-step verification is on.

Verified with a dashboard session: `/users` embedded `"sso"` and
`"two_factor"` per row and returned 200.

## CI flake fix and pass close-out (loop 446)

One CI run failed on `buildkit_backend_runs_buildctl_and_reads_digest` with
`ETXTBSY` ("Text file busy") while executing a just-written fake `buildctl`.
The tests now use unique temp directories and retry only that transient error
(20 × 50 ms); the local suite passes. The shared build target was removed and
the pass is closed with the handoff in `docs/08`.

## Inventory count reconciliation (loop 447)

The gap inventory now records the generated Rust client at **317 methods** (the
last OpenAPI additions) and the snapshot date; no code changed.

## Per-application remote BuildKit (loop 448)

Applications now carry an optional `buildkit_addr`. When set, deploys use a
remote BuildKit daemon instead of the in-cluster build Job (prebuilt images
still win); empty keeps the existing in-cluster/global behavior. The field is
exposed in the application settings form, API, CLI (`app-update
--buildkit-addr`), and MCP.

Verified with a throwaway `buildercheck` app whose repository would normally
build in a Job (`acme/app`): setting `tcp://127.0.0.1:1` made deployment **224**
use the remote backend, create **0 Jobs**, and fail with
`failed to list workers … connection error` against that address. The app and
environment were deleted afterwards.

Tests: **342** (control plane 214); fmt/clippy are clean.

## OIDC group-to-role mapping (loop 449)

`STRATUS_OIDC_ADMIN_VALUES` (comma-separated) and `STRATUS_OIDC_ROLE_CLAIM`
(default `groups`) map an identity-provider claim to organization admin. New
users get `admin` when the claim matches, otherwise `member`; existing members
are promoted to admin but never demoted by the claim. Audited as
`user.oidc_provisioned` (role) and `user.oidc_role_updated`.

Verified against a local provider whose userinfo switched groups:
`sso-admin@example.com` (groups include `stratus-admins`) was provisioned as
**admin**, and `sso-member@example.com` (only `users`) as **member**. Test users,
memberships, audit rows, provider, and overrides were removed.

## Application-scoped API tokens (loop 450)

API tokens can be bound to one application (`application` on create). The auth
middleware carries that restriction through the request; application,
environment, preview, deployment, and managed-resource checks reject other
applications with **403**, and application listings hide them.

Verified with a throwaway `scopetest` application:

- A token scoped to `siren` listed only `siren`; `/environments/staging/pending`
  returned **200** and `/environments/scopetest-env/pending` returned **403**
  (`token is scoped to another application`).
- The unscoped token returned **200** for both. The test app and tokens were
  deleted.

## Bitbucket pull-request webhooks (loop 451)

`POST /api/webhooks/bitbucket/{token}` accepts Bitbucket Cloud pull-request
events. The URL token is compared with `BITBUCKET_WEBHOOK_SECRET` (or
`STRATUS_WEBHOOK_SECRET`); `pullrequest:created`/`updated` create or refresh the
preview (and comment), and `fulfilled`/`rejected` delete it, reusing the same
preview pipeline as GitHub/GitLab.

Verified live with a `siren` payload: a wrong token returned **401**, a created
event returned `preview_created` (preview 64, PR 998), updated refreshed it, and
rejected returned `preview_deleted`; the environment and pods were removed and
only PR 7 remained.

## Token CLI/MCP management (loop 452)

The CLI gained `token-create` (`--name`, `--scopes`, `--application`, `--user`,
`--expires-in-days`) and `token-delete`; MCP exposes `create_api_token`,
`delete_api_token`, and `rotate_api_token` (now **268 tools**).

Verified against the live API: `token-create --name cli-token --scopes read
--application siren` returned a plaintext token with `application=siren`, and
the follow-up delete removed it (the first delete succeeded server-side with
204; the CLI now uses the empty-response delete helper).

## Environment-scoped API tokens (loop 453)

Tokens can also be bound to one environment (`environment` on create); the
application scope is derived from it. The auth middleware carries both
restrictions through the request, so application, environment, preview,
deployment, and resource checks reject other environments.

Verified live with a token scoped to `staging`: `/environments/staging/pending`
returned **200** while `production` and `siren-pr-7` returned **403**; the
database stored the derived `application_id` and `environment_id`. Test tokens
were deleted.

## Multi-arch image validation (loop 454)

`.github/workflows/images.yml` builds the control plane, operator, gateway, and
wake proxy for **linux/amd64 and linux/arm64** with buildx + QEMU, exporting OCI
archives instead of pushing (publishing stays deferred). It runs on `main`
changes to code/Cargo files and on demand.

Verification is CI-only: this host has no Docker Hub access and no arm64
emulation, so the local loop cannot build the amd64 images. The workflow result
is checked in CI.

## Application duplication (loop 455)

`POST /api/applications/{application}/duplicate` copies the application's build
config and non-preview environments (paused) by exporting the app with secrets
and importing it under a new slug; managed resources, domains, previews, and
Reverbs are intentionally not duplicated. CLI `app-duplicate` and MCP
`duplicate_application` expose it (MCP now **269 tools**).

Verified by duplicating `siren` into `siren-copy`: only `siren-copy-production`
and `siren-copy-staging` were created (paused, 0 replicas) with sealed
`APP_KEY`; the preview-derived environment was skipped. The copy was deleted.

## Audit client IP and user agent (loop 456)

Audit rows now store the client address and user agent from the request context
(`x-real-ip`, or `x-forwarded-for` when preserved by the framework). API and
dashboard middleware set the context; `application.created` was also added so
API creation is audited.

Verified with headers `x-real-ip: 198.51.100.9` and
`user-agent: audit-check`: the `application.created` row carried both values.
(`x-forwarded-for` is stripped by the framework in this deployment, so
`x-real-ip` is the working header.)

## Gateway blocked paths (loop 458)

Environments accept `blockedPaths` (comma-separated path prefixes in the UI,
`blocked_paths` in the API/CLI/MCP). The gateway watches the CR and returns
**403** when a request path starts with a blocked prefix, before CIDR,
maintenance, and proxy handling.

Verified on staging with a rebuilt gateway image: setting `["/blocked-path"]`
stored the CR field and `/blocked-path` returned **403** while `/up` stayed
**200**; clearing it restored normal 404 routing. The CRD was reapplied so the
schema accepts the field. Gateway tests cover the prefix matcher (**47** total).

## Audit CSV and timelines include client details (loop 459)

The audit CSV adds `ip` and `user_agent` columns, and subject/actor timelines
include the same fields. Verified by downloading `/api/audit-logs/export`: the
`application.created` row for `auditcheck` carried `198.51.100.9` and
`audit-check`.

## Gateway request body limit (loop 460)

Environments accept `maxBodyBytes` (0/null unlimited). The gateway checks
`Content-Length` before proxying and returns **413** above the limit. Exposed in
the environment form, API, CLI, and MCP; the CRD field was applied.

Verified on staging with a rebuilt gateway image: `maxBodyBytes=100` kept `/up`
at **200** and returned **413** (`request body is too large`) for a 200-byte
body; clearing the limit restored normal routing.

## Audit IP filter (loop 461)

`/api/audit-logs` and the CSV export accept `ip=` (exact or trailing `*`), and
the audit page has a Client IP field. Verified: filtering
`ip=198.51.100.9` returned only rows with that address and the matching CSV
line.

## Documentation status refresh (loop 462)

README and `docs/06` were reconciled with the pass: current test counts (control
plane 215, gateway 47, operator 26, MCP 269 tools), SSO, scoped tokens, sealed
secrets/rotation, providers and importers, log sink, shared build cache, remote
builders, application duplication, gateway blocked paths/body limits, and
Bitbucket previews. No code changed.

## API token last-used IP (loop 463)

The auth middleware stores the caller's address on the token
(`last_used_ip`), and the token API/UI show it next to the last-used timestamp.

Verified: a token used from `x-real-ip: 203.0.113.50` listed
`last_used_ip=203.0.113.50` and the database held the same value.

## OpenAPI audit IP filter (loop 466)

The `/audit-logs` query documents the `ip` filter (exact or trailing `*`); the
generated Rust client regenerates unchanged in method count.

## Audit IP filter in CLI/MCP (loop 467)

`stratus audit --ip 198.51.100.9` and MCP `list_audit_logs` accept the client
address filter; verified both returned only the matching `application.created`
row with its `ip`.

## Token table and deploy-contract notes (loop 468)

`stratus tokens` shows a `LAST IP` column, and `docs/02` gained a current
implementation note (single-cluster Laravel Rust path; publishing, first
install, public ACME/DNS, SAML, and multi-node HA remain). Verified the CLI
table renders.

## Audit timeline IP display (loop 469)

The shared audit timeline shows the client address under the actor when one was
recorded, and `docs/05` now states where the Siren contract stands. Frontend
types/build pass.

## Inventory and performance reconciliation (loop 470)

The gap inventory now records the 319-method Rust client and environment-scoped
tokens; `docs/09` records 54 loops in ~3.7 h. No code changed.

## Audit user-agent filter (loop 472)

`/api/audit-logs`, the CSV export, CLI (`audit --user-agent`), and MCP
`list_audit_logs` accept a user-agent filter (exact or trailing `*`). Verified:
filtering `audit-check` returned only rows with that agent.

## CLI audit user-agent fix (loop 473)

The CLI's `--user-agent` filter was parsed but not appended to the query; it now
URL-encodes and sends `user_agent`. Verified: `audit --user-agent audit-check`
returns only the two matching rows.

## Audit user-agent field in the page (loop 475)

The audit page form adds a User agent filter next to Client IP; frontend
types/build pass. This closes the pass at the context stop line.

## Final pass note (loop 477)

Live checks are steady (staging/production 200, `ws` OK, 6 idle pods, 0 Jobs)
and the pass stops at the 750k context line. CI is backlogged by the batched
pushes; the last completed runs were green and the only known failure was the
fixed `ETXTBSY` fake-`buildctl` race.

## External cache attachments (loop 479)

Caches can now attach an existing Redis server alongside managed ones.
`POST /api/applications/{app}/caches` accepts `external: true` and `url`
(`redis://` or `rediss://`); the control plane writes `<name>-env` with
`REDIS_URL` and applies a Cache CR carrying `external`, `externalHost`, and
`externalPort`. The operator reconciles the status (`ready`, host/port) and
creates no Deployment, Service, or PVC. Stats, keys, flush, pause/resume,
restart, auto-upsize, and updates return **422** for these caches; delete also
removes the Secret.

Verified live on kind:

- API create `rediss://cache.example.com:6379/0` → **200**; CR status
  `{ready: true, host: cache.example.com, port: 6379}`; no workloads or PVC;
  Secret decoded to the same URL.
- CLI `cache-create siren --name extcache-cli --external --url
  redis://redis.internal:6379/1` and MCP `create_cache` both returned 200 with
  the extracted host/port.
- `stats`, `pause`, and `PATCH size_mb` → **422**; invalid `postgres://` URL →
  **422** with no CR created.
- Deleting all three test caches returned **204** and removed their Secrets.
- Operator tests **26/26**; control plane **218**, CLI **4**, MCP **4**.
- Fixed a pre-existing operator compile error: `EnvironmentSpec` initializers
  were missing `blocked_paths` from the loop 558/560 gateway work.

## Sealing key from a mounted file (loop 480)

The shared secrets crate now reads the primary key from
`STRATUS_SECRET_KEY_FILE` (authoritative over `STRATUS_SECRET_KEY`) and previous
keys from `STRATUS_SECRET_KEY_PREVIOUS_FILE` (comma/newline separated). The Helm
chart adds `secrets.keyFile.secretName`/`key`/`path`: it mounts the referenced
Secret at the file path and sets `STRATUS_SECRET_KEY_FILE` on both the control
plane and operator.

Verified live with the env key removed:

- `/tmp/start-cp-keyfile.sh` (only `STRATUS_SECRET_KEY_FILE=/tmp/stratus-key`)
  and the operator with the same file started cleanly; `/api/health` **200**.
- `POST /api/maintenance/secrets/reseal {"dry_run":true}` returned
  `environments: 3`, `cr_values: 0`, and no unopenable CR env values, proving
  sealed CR values opened through the file key. One legacy deployment snapshot
  (`deployment/218/config`) remains unopenable from an earlier dev key; it is
  unrelated to this change and the current key.
- Staging/production **200** and `ws` **OK** after the restart; 0 Jobs.
- `helm template` renders cleanly with and without the key-file Secret; the
  mount and `STRATUS_SECRET_KEY_FILE` appear only when configured.
- Secrets crate tests **7/7** (new file-key test).

## Organization role set and viewer read-only enforcement (loop 481)

Organization roles are now owner/admin/manager/developer/member/viewer.
Owners and admins manage everything; managers and developers (and the legacy
member name) keep write access; viewers are read-only; admin-only surfaces
(invitations, members, tokens, settings) still require owner/admin. The role
mapping happens once in `application_role`, so every application, environment,
preview, deployment, and managed-resource check follows it.

Verified live with a token bound to a second user:

- **Viewer**: `GET /applications/siren/environments` **200**; cache create
  **403** (`requires the Write access level; you have viewer`); invitation
  **403** (admin required).
- **Manager**: environments **200**, cache create **200**, but invitation
  **403**.
- **Developer** and legacy **member**: cache create **200**.
- Admin invitation with `role: manager` → **200** and the response carried
  `role: manager`; `role: superuser` → **422** with the expanded validation
  message.
- Removed the three throwaway caches, the invitation, and the token; restored
  the second user to `member`. Tests: control plane **219** (two new role
  mapping tests); frontend types/build pass.

## Finance and restricted roles (loop 482)

The built-in role set now also has `finance` (read-only applications plus usage
visibility) and `restricted` (no application access unless explicitly granted
on an application or environment). Both rank below `member`, so every
member-level write is denied; organization administration still requires
owner/admin.

Verified live with a token-bound user:

- **Finance**: environments **200**, cache create **403**, `/api/usage` **200**.
- **Restricted**: environments **403**, cache create **403**, `/api/usage`
  **200**. After inserting a `developer` grant on the `staging` environment,
  enabling maintenance returned **200** and disabling **204**, while the
  application-level page stayed denied.
- Cleaned up the token, the environment grant, and restored the user to
  `member`. Control plane tests **219**; frontend types pass.

## SCIM 2.0 user provisioning (loop 483)

`/scim/v2/Users` and `/scim/v2/ServiceProviderConfig` are enabled by
`STRATUS_SCIM_TOKEN` (bearer) and provision into `STRATUS_SCIM_ORGANIZATION`
(or the first organization) with `STRATUS_SCIM_DEFAULT_ROLE` (default
`member`). Requests authenticate with SHA-256 comparison of the token; the web
routes are exempted from CSRF. Users are passwordless (SSO sign-in). Create
upserts by email, reads support `userName eq` / `emails.value eq` filters and
`startIndex`/`count`, PATCH supports `active`, `name.formatted`, and role
groups, and DELETE removes the membership and the user when unowned.

Verified live with `application/scim+json`:

- `ServiceProviderConfig` **200**; missing bearer **401** (SCIM error body).
- Create `Scim.User@Example.test` with `groups: [{display: manager}]` →
  **201**, role `manager` in the membership.
- `filter=userName eq "scim.user@example.test"` → `totalResults: 1`.
- PATCH `name.formatted` → **200** and a follow-up GET returned the new name
  (caught and fixed a write-before-diff bug).
- PATCH `active:false` removed the membership; `active:true` **200** re-added
  it with the default `member` role; DELETE **204** removed the membership and
  the user. No SCIM users remained.
- Chart renders `scim.enabled`/token/org/env; control plane tests **221**.

## SCIM 2.0 groups (loop 484)

Role groups round-trip through SCIM. Six assignable groups exist:
`viewer`, `finance`, `restricted`, `developer`, `member`, and `manager`;
`owner`/`admin` are deliberately not assignable from an IdP. `POST` adds the
listed members to the role, `PATCH` with `add`/`remove` on `members` moves them,
and removing a member from a group demotes to `STRATUS_SCIM_DEFAULT_ROLE`.

Verified live with a throwaway SCIM user:

- `GET /scim/v2/Groups` → 6 groups.
- `PATCH /Groups/manager` add → **200**, membership role `manager`.
- `PATCH` remove → **200**, role fell back to `member`.
- `POST /Groups` with `displayName: developer` → **200**, role `developer`.
- `/Groups/admin` GET and PATCH → **404**.
- Deleting the user left no SCIM users. Control plane tests **222**.

## SAML 2.0 service-provider login (loop 485)

`/auth/saml` starts an SP-initiated login (HTTP-Redirect AuthnRequest),
`/auth/saml/metadata` publishes the SP descriptor, and `/auth/saml/acs`
accepts the signed POST response. Assertions must be signed; `saml-rs` with the
pure-Rust bergshamra verifier checks the signature, issuer, audience, subject
confirmation, time window, and `InResponseTo` correlation. IdP metadata can be
inline (`STRATUS_SAML_IDP_METADATA`), a file, or a URL; the org, default role,
group attribute, label, SP entity ID, and ACS URL are configurable. Group
values matching built-in roles promote (never demote) membership; owner/admin
are not assignable. `saml-rs` adds no native-library build requirement.

Verified live with a mock IdP using the test fixture RSA key:

- Login page showed “Sign in with TestSAML”; `GET /auth/saml` → **302** to the
  IdP with a `SAMLRequest`; SP metadata → **200**
  `application/samlmetadata+xml`.
- A signed response POST to the ACS → **302 `/`**, dashboard session **200**,
  user `saml.live@example.test` provisioned with `manager` and display name
  “SAML Live User”; audit had `user.saml_provisioned` and `user.saml_login`.
- Missing request id → **400**; a tampered `SAMLResponse` → **302
  /login?saml_error=provider** and no user.
- An in-process round-trip test also signs a response with an IdP and verifies
  it through `finish_async`.
- Cleaned up the test user/membership and restored the baseline control plane.
  Tests: control plane **226** (three attribute/role tests + the signed
  round-trip).

## SAML IdP-initiated login (loop 486)

Unsolicited responses are accepted only when
`STRATUS_SAML_ALLOW_IDP_INITIATED=true`; otherwise the ACS keeps returning the
missing-request **400**. The signed response still goes through the same
assertion signature, issuer, audience, and time checks.

Verified live with the mock IdP:

- `respond-unsolicited` produced a signed ACS body with no prior AuthnRequest.
- Posting it with a fresh cookie jar → **302 `/`**, dashboard **200**, user
  `idp.live@example.test` provisioned with the default `member` role.
- The disabled path remains **400** (the flag defaults to false).
- Cleaned up the user and restored the baseline control plane. Control plane
  tests **227**.

## SAML HTTP-POST start binding (loop 487)

If the IdP metadata has no HTTP-Redirect `SingleSignOnService`, `/auth/saml`
now starts with HTTP-POST instead: it renders a small auto-submitting form to
the IdP's POST endpoint and keeps the AuthnRequest id in the session. The ACS
path is unchanged.

Verified live with a POST-only mock IdP metadata file:

- Login page showed “Sign in with PostSAML”.
- `GET /auth/saml` returned **200** HTML with
  `<form method="post" action="https://idp.example.test/sso">` and a
  `SAMLRequest` field; health stayed **200**.
- A unit test also asserts the fallback picks the POST endpoint and emits the
  request field. Control plane tests **228**.

## SAML replay protection (loop 488)

SAML verification now uses saml-rs' in-memory `InMemoryReplayCache` (10,000
entries) through `ReplayPolicy::RequireCache` instead of skipping replay checks.
Response and assertion IDs are stored until their validation deadlines, so a
retried response is rejected.

Verified live with an IdP-initiated response posted twice from separate cookie
jars:

- First POST → **302 `/`**, dashboard **200**, one user provisioned.
- Second POST of the identical body → **302
  `/login?saml_error=provider`**; no second user.
- The in-process signed round-trip test now asserts that reusing the same
  response fails. Control plane tests **228**.

## SAML single logout (loop 489)

The SP metadata now publishes an HTTP-POST `SingleLogoutService` and, when
`STRATUS_SAML_SP_KEY`/`_CERT` (or the `_FILE` variants) are set, the signing
certificate. `POST /auth/saml/slo` validates the signed IdP `LogoutRequest`
through the replay cache, invalidates the dashboard session, and returns the
signed `LogoutResponse` as a redirect or auto-submitting form.

Verified live:

- SP metadata had one `SingleLogoutService` and one `X509Certificate`.
- An IdP-initiated login opened a session (dashboard **200**).
- Posting the signed LogoutRequest to `/auth/saml/slo` returned **200** with a
  form to `https://idp.example.test/slo` and a `SAMLResponse` field; the
  original cookie then got **302** from `/`, so the session was invalidated.
- The in-process SLO round-trip test also signs a LogoutRequest with an IdP and
  checks the response. Control plane tests **229**.
- Cleaned up the test user and restored the baseline control plane.

## SAML SP-initiated single logout (loop 490)

SAML logins store the assertion NameID and SessionIndex in the dashboard
session. `/auth/saml/logout` starts SLO at the IdP (Redirect, falling back to
POST), stores the pending request id, and the IdP's LogoutResponse to
`/auth/saml/slo` completes through `finish_slo` and invalidates the local
session. The regular dashboard logout routes through this path when a SAML
session and SAML config are present.

Verified live with the mock IdP:

- Fresh IdP-initiated login → dashboard **200**.
- `GET /auth/saml/logout` → **200** form to `https://idp.example.test/slo`
  with a `SAMLRequest`; saving the session cookie was required because the
  local session driver is cookie-based.
- The mock IdP returned a signed LogoutResponse; posting it to
  `/auth/saml/slo` → **302 `/login?logged_out=1`** and the old cookie got
  **302** from `/`.
- The in-process SP-initiated SLO round-trip test also passes. Control plane
  tests **230**.
- Cleaned up the test user and restored the baseline control plane.

## Named custom roles (loop 491)

Organizations can create named roles backed by a built-in role
(`organization_roles`). Memberships and invitations store `custom:<slug>`;
`role_in` resolves it to the base role, so every existing authorization check
applies the base permissions. Creating/deleting requires org admin, names are
slugified, built-in slugs are reserved, and deleting a role that is still
assigned to a member or invitation returns **409**. Owner/admin bases are
rejected to prevent privilege escalation.

Verified live:

- Created “Release Manager” (base `developer`) and “Auditor” (base `viewer`);
  `admin` as a name → **422**.
- A token-bound member with `custom:release-manager` could create a cache
  (**200**); `custom:auditor` got **403** (`you have viewer`).
- Deleting the assigned Auditor role → **409** with the member count.
- `PATCH /members/{id}` accepted `custom:release-manager` (after widening the
  role field to 80 chars) and `member` restored it.
- An invitation with `role: custom:auditor` → **200**.
- Deleted the invitations/roles/token/cache; memberships are back to `member`.
  Control plane tests **231**; frontend types/build pass.

## Custom roles in CLI and MCP (loop 492)

`stratus roles <org>`, `role-create <org> --name … --base-role …`, and
`role-delete <org> <role>` mirror the API. MCP exposes `list_roles`,
`create_role`, and `delete_role` (now **272 tools**).

Verified live against the running control plane:

- CLI created “CLI Role” (base manager), listed it as
  `custom:cli-role`, and deleted it.
- MCP created “MCP Role” (base viewer), listed it, and deleted it.
- No custom roles remained.

## Per-resource preview policies (loop 493)

`Database`, `Cache`, and `Queue` CRs now carry `preview` (default true). When a
preview is created, the control plane builds its resource list from the
application's resources where `preview != false`, and `PreviewSpec.resources`
replaces the derived environment's resource list. A generic
`POST /applications/{app}/resources/{kind}/{name}/preview` (and the Resources
page Preview column) toggles it.

Verified live:

- Created `keepcache` (default) and `skipcache`, then toggled `skipcache` with
  `preview: false` → **200** with `spec.preview=false`.
- Created preview PR 999; the `Preview` and derived `Environment` both listed
  only `["keepcache"]`.
- Deleted the preview and both caches; only the original PR 7 preview remains.
- Operator tests **26** (including the resource override); control plane
  **231**; frontend types/build pass.

## Organization-scoped API tokens (loop 494)

`api_tokens.organization_id` now restricts a bearer token to one organization.
The token task-local carries organization/application/environment scope, and
`role_in`, `member_organization_ids`, `authorize`, `require_membership`,
`require_application`, `require_environment`, and `require_resource` all check
it. Application/environment scopes still narrow further; an application scope
with no explicit organization derives the application's organization.

Verified live:

- Created a second organization and a token scoped to `local`.
- `GET /organizations` with the token listed only `local`.
- `GET /organizations/second/roles` → **403** (`token is scoped to another
  organization`).
- `GET /applications/siren/environments` with the same token → **200**.
- CLI `token-create --organization local` and MCP `create_api_token` both
  returned `organization: local`.
- Deleted the tokens and the second organization. Control plane tests **231**;
  frontend types/build pass.

## Preview toggles in CLI and MCP (loop 495)

`stratus resource-preview <application> <databases|caches|queues> <name>
[--skip]` and MCP `set_resource_preview` call the generic preview toggle.

Verified live with a throwaway external cache:

- CLI `--skip` set `spec.preview=false`.
- MCP `set_resource_preview preview:true` set it back to `true`.
- Cache deleted; no resources remained. MCP now exposes **273 tools**.

## SCIM discovery endpoints (loop 496)

`GET /scim/v2/ResourceTypes` and `/scim/v2/Schemas` (bearer-protected) describe
the User and Group resources and fields (userName, name, emails, active,
groups, displayName, members).

Verified live with `scim-dev-token`: both returned **200** with two resources
(`User`, `Group`); without a bearer they returned **401**.

## SCIM user replacement (loop 497)

`PUT /scim/v2/Users/{id}` replaces name, email (409 when another user owns it),
active state, and role group. Deactivating removes the membership.

Verified live with a throwaway user: created as `developer`, PUT renamed to
“After Name” with `manager`; GET and the database showed both changes; PUT
`active:false` removed the membership. User deleted afterwards.

## Pass handoff (loops 479-497)

Live state at the handoff: staging/production **200**, `ws` **OK**, 7 pods at
rest (production asleep), 0 Jobs, only `siren` and PR 7; no caches/databases/
queues, custom roles, or org-scoped tokens left from tests. Control plane tests
**231**, total **361**, MCP **273 tools**. The control plane release binary was
rebuilt; the operator runs the per-resource-preview build. Disk was ~8 GB after
removing the shared target.

## Helm migrations and container runtime (loop 498)

Built the control-plane image for Linux from the pinned Rust builder (Docker
Hub is unreachable here; the builder comes from Zot, the runtime from the local
`pgvector:pg17` image, assets from the checked-in build). Deployed it to the
cluster against a scratch `stratus_helm` database with the same `migrate`
init container the chart now runs:

- first start ran **71 migrations** from empty, then the app booted;
- the next rollout logged **"No pending migrations found"** (idempotent);
- the pod became **1/1 Ready** and the in-cluster Service answered `/up` and
  `/login` from a separate pod.

The test found a real install blocker: the Rust framework binds
`127.0.0.1:8000` unless `SERVER_HOST` is set, so kubelet probes and the Service
could not reach the pod (`connection refused` on the pod IP). The chart now
sets `SERVER_HOST=0.0.0.0` and runs `migrate --force` in a `migrate` init
container, so install and upgrade rollouts migrate before the app starts. Chart
render, `helm lint`, and a server-side dry-run pass. Scratch database,
Deployment, Service, Secret, and namespace were removed afterwards.

Chart install is still not runnable alongside the dev stack: cluster-scoped
RBAC names are fixed (`stratus-control-plane`, ...), so a second release
collides. Release-scoped names are the next chart step.

## Release-scoped chart names (loop 499)

The chart used fixed `stratus-*` names for every resource, including the
cluster-scoped ClusterRoles and bindings, so a second release collided. A
`stratus.fullname` helper now renders `stratus-*` for the historical release
name and `<release>-*` for any other release; namespaced resources, PVCs, the
secrets/configmaps, service references, registry/buildkit/cache endpoints, and
the Postgres/Valkey URLs follow it. The gateway TLS and console secrets derive
their defaults from the release instead of fixed values.

Verified by rendering the default release: the manifest is identical to the
previous chart except that the Namespace resource is no longer rendered by
default (install with `--create-namespace`, as every install path already
does). Release `other` in `other-ns` renders `other-*` names and namespaces
everything into `other-ns`. `helm lint` and `make yaml` pass.

## First chart install and upgrade (loop 500)

Built Linux control-plane and operator binaries from the pinned toolchain,
packaged them into local images, and ran the real chart in a fresh namespace:

```sh
helm install stratus-test deploy/helm/stratus -n stratus-helm-test -f test-values.yaml
```

with `postgres.mode=external` pointing at a scratch database, external Valkey,
and registry/BuildKit/object storage/ingress disabled. Results:

- **Install:** control-plane pod **1/1 Ready**; the `migrate` init container ran
  **71 migrations** from empty; the gateway pod was Ready; the in-cluster
  Service answered `/up` and `/login` (FQDN from another pod, Host header set).
- **Upgrade:** `helm upgrade --set-string controlPlane.env.STRATUS_HELM_TEST=2`
  rolled a new pod through the new `checksum/config` annotation; its init
  container logged **"No pending migrations found"** and the new pod was Ready.
- **Cleanup:** `helm uninstall` removed the namespaces resources and the
  release-scoped ClusterRoles; the scratch database and namespace were removed.

Two chart fixes came out of it: the operator can be disabled
(`operator.enabled=false`) when another operator already reconciles the cluster,
and the control-plane/operator pod templates now carry config/secret checksums,
so configuration changes roll pods on upgrade instead of leaving stale env.

## Vault Transit sealing key (loop 501)

`stratus-secrets` can now unwrap `vault:v1:` key material through Vault
Transit at startup. `STRATUS_KMS_URL`/`VAULT_ADDR`, `STRATUS_KMS_TOKEN`/
`VAULT_TOKEN`, and `STRATUS_KMS_TRANSIT_KEY` (or `VAULT_TRANSIT_KEY`) drive a
single `POST /v1/transit/decrypt/<key>` before the control plane or operator
serves. The resolved key is cached in memory, so sealing stays synchronous;
a failed unwrap aborts boot instead of silently sealing in plaintext.

Verified live with a local Transit + GitHub stub:

- the KMS-mode control plane made exactly **one** decrypt call at boot with the
  configured token and `vault:v1:` ciphertext;
- connecting GitHub stored `enc:v1:...` in Postgres;
- listing repositories opened the sealed token and sent
  `Authorization: Bearer kms-secret-token` to the stub, proving the unwrapped
  key matches the wrap.
- The GitHub token was disconnected afterwards and the normal key-file control
  plane restarted.

Adding the HTTP client unified two rustls providers in the operator and made it
panic on startup; both binaries now install the `ring` provider explicitly
before any TLS client or key unwrap.

## Custom role permission sets (loop 502)

Custom roles now store an explicit permission set instead of only aliasing a
built-in role. The catalog is `organization:manage`, `members:manage`,
`roles:manage`, `tokens:manage`, `integrations:manage`, `audit:read`,
`billing:read`, `billing:manage`, `secrets:manage`, `applications:manage`,
`applications:write`, and `deployments:deploy`. Built-in roles keep their
default sets; a custom role created without `permissions` inherits its base
role's set, and roles created before this loop (`permissions` NULL) keep the
old behavior.

Every organization-level `authorize(Admin)` call site was reclassified to the
specific permission: integrations (GitHub/GitLab/Bitbucket/importers/audit
webhooks), members/invitations, roles, org settings, org secrets, and quotas.
Token creation now requires `tokens:manage` for an organization-scoped token
(and manage access for application/environment scopes); unscoped tokens remain
admin-only. Application access for a custom role is derived from its
permissions: `applications:manage` → app admin, `applications:write` or
`deployments:deploy` → developer, otherwise viewer (restricted stays grant-only).

Verified live with a throwaway user and a `deploy-only` custom role (base
viewer, `deployments:deploy`):

- the user could read organizations and create an application;
- GitHub connect, role creation, organization tokens, app delete, and
  organization delete returned **403**;
- `PATCH /organizations/local/roles/deploy-only` added `applications:manage`,
  `integrations:manage`, and `tokens:manage`; app rename then returned **200**,
  GitHub connect reached token validation (**422**, not 403), and an
  organization-scoped token was issued (**200**);
- removing the permissions again flipped those back to **403**.

The role, user, tokens, and test application were deleted afterwards.
Control-plane tests are **235** (4 new permission tests).

## Permission sets across the surfaces (loop 503)

The permission catalog is now exposed everywhere a role is managed:

- **OpenAPI:** `permissions` on role creation and
  `PATCH /organizations/{organization}/roles/{role}`; the generated Rust client
  regenerated to **337 methods**.
- **CLI:** `role-create --permission ...` (repeatable) and `role-update <org>
  <role> --permission ...`; the roles table shows the effective set.
- **MCP:** `update_role` plus a `permissions` array on `create_role`
  (**274 tools**).
- **Dashboard:** the create form takes a comma-separated permission list and
  each role row has an inline save form; the web handler accepts form posts.

Verified live: the CLI created a viewer-based role with
`deployments:deploy, integrations:manage`, the roles table showed it, and
`role-update` replaced the set with `applications:write`. The MCP stdio server
created, updated, listed, and deleted a role with permissions. The dashboard
bundle includes the permission form and route; `npm run types:check` and
`npm run build` pass.

## CycloneDX SBOM (loop 504)

`scripts/sbom.py` merges every `Cargo.lock` in the repo (root, both apps, the
CLI, MCP, four services, the shared crates, and the generated Rust client) into
one CycloneDX 1.5 document. Components carry a `pkg:cargo/name@version` purl,
the lockfile checksum as a SHA-256 hash, and the source/lockfile properties;
exact duplicates are merged and path dependencies are included.

`make sbom` writes `dist/sbom.cdx.json` and validates it. Against the current
tree it produced **711 components from 10 lockfiles** with no duplicate
name/version pairs. CI has a dedicated SBOM job and uploads the artifact; the
image workflow generates one alongside each multi-arch build. Signing
(cSigstore/cosign) and registry attestations still need a signing identity and
a published registry.

## Audit access requires a permission (loop 505)

`/api/audit-logs` and its CSV export were reachable by any API token. They now
require `audit:read` in at least one organization (a custom role grant, or a
built-in admin/owner default), and pruning is platform-admin only. The new
`require_permission_anywhere` helper serves endpoints whose rows are global
rather than organization-scoped; a role granted `audit:read` can therefore read
across organizations, so grant it deliberately.

Verified live with an audit-only custom role: listing and export returned
**200**, prune returned **403**, and replacing the permission set with an empty
list flipped listing to **403**. The role, user, and token were deleted.

## Typed Rust SDK models (loop 506)

The generator now reads JSON response schemas instead of returning
`serde_json::Value` for every operation. It resolves `$ref` schemas, arrays,
nullable unions (`type: [string, "null"]`), and required/optional fields, and
emits `serde` structs (`Debug, Clone, Serialize, Deserialize`). Operations
without a response schema keep the `Value` path.

Coverage: **15 models** (`Application`, `Environment`, `Deployment`, `Preview`,
`Bucket`, `BuildPlan`, `ManagedResource`, `Backup`, `DomainCertificate`,
`OrganizationRole`, `TokenSummary`, `TokenCreated`, `UsageReport`,
`UsageTotal`, `CurrentUsage`) and **31 typed methods** out of 337. Roles and
token responses gained schemas as part of this loop.

Verified with three SDK tests (a mock-server typed application list, role/token
deserialization) and a live smoke run against the control plane:

```
1 applications
- Siren (siren)
0 custom roles
```

`make ci` passes locally (370 tests, 3 SDK tests).

## Billing permission on usage (loop 507)

`billing:read` is now enforced instead of just living in the catalog. Manager,
developer, member, and finance roles get it by default; owners/admins have every
permission; viewers and restricted members do not. The usage report, live usage,
CSV export, and dashboard page filter to organizations where the caller has the
permission, and an explicit `?organization=` returns 403 without it.

Verified live with a throwaway user and token:

- custom role with `billing:read` → `/api/usage` and `/api/usage/current`
  **200**;
- replacing the permission set with `[]` → **403**;
- built-in `viewer` → **403**; built-in `developer` → **200**.

## Global maintenance triggers require admin (loop 508)

A sweep found write/trigger endpoints that only required any API token: backup
alerts, cache/queue/route/health samples, queue autoscale and alerts, route
alerts, certificate issue/remove, deployment and preview prunes, usage alerts
and digest, plus the control-plane metrics and scheduled-run reads. They now
call `require_platform_admin`; the scheduler paths call services directly and
are unaffected.

Verified with a viewer token: all sixteen endpoints returned **403** (previews
with a valid `older_than_days` body), while the admin token read `/api/metrics`
and `/api/scheduled-runs` with **200**. The throwaway user and token were
deleted.

## More typed SDK models (loop 509)

Organization, user, membership, and invitation responses gained schemas, taking
the generated client to **19 models / 35 typed methods** (from 15/31). Membership
embeds the `User` model; the generator resolves the nested `$ref`.

Verified with the extended SDK test and a live smoke run:

```
1 organizations
- Local (local)
3 users
3 members, 0 pending invitations
1 applications
- Siren (siren)
```

`make ci` passes locally.

## Helm OCI publish and read-back (loop 510)

`make chart-publish` packages the chart, pushes it to an OCI registry, and reads
the published tag back. Verified against the local Zot registry:

```sh
STRATUS_CHART_REGISTRY=127.0.0.1:5050/stratus make chart-publish
helm template stratus oci://127.0.0.1:5050/stratus/stratus --version 0.1.0 --plain-http
```

The push produced `stratus/stratus:0.1.0`, `helm show chart` and `helm template`
(5 Deployments) read it back, and the tag was deleted afterwards. The script
defaults to `ghcr.io/stratus/charts`, auto-enables `--plain-http` for localhost,
and leaves registry login/credentials to the operator. CI now also packages the
chart and checks the script syntax.

## Global route and alert reads require admin (loop 511)

The route table, wake history, traffic export, route alert history/states, and
queue alert states were readable by any API token. They now require platform
admin, matching the other global observability surfaces.

Verified with a viewer token: all six returned **403**, while the admin token
returned **200** for each. The throwaway user and token were deleted.

## Typed pending changes, domains, failed jobs (loop 512)

The staged-config, domain, and failed-job responses now have schemas, taking the
client to **23 models / 38 typed methods**. The pending-changes mock test now
asserts the typed summary, and the live smoke prints the model.

`make ci` passes locally.

## Local environment doctor (loop 513)

`make doctor` runs the resume checklist automatically: required tools, kube
context/API, the expected pods, leftover Jobs, the four port-forwards,
control-plane health, Siren staging/production/WebSocket URLs, free disk, the
`/tmp` binaries, and the tree's dirtiness/unpushed commits. Failures exit
non-zero; warnings do not.

Verified against the live environment: all checks passed (6 pods, no Jobs,
55432/56379/18084/18443 listening, health OK, staging/production 200, ws OK,
7 GB free).

## Cosign chart signing (loop 514)

`make chart-sign` signs the published chart tag with a local cosign key and
verifies it. Cosign needs `--use-signing-config=false --tlog-upload=false` to
keep signing local with the current release (the newer signing-config path
otherwise insists on a transparency log service).

Verified against the local Zot tag:

```sh
STRATUS_CHART_REGISTRY=127.0.0.1:5050/stratus \
STRATUS_COSIGN_KEY=dist/keys/cosign.key STRATUS_COSIGN_PASSWORD=... make chart-sign
```

Cosign pushed the signature to Zot and verified it against the public key.
Signing keys live under `dist/` (gitignored); the public transparency log and
CI keyless signing remain operator decisions.

## Pass handoff (loops 498-514)

Live state: staging/production **200**, `ws` **OK**, 6 pods at rest, 0 Jobs,
only `siren` and PR 7, no leftover roles/users/tokens. `make doctor` passes.
Tests **370** (control plane 235, secrets 10, SDK 3, operator 26, gateway 47,
domain 37, CLI 4, MCP 4, wake 4); MCP **274 tools**; Rust client **23 models /
38 typed methods**. Disk ~7.3 GB after removing build targets and scratch keys.
Remote HEAD before this handoff was `85afa8a`; the 16-commit batch is pushed
with this handoff. CI remains billing-blocked.

## Member directory and route CSV authorization (loop 515)

`GET /organizations/{organization}/members` had no access check: any token could
read the member names, emails, and roles of any organization by slug. It now
requires membership. The route-table CSV export also now requires platform admin
(its certificate CSV sibling already did).

Verified: a non-member token got **403**, the admin **200**, and a viewer
member **200** on the directory; the viewer got **403** and admin **200** on the
route CSV. The throwaway user and token were deleted.

## One-command local stack (loop 516)

`make dev` replaced the "documented but not started" stub. It creates
`.dev/env` with a generated dashboard password (reusing `/tmp/stratus-key` so
sealed values stay readable), starts any missing port-forwards, applies
migrations, starts the operator, then runs the control plane in the foreground
and waits for `/up`. `make dev-stop` stops exactly the processes and forwards it
started; the generated APP_KEY survives a stop.

Verified: `make dev` wrote `.dev/env`, reported "No pending migrations found",
started operator/control-plane, and served health plus Siren staging,
production, and WebSocket checks. `make dev-stop` left no processes or listeners
on `:8000`, and a second `make dev` came back healthy.

## Install preflight (loop 518)

`make preflight` checks a cluster before installing: kubectl/helm, kube context
and API, nodes and OS, StorageClasses/default class, IngressClass, CNPG and
cert-manager CRDs, and whether the credentials can create deployments.
Failures exit non-zero; optional prerequisites are warnings
(`STRATUS_PREFLIGHT_STRICT=1` promotes warnings).

Verified against the dev cluster: cluster, Linux node, default `standard`
StorageClass, cert-manager, and RBAC passed; CNPG and an IngressClass were
reported as warnings (expected on this OrbStack cluster).

## First-install runbook and chart TLS (loop 519)

`docs/12-first-install.md` now records the verified install path: k3s, CNPG,
cert-manager, preflight, image build/push, chart values, verification, upgrade,
rollback, teardown, and known gaps.

Rendering that runbook with `gateway.tls.enabled=true` exposed a chart bug: the
gateway's second `volumeMounts` entry was nested under the first, producing
invalid YAML. Fixed and verified with both the default and TLS-enabled renders.
The chart also installed with no dashboard password, which silently disables
the login gate; `secrets.dashboardPassword` is now required (Helm fails with a
clear message), and the README/install command includes it.

## Installer checks (loop 520)

`deploy/install/k3s.sh` gained `--check` (preflight only), a required
`STRATUS_DASHBOARD_PASSWORD`, preflight before the Helm install, and optional
image repository/tag overrides for the four components. Verified locally:
`--check` runs the preflight and exits 0, and the install path refuses to run
without the password.

## Pass handoff (loops 498-521)

Live: staging/production **200**, `ws` OK, 6–7 pods at rest, 0 Jobs, only `siren`
and PR 7; no leftover users/roles/tokens. `make doctor` passes; `make preflight`
reports 2 expected warnings (no CNPG/IngressClass on OrbStack). Tests **370**;
MCP **274 tools**; Rust client **32 models / 43 typed methods**; disk ~5.0 GB.
CI remains billing-blocked; `make ci` is the gate.

## SDK organization responses and search grants (loops 522-523)

Organization create/update now return the `Organization` model (45 typed
methods). Search previously filtered only by organization membership, so a
`restricted` member could discover application names, environments, resources,
buckets, and domains. It now filters applications through
`can_view_application`, which honors app/environment grants and token scope.

Verified live: the admin search for "siren" returned the application and
environments; a restricted member's search returned every section empty
(`total: 0`).

## Pass handoff (loops 522-531)

Added typed organization/application overviews (43 models / 46 methods), search
filtering by application grants, per-IP login throttling, `make doctor` dev-stack
state, ADR-0008, and the inventory refresh. Verified live: restricted search is
empty, login limits at 10 failures (429) and clears on success, admin search is
populated. `make ci` is green; release binary rebuilt and `make dev` restarted.
Tests 370; disk ~5.4 GB; tree clean; CI remains billing-blocked.

## Typed SDK responses for operations and environments (loops 532-541)

The generated Rust client grew from 43 models / 46 typed methods to **90
models / 85 typed methods** without changing any HTTP route. Added response
schemas and decode tests for: scheduled runs and the retention dry run; the
route table and wake history; route alert states, history, clears, sends, and
samples; certificate issue/remove; pause/resume/lock/unlock and pending
discard; maintenance status/enable; canary status/start/promote; one-off
command queueing, pod/event lists, scheduler run, and restart; deploy-hook
state; notification deliveries, test, and retry; environment doctor and cache
purge; application member updates; log-drain runs; health sampling; and the
route-alert test. Canary start now returns the same snake_case status object as
the canary read endpoint (the CLI already printed only its own input).

Verified live against the dev cluster: lock → unlock and pending discard
returned the typed shapes; maintenance enabled with a message and disabled
(204) cleanly; `true` ran as a one-off Job and was deleted (0 Jobs left);
pods/events/route table/wakes/alert history/doctor/deploy hook/notification
deliveries decoded in the smoke example; `POST /environments/health/sample`
returned `{"sampled":4}`. The release binary was rebuilt (3 m 51 s) and the
`make dev` stack restarted. `cargo clippy -D warnings` and
`cargo test --lib` (235) pass for the control plane; the generated client has
4 tests. Tests **371**; MCP **274 tools**; disk **5.1 GB** after the build.

## Every JSON response typed (loops 543-545)

The remaining 242 operations without response schemas were audited. 68 are
`204 No Content`, CSV, plain text, NDJSON, SQL dumps, or octet-stream
downloads and cannot return a JSON model; their OpenAPI responses now document
the real media type. Every operation that returns JSON gained a schema:

- **Resources:** databases (stats, tables, activity, parameters, extensions,
  slow queries, users, restores, maintenance), backups (start/schedule/clone/
  restore/verify/upload), caches (stats, keys, values, history, pattern deletes,
  auto-upsize), queues (scale hints, depth, history, alert states, autoscale
  changes), buckets (objects, presigns, copy, prefix deletes, previews), domains,
  and previews (database refresh, prune, webhook replies).
- **Environments and applications:** clone, variables/effective/pending with
  masked keys, variable and secret diffs, secrets promote, protection, registry,
  Reverb status/prune, failed-job retry/forget/purge, member grants, import
  preview/apply, and application duplication.
- **Organization and platform:** members, invitations, audit logs and
  subscriptions with delivery history, organization secrets, GitHub/GitLab/
  Bitbucket status/repositories/branches/detection, Forge/Heroku/Laravel Cloud
  previews, deployment compare/log search/durations, deploy actions, log sink,
  build-cache prune, secrets reseal, releases, and registry prune.
- **SCIM 2.0:** users, groups, list envelopes, and the service-provider config.

The client grew from **90 models / 85 typed methods** to **230 models / 260
typed methods** (337 operations; 68 still return `Value` because their endpoint has no
JSON body). `packages/api-client/rust/tests/client.rs` has a broad
decode test for the new shapes, and the smoke example reads live variables,
secrets, releases, maintenance, grants, and audit events. Control-plane code did
not change in these loops, so the release binary from loop 542 remains current.
Tests **372** (client 5); `make doctor` green; disk ~7 GB.

## API security and audit integrity (loops 546-560)

Three hardening surfaces shipped without touching the blocked install,
publishing, ACME, MySQL/SQS, cosign, multi-cluster, or multi-node items:

- **Per-token API rate limiting.** A fixed one-minute window stored on
  `api_tokens` (`window_started_at`, `window_count`) works across replicas.
  `STRATUS_API_RATE_LIMIT_PER_MINUTE` (chart `security.apiRateLimitPerMinute`,
  default 600, `0` disables) refuses extra calls with 429 and
  `Retry-After`/`X-RateLimit-*` headers; accepted calls carry the same limit
  headers. Unit tests cover window rollover, refusal, and fresh state.
- **Organization API IP allowlists.** `organizations.api_ip_allowlist` holds a
  comma-separated list of IPv4/IPv6 addresses and CIDR blocks; org-scoped
  tokens from other addresses get 403. Invalid entries are rejected on create
  and update; the parser tests IPv4, IPv6, zero prefixes, mixed families, and
  invalid input. Exposed through API, CLI (`--api-ip-allowlist`), MCP, and the
  organization form.
- **Tamper-evident audit checkpoints.** `audit_checkpoints` stores a chained
  SHA-256 digest of each range plus row counts. `POST /audit-logs/checkpoint`
  (admin) hashes new events; `GET /audit-logs/verify` (`audit:read`)
  recomputes the newest range and reports digest/count mismatches and
  uncheckpointed rows. A daily 03:02 task creates one, retention pruning drops
  checkpoints that would reference deleted rows, and CLI/MCP expose both.

Verified live after a release rebuild: an org-scoped token was refused from an
address outside the allowlist and accepted from one inside it; a checkpoint
verified, and changing a row made verification fail; a temporarily low rate
limit returned 429 with `Retry-After`. Tests **385**; MCP **276 tools**; SDK
**232 models / 271 typed methods**; `make doctor` green.

## Prometheus metrics and chart hardening (loops 561-568)

- **`/metrics`** now serves Prometheus text outside API auth (open inside the
  cluster; `STRATUS_METRICS_TOKEN`/`metrics.token` makes it bearer-only).
  It exposes applications, environments, previews, deployments by status, cache
memory/keys/clients and queue depth from the latest samples, the
  newest succeeded deployment timestamp, retained audit rows, the age and
  range of the newest audit checkpoint, the configured token rate limit,
  build info, and process HTTP counters (total, in-flight, status classes,
  duration sum/count). A middleware records every web and API response.
- **Operator PDBs:** environments with more than one replica (or an HPA) get a
  PodDisruptionBudget with `maxUnavailable: 1`; scaling back to one replica
  removes it. Verified by scaling staging to 2 and back.
- **Chart:** opt-in ServiceMonitor for the control plane and gateway, a
  Grafana dashboard ConfigMap, and PrometheusRule alerts (control plane or
  gateway down, 5xx ratios, stale audit checkpoint, no recent successful
  deployment, queue backlog), PDBs
  for multi-replica control plane/gateway/operator, opt-in NetworkPolicy for
  the control plane, a control-plane HPA, topology spread values, and seccomp
  `RuntimeDefault` on all three workloads.

Chart validation: `make chart-check` (lint + default/hardened/external/
second-release renders) passes, and `values.schema.json` types the main
values. Gateway and operator now have resource defaults, and the alert set
includes a missing-audit-checkpoint rule.

Verified live after a release rebuild: `/metrics` returned
`text/plain; version=0.0.4` with all series (`stratus_http_requests_total`,
`stratus_audit_checkpoint_age_seconds`, `stratus_api_rate_limit_per_minute`,
`stratus_build_info{version="0.1.0"}`, `stratus_queue_depth`, and the cache
gauges); `/api/metrics` still requires the admin token. `helm lint` passes; hardened `helm template` renders 3 PDBs, the
NetworkPolicy, and the HPA, and a server dry-run accepted them (only the CNPG
CRD is absent on this cluster). The metrics bearer guard was verified live:
401 without/with a wrong token, 200 with the configured one. Tests **387**;
disk ~10 GB after cleanup.

## CLI/MCP/dashboard parity (loops 583-586)

- The audit page now shows the newest integrity checkpoint (id, covered rows,
  age) with a CSRF-protected create form and a `?verify=1` report. Verified
  with a dashboard session: the page returned the checkpoint JSON, creating
  one advanced the id, and verify reported `ok: true` with two uncheckpointed
  rows.
- Token listings expose the per-minute window: `rate_limit_per_minute`,
  `rate_limit_used`, `rate_limit_remaining`, and `rate_limit_reset_seconds`
  in the API/OpenAPI model, the dashboard token rows, and the CLI `tokens`
  table (RATE column). Verified live (`2/600`).
- A dashboard **Platform metrics** page mirrors the Prometheus gauges and
  links to the audit verifier. Verified with a session: counts, checkpoint
  id, and the 600/minute limit rendered.
- CLI/MCP already covered metrics (`get_metrics`, `stratus metrics`), audit
  checkpoint/verify, and the organization IP allowlist, so no new commands
  were needed there.

## Build and tenant runtime isolation plumbing (loops 590-594)

- Build Jobs read `STRATUS_BUILD_RUNTIME_CLASS`; one-off command and scheduler
  Jobs read `STRATUS_TENANT_RUNTIME_CLASS`.
- The operator stamps `STRATUS_TENANT_RUNTIME_CLASS` on application,
  canary, queue, scheduler, and Reverb pods. Databases, caches, backups, and
  the wake proxy keep the default runtime.
- The chart exposes `isolation.buildRuntimeClass` and
  `isolation.tenantRuntimeClass`; install the gVisor/Kata runtime and its
  RuntimeClass separately.

Verified live with a `stratus-runc` RuntimeClass (handler `runc`, already
present in kind): the staging Deployment and a `true` command Job both showed
`runtimeClassName: stratus-runc`, staging stayed 200, and removing the env
vars made server-side apply clear the field (new pod on the default runtime).
Then gVisor itself was installed into the dev kind node: the verified
`gvisor.tar.bz2` (20261207.3) was copied in with `gvisor-bin/`, containerd
gained a `runsc` runtime stanza, and `RuntimeClass/gvisor` was created. A
probe pod reported `/proc/version` `4.19.0-gvisor`; with
`STRATUS_TENANT_RUNTIME_CLASS=gvisor`, a command Job and the staging app pod
both ran under gVisor while staging stayed **200**. The override was removed
afterward; gVisor remains installed for future validation. ADR-0003 is
Accepted (partial), with egress allowlists, quotas, and image verification
pending.

## BuildKit under gVisor (loop 597)

The in-cluster build path was exercised with the build Job on the sandbox
runtime (`STRATUS_BUILD_RUNTIME_CLASS=gvisor`). No code change was needed: the
existing privileged, rootless `moby/buildkit:rootless` Job runs under `runsc`.

Setup:

- A throwaway application (`gvisorprobe`) pointed `repository` at a tiny bare
  repository served by `git daemon` on the host
  (`git://host.docker.internal/tiny.git`), with `build_commands` overridden to
  create a stub binary so the build did not compile Siren.
- The control plane ran with `STRATUS_BUILD_RUNTIME_CLASS=gvisor`; the build
  base image was the local Zot copy of `stratus/rust:1.100-bookworm`.

Result:

- The Job pod carried `runtimeClassName: gvisor`; `cat /proc/version` inside
  the **build** container returned `Linux version 4.19.0-gvisor`.
- The clone init container ran, BuildKit pulled the base image from the HTTP
  registry, ran the generated Dockerfile, exported the image, and pushed layers
  plus manifest to Zot:
  `host.docker.internal:5050/gvisorprobe:manual-225@sha256:f8df73a0…`.
- `stratus-commit: 0467205b…` was recorded from the clone, and deployment 225
  advanced to `health_checking` with the image set.
- The registry reported the tag, the node pulled the image in 181 ms, and the
  deploy-command Job completed.
- The stub container then exited 0 (it does not serve HTTP), so the app pod
  looped; that is the fixture, not a build failure.

Cleanup: application deleted (CR, Deployment, Service, Jobs gone), the Zot
repository deleted, the git daemon stopped, and the runtime-class override
removed. Baseline restored: staging/production/HTTPS **200**, 0 Jobs, 6 pods.

One operational finding: the operator process had exited between the resume
check and the deploy, so the environment CR stayed unreconciled and
deployment 225 sat at `health_checking` with no Deployment. Restarting the
operator reconciled it immediately. Check `pgrep -fl stratus-operator` (or
`make doctor`) before diagnosing a stuck rollout.

## Tenant workload hardening (loop 598)

Tenant pods and Jobs no longer receive a Kubernetes API token, and the code
the platform runs (builds, one-off commands) is capped in CPU, memory, and
disk:

- `automountServiceAccountToken: false` on application Deployments (and their
  canary), queue workers, scheduler CronJobs, Reverb, command Jobs, and build
  Jobs. No tenant container can read a service-account token.
- Command Jobs add `runAsNonRoot` at the pod level and
  `allowPrivilegeEscalation: false` on the container.
- Build and command containers get requests and limits for CPU, memory, and
  ephemeral storage (`services/limits.rs`), defaulting to
  500m/1Gi/2Gi → 2/4Gi/10Gi for builds and 100m/128Mi/512Mi → 1/1Gi/5Gi for
  commands. Every value is overridable with `STRATUS_BUILD_*` /
  `STRATUS_COMMAND_*`; the chart exposes them as `isolation.build.*` and
  `isolation.commands.*`.

Verified live on kind:

- The staging Deployment rolled to the new template; the pod reports
  `automountServiceAccountToken: false`, `ls
  /var/run/secrets/kubernetes.io/serviceaccount` fails, and staging stayed
  **200**.
- A real in-cluster build (`hardenprobe`) ran with `automount=false` and the
  documented caps on both the clone and build containers; the image built,
  pushed, and the commit was recorded.
- A one-off command printed `uid=1000(app)` and the missing token directory,
  and completed.
- Ephemeral-storage enforcement was proven: with
  `STRATUS_COMMAND_EPHEMERAL_LIMIT=64Mi`, a command that wrote 400 MB was
  **evicted** — "Pod ephemeral local storage usage exceeds the total limit of
  containers 64Mi". The override was removed afterwards.

Cleanup: the probe application, its CR/workloads, command Jobs, and the Zot
repository were deleted; the git daemon was stopped. Baseline: 6 pods, 0 Jobs,
staging/production/HTTPS **200**.

Not covered by this loop: per-process (`pids`) limits need kubelet
configuration rather than a pod field, and egress allowlists need a
NetworkPolicy-capable CNI (kindnet does not enforce policies).

## ECR registry tokens (loop 599)

ECR logins are temporary: the password expires after 12 hours, so a static
dockerconfigjson stops working the next day. The control plane now fetches and
refreshes them itself.

- `PUT /api/environments/{env}/registry/ecr` takes `region`, `server`,
  `access_key_id`, `secret_access_key` (and an optional `session_token`),
  signs `GetAuthorizationToken` with SigV4 (service `ecr`), writes the
  dockerconfigjson Secret, attaches it as `imagePullSecrets`, and stores the
  keys in `<env>-ecr` with `stratus.dev/expires-at`.
- `maintenance:refresh-ecr [--dry-run]` and an hourly `:35` scheduled task
  refresh any environment whose token has less than two hours left, record
  `environment.registry_ecr_refreshed` / `..._refresh_failed`, and keep the
  last error on the Secret annotation.
- Deleting an application now deletes its `<env>-registry` and `<env>-ecr`
  Secrets, and the refresh removes secrets that outlived their environment
  instead of calling AWS for them.
- CLI `registry-ecr` and MCP `set_environment_registry_ecr`; OpenAPI and the
  generated Rust client cover the new operation (340 methods / 272 typed).

Verified with a local ECR stub (`STRATUS_ECR_ENDPOINT`) that checks the
SigV4 `Authorization` header and `X-Amz-Target`:

- Attaching credentials returned **200**, wrote `AWS:stub-ecr-password` into
  the dockerconfigjson Secret, set `<env>-ecr` labels/expiry, and attached
  `imagePullSecrets` to the CR.
- With the expiry forced 60 s out, `maintenance:refresh-ecr --dry-run` listed
  the environment without calling ECR; the real run made one stub call, moved
  `expires-at` forward, and audited `environment.registry_ecr_refreshed`.
- A stub rejection produced `failed` with the ECR message, stored
  `stratus.dev/last-error`, and audited the failure; the API returned **502**
  for provider failures and **422** for an invalid region.
- Deleting the application removed both registry Secrets. A hand-made secret
  for a nonexistent environment was reported as an orphan and deleted instead
  of triggering a call.

The dev environment is back on the normal control plane (no
`STRATUS_ECR_ENDPOINT`); a real AWS account was not needed for this loop.

## Tenant egress policies (loop 600)

Tenant pods can now be kept away from cloud metadata addresses with an
allow-list policy:

- `STRATUS_BLOCK_METADATA=true` (chart `isolation.egress.blockMetadata`)
  makes the operator apply a NetworkPolicy per environment selecting
  `stratus.dev/application` + `stratus.dev/environment`, and makes the
  control plane apply `stratus-build-egress` / `stratus-command-egress` for
  Job components.
- Rules: DNS to `kube-system` on 53/UDP and 53/TCP, then `0.0.0.0/0` except
  `169.254.0.0/16` (where metadata services answer). NetworkPolicy egress is an
  allow-list, so that is the only way to express "block link-local".
- Disabling removes the policies: the operator deletes the environment ones on
  the next reconcile, and the build/command path deletes its component policy.

Verified on kind:

- With the flag on, policies appeared for `staging`, `production`,
  `smoke`, and `siren-pr-7` with the expected selector, `policyTypes:
  [Egress]`, the two DNS rules, and the `0.0.0.0/0 except 169.254.0.0/16`
  rule; the staging pod matched the selector and staging stayed **200**.
- A one-off command created `stratus-command-egress` selecting
  `stratus.dev/component=command`.
- After removing the flag and restarting, the operator deleted the
  environment policies and the next command removed the command policy; no
  NetworkPolicy remained and staging/production stayed **200**.

**Enforcement caveat:** the dev cluster's CNI is kindnet, which ignores
NetworkPolicy. This loop verifies that the objects are created, select the
right pods, and are removed when disabled; it does not prove that
`169.254.169.254` becomes unreachable. That needs Calico/Cilium (or another
policy-capable CNI), tracked as the remaining egress item.

## Terraform provider acceptance (loop 601)

Go 1.27.5 (`brew install go`) and Terraform 1.17.3 (official SHA256-verified
release into `~/.local/bin`) were installed, and
`packages/terraform-provider` was scaffolded with
`terraform-plugin-framework` v1.19.0. It exposes `stratus_application` and
`stratus_environment` over the existing JSON:API.

The acceptance test runs real `terraform plan/apply/destroy` against this
cluster (`TF_ACC=1`, endpoint `http://127.0.0.1:8000`, the dev token):

- Created `Terraform Probe` (`tfprobe`) and `tfprobe-production`, checked
  `runtime = laravel-rust`, `id = tfprobe`, and that the environment host came
  back from the control plane.
- Updated the application branch to `release` and set `build_commands = true`;
  the environment branch updated in place.
- Destroyed both; the application list returned to just `siren`, and no
  `Environment` CR was left behind.

Unit tests cover the client (bearer token, request paths, API errors, list +
find) and pass without a cluster; `gofmt`, `go vet`, and `go test ./...` are
clean. CI gained a `terraform-provider` job.

### Managed resources (loop 602)

The provider gained `stratus_database`, `stratus_cache`, and `stratus_bucket`.
Managed databases update storage/extensions/retention/backup schedule/sleep/
pool/read replicas in place; caches update size/eviction/sleep; buckets update
endpoint/name/region/path-style/credentials. External databases and caches are
attach-only, which the API enforces.

The acceptance test now creates `tfprobe`, `tfprobe-production`, an external
database (`postgres://…@127.0.0.1:5432`), an external cache
(`redis://127.0.0.1:6379`), and a bucket, checks the parsed host/port and the
bucket defaults, then updates the branch and the bucket region and destroys
everything. **PASS** in 0.9 s; the app list returned to `siren`.

### Queues and environment import (loop 603)

`stratus_queue` creates worker queues (`environment`, `queue_name`, worker
bounds, fifo, keep_awake, alert depth, command) and updates the non-identity
fields in place. `stratus_environment` now implements `terraform import` with
`<application>/<environment>` because the API lists environments per
application.

The acceptance test creates the queue under `tfprobe-production`, checks
`queue_name = default`, `max_workers = 2`, and `keep_awake = false`, raises
`max_workers` to 3 in the update step, and then imports the environment with
`tfprobe/tfprobe-production` (`ImportStateVerify` compares every attribute).
**PASS** in 1.5 s; destroy removed the queue CR, its worker Deployment, and the
secrets, leaving only `siren`.

### Managed-resource import and the Go SBOM (loop 604)

Databases, caches, queues, and buckets now implement `terraform import` with
`<application>/<name>`; write-only attributes (`url`, bucket credentials) are
listed in `ImportStateVerifyIgnore` because the API never returns them.

The acceptance test imports all five resources after the update step
(environment, database, cache, queue, bucket) with `ImportStateVerify`, and
passes in 1.7 s.

`scripts/sbom.py` also scans every `go.sum` now: CycloneDX 1.5 with 711 Rust
crates plus **91 Go modules**, converting the `h1:` digest to a SHA-256 hex
hash. `terraform-plugin-framework` and `terraform-plugin-testing` appear with
`pkg:golang/...` purls.

### Data sources (loop 605)

`stratus_organization`, `stratus_application`, and `stratus_environment` read
existing records. The organization data source supplies the numeric id that
`stratus_application` requires, so a config can go from a slug to a created
application without hard-coding ids.

A new acceptance test reads `siren` and `staging` (creates nothing) and checks
the org id/name, the application runtime/organization, and the environment
branch/host: **PASS** in 0.4 s. It also caught a real wiring bug — the provider
set `ResourceData` but not `DataSourceData`, so every data source panicked with
a nil client. Both acceptance tests pass together (1.6 s + 0.4 s).

### Bundled Postgres install through CNPG (loop 633)

The local install harness now takes `STRATUS_INSTALL_POSTGRES=bundled`:
it installs CloudNativePG 1.31.0 (server-side apply for the oversized CRDs,
host-pull + `kind load` because in-node ghcr pulls stalled), and the chart
provisions a bundled `Cluster` instead of an external database.

The test found a real chart bug: the bundled `DATABASE_URL` used the username as
the password, but CNPG generates the owner password. The chart now generates a
`<release>-postgres-credentials` Secret (`username`/`password`) and passes it to
`bootstrap.initdb.secret`, so the URL and the server agree; the password is
preserved on upgrades via `lookup`.

Verified on the dev cluster:

| Check | Result |
|---|---|
| `helm install stratus-two` with bundled Postgres | release deployed |
| CNPG Cluster | `Cluster in healthy state`, 1/1 ready |
| Control plane | rolled out; `/api/health` `{"status":"ok","database":true,...}` |
| Migrations | 47 tables in the CNPG database, 0 organizations |
| Gateway `/healthz` | **200** |

Cleanup uninstalled the release, deleted the namespace, removed CNPG and its
CRDs, and dropped the cached images; the dev release stayed healthy. Zot and
BuildKit were not enabled (image pulls), so those remain untested in the
install path. Tests unchanged at 281 control-plane + 31 operator (423 total).

### Dedicated MySQL exporter user (loop 632)

The metrics sidecar no longer connects as root. The operator creates a
`<database>-exporter` Secret with a generated password and `init.sql`, mounts
the SQL at `/docker-entrypoint-initdb.d/20-exporter.sql`, and points
`mysqld-exporter` at `stratus_exporter`. The user receives `PROCESS`,
`REPLICATION CLIENT`, and `SELECT` on `performance_schema`.

Verified live on `mysql-exp`:

| Check | Result |
|---|---|
| Secret | `mysql-exp-exporter` with `password` + `init.sql` (CREATE USER/GRANT) |
| Pod | `mysql` + `exporter`, **2/2 Running** |
| Exporter scrape | `mysql_up 1`, args `--mysqld.username=stratus_exporter` |
| Grants | `SHOW PROCESSLIST` as the user; 330 rows from `performance_schema.global_status` |

The init file only runs on an empty data directory; databases created before
this change keep their old exporter configuration until recreated (or the user
is created manually). Tests unchanged at 281 control-plane + 31 operator
(423 total).

### Backup pod cleanup (loop 631)

Deleting a backup or a database left completed Job pods behind: deleting a Job
with background propagation can orphan its pod. The backups service now
removes pods by their `job-name` label after deleting the Job, for
`delete_for_database`, single-backup deletes, and verify Jobs.

Verified live: `pg-orphan` backup succeeded (1 pod), deleting the database
returned 204 and left **0** pods for the backup or database.

Tests unchanged at 281 control-plane + 31 operator (423 total).

### Local install smoke test (loop 629)

`scripts/install-local-release.sh` (also `make install-local`) builds the four
images from prebuilt Linux binaries, loads them into kind, and installs a
**second release** against external Postgres/Valkey with CNPG, Zot, and BuildKit
disabled. `deploy/images/local/*` are the prebuilt-binary Dockerfiles; the
binaries must be Linux builds (macOS Mach-O fails with an exec-format error),
so they are compiled in a `rust:1.100-bookworm` container with the target on the
SSD.

Verified on the dev cluster:

| Check | Result |
|---|---|
| `helm install stratus-two` | release deployed; control plane and gateway rolled out |
| Migrations | 80 ran; 47 tables in the `stratus_two` database |
| Gateway `/healthz` through a port-forward | **200** |
| Control plane `/api/health` with `Host: console.two.local` | **200** (the app rejects other hosts with 400) |
| `/` with the trusted host | **302** to the login |
| Dev release during the test | `/api/health` still **200** |

Cleanup uninstalled the release, deleted the namespace, and dropped
`stratus_two`. This does **not** exercise published images, CNPG/bundled
Postgres, Zot, BuildKit, or a fresh node; those remain the acceptance gaps.
Tests unchanged at 281 control-plane + 31 operator (423 total).

### Ralph deadline lets running work finish (loop 757)

Changed `--for` semantics: the wall-clock deadline now only gates starting a
new iteration. A loop already running is left alone and finishes; the harness
then stops instead of killing it. The per-iteration cap (`--timeout` /
`RALPH_TIMEOUT`, default 3600 s) still applies. `RALPH_MIN_REMAINING` now
defaults to 0 (was 300) so runs use the whole window; set it to keep a buffer.

Trade-off: a run can overshoot the deadline by up to one iteration cap.

Verified in a throwaway repo: a 3-second iteration finished after a 1-second
deadline (exit 0, no kill), fast iterations stopped at the deadline, and the
per-iteration timeout still exits 124.

### Ralph wall-clock mode (loop 756)

Added `--for <duration>` to `scripts/ralph.sh`: run iterations back-to-back
until the wall-clock deadline (`1h`, `90m`, `1h30m`, or seconds), each with
the remaining time as its cap (max `RALPH_TIMEOUT`, default 3600 s). Stops
starting new work under a 300 s reserve (`RALPH_MIN_REMAINING`) and reports a
deadline kill as a normal stop. The prompt now carries the minute budget.

Verified in a throwaway repo with fake opencode binaries: 4 iterations in a
6 s deadline, deadline kill mid-iteration (exit 0), no-commit stop (exit 1),
and fixed-iteration mode (2 of 2, exit 0). Duration parser covered `1h`,
`90m`, `1h30m`, raw seconds, and bad input.

### Ralph loop harness (loop 755)

Added `scripts/ralph.sh`: one fresh OpenCode session per loop, **3600 s per
iteration by default** (second positional argument or `RALPH_TIMEOUT`), stop
on a no-commit iteration, a dirty tree, a timeout, or a `.ralph-stop` file.
Documented in `docs/09` and the docs/08 bootstrap/candidate sections.

Verified with `bash -n`, an extracted timeout test (SIGTERM after 2 s, exit
124), and a no-commit dry run (`/usr/bin/true`, exit 1). No product code
changed.

### Verification index refresh (loop 754)

Regenerated `docs/19-verification-index.md` from the loop headings in this
file, covering the provider/install work through loop 753 with corrected line
numbers. The environment-variable total in `docs/17` was corrected to 213
(207 plus the three Zot and three BuildKit harness variables).

No code changed; docs were committed with the pass handoff.

### Terraform deployment and doctor data sources (loop 753)

Added `stratus_deployment` (lookup by id; image/digest/commit/status/triggered
by/timestamps/failure reason) and `stratus_environment_doctor` (status and
blocker/warning/info counts). Both are read-only and safe to use during plans.

Verified live in `TestAccDataSources`: deployment 249 resolved as
`succeeded` with an image, and the staging doctor returned a status without
errors; the existing organization/application/environment reads still passed.

### Terraform environment-secret data sources (loop 751)

Added `stratus_environment_variables` (a map of non-secret variables including
staged edits), `stratus_environment_secrets` (secret key names only), and
`stratus_organization_secrets` (shared key names only). The organization-secret
data source is tested after the secret resource so it resolves the newly
created key.

Verified live: the probe environment exposed an empty variable map and no
environment secret keys; the probe organization exposed
`TF_SHARED_SECRET`; the stack cleaned up and the dev release stayed healthy.

### Terraform `stratus_reverb` resource (loop 752)

Added `stratus_reverb` for managed WebSockets. It attaches by environment,
supports host/replicas/allowed origin hosts, reports enabled/host/ready
replicas/URL/image, updates in place, and detaches on destroy. The environment
must already have an image (the provider acceptance probe sets
`stratus/control-plane:local`).

Verified live in the acceptance stack: Terraform attached Reverb to the probe
environment with replica 1 and origin host `app.example.com`, read back
`enabled = true` with a derived host, and destroyed the stack. Pods and Jobs
returned to the dev baseline after cleanup.

### Terraform token and organization data sources (loop 750)

Added a `stratus_token` data source (lookup by name; exposes actor, scopes,
budget usage, client/IP/rate policy, expiry, and last client, never the
plaintext) and expanded `stratus_organization` to expose the same quotas,
alerts, retention, and API policy fields as the resource.

Verified live after the control-plane restart: the data sources resolved the
probe token and organization with the expected `read` scope, budget 10, quota
2, and API budget 100 while the resources existed; destroy cleaned the stack
and left 6 pods/0 Jobs.

### Terraform organization secret + cleanup (loop 749)

Added `stratus_organization_secret` for write-only shared organization secrets
(merge on create/update, key-presence read, delete on destroy, import as
`<organization>/<key>`). The live acceptance run exposed a real cleanup bug:
deleting an organization left `org-<slug>-secrets` behind. `Organization`
deletion now deletes that Secret after its applications are removed.

Verified live after rebuilding/restarting the control plane:

- Terraform created `TF_SHARED_SECRET`, rotated it on the second step, and
  imported the key; the probe organization was then destroyed.
- No `org-tfprobe-org-secrets` Secret, `tfprobe-org` row, or tfprobe
  app/domain/cluster/token rows remained; 0 Jobs, 6 pods.
- Provider/client tests and both acceptance tests passed.

### Terraform managed-resource data sources (loop 748)

Added read-only data sources for managed databases, caches, queues, and
buckets. They resolve by `application` + `name` and expose the specs,
endpoints, readiness, and policy fields (database engine/version/host/port/
retention/backup/pool/replicas, cache size/policy/host/port, queue workers/
command/alert depth, bucket endpoint/region/path style).

Verified live through the acceptance stack: each data source resolved the
probe external database/cache, queue, and bucket with the expected values;
destroy left 0 tfprobe applications/organizations and the dev stack returned
to 6 pods/0 Jobs.

### Terraform cluster, domain, and preview data sources (loop 747)

Added read-only data sources for registered clusters, custom domains, and
pull-request previews. `stratus_cluster` takes `name`; `stratus_domain` takes
`environment` and `hostname`; `stratus_preview` takes `application` and
`pull_request`. They expose the same metadata/status fields as their resource
counterparts.

Verified live in the acceptance stack: the data sources resolved the
`tfprobe-cluster` registration, `tfprobe.example.test` domain, and PR 99
preview while the resources existed; destroy cleaned all of them up and left 6
pods/0 Jobs. Provider/client unit tests and the live acceptance test passed
(11 tests total, including 2 acceptance tests).

### Terraform `stratus_organization` resource (loop 746)

The provider now manages tenants. `stratus_organization` creates name, slug,
resource quotas, rolling usage caps, webhook/email alerts, usage threshold,
export bucket, API IP allowlist, audit retention, and API request budget;
non-slug fields update in place and the organization imports by slug. Destroy
uses the API's no-force path, so an organization with applications is refused.

Verified live: Terraform created `tfprobe-org` with `max_applications = 2`, an
alert email, threshold 70, and budget 100; the second step raised
`max_applications` to 3; import/read matched; destroy removed the empty
organization. The organizations table had 0 `tfprobe-org` rows afterwards; no
tfprobe app/cluster rows remained and the dev stack returned to 6 pods/0 Jobs.

### Terraform `stratus_cluster` resource (loop 745)

The provider can register data-plane clusters. `stratus_cluster` takes name,
API URL, namespace, optional edge gateway URL/namespace, and a sensitive
kubeconfig; all fields replace the registration. It imports by name and
deletes the registration on destroy.

Verified live: Terraform registered `tfprobe-cluster` with the dev kubeconfig
and namespace `tfprobe-ns`, read it back with the default
`stratus-edge` namespace, imported it with `ImportStateVerify` (ignoring the
write-only kubeconfig), and destroyed it. The clusters table had 0
`tfprobe-cluster` rows afterwards; the dev stack returned to 6 pods/0 Jobs once
the probe environment and gateway rolls finished terminating.

### Terraform environment variables and secrets (loop 744)

The provider now manages individual environment configuration entries.
`stratus_environment_variable` merges a non-secret value, reads it back through
the audited reveal endpoint, imports as `<environment>/<key>`, and removes it
on destroy. `stratus_environment_secret` stores a write-only sensitive value,
checks key presence on read without exposing the value, and deletes the key on
destroy.

Verified live in the acceptance stack: `TF_PROBE_VAR=value-main` and
`TF_PROBE_SECRET=secret-main` were created, changed to their `release` values,
and the variable was imported with `ImportStateVerify`. Destroy left 0
tfprobe applications/environments/secrets; the dev stack returned to 6 pods
and 0 Jobs after the gateway rolls settled.

### Terraform `stratus_preview` resource (loop 743)

The provider now manages pull-request previews. `stratus_preview` takes
`application`, `pull_request`, branch, base environment, optional image/host,
database branching, replicas, scale-to-zero, and sleep timeout; `id` and
`status` are computed, and branch/host/image/scaling fields update in place.

Verified live through the full acceptance stack: Terraform created preview 99
under the probe environment (`pr-99.two.local`, `database_branch = false`),
then read it back with the preview id and status set; destroy removed the
preview and its environment. The database retained only Siren's existing PR 7
preview, with no tfprobe app/environment/domain/token rows. The dev stack
returned to 6 pods/0 Jobs after the gateway rolls settled.

### Terraform `stratus_token` resource (loop 742)

The provider now manages API tokens. `stratus_token` creates name, scopes,
actor, budget, approval policy, organization/application/environment
restrictions, allowed clients/IPs, and rate-limit override; it exposes the
plaintext token once as a sensitive computed value and updates policy fields
in place. Tokens cannot be imported because the API never returns the
plaintext again; destroy revokes them.

Verified against the live control plane:

- Client unit coverage for list/create/update/delete paths; `go vet` and all
  provider/client tests passed (9 unit + 2 acceptance).
- The live acceptance test created `tfprobe-token-main` (scopes `read`,
  budget 10, client pin, rate limit 5), renamed it to
  `tfprobe-token-release`, and destroyed it. The database had 0 leftover
  `tfprobe-token*` rows and 0 tfprobe applications; the dev stack stayed
  healthy (0 Jobs).

### Terraform application settings and import fix (loop 741)

`stratus_application` now manages the remaining application settings exposed by
the API: `notifications_url`, `notifications_email`,
`notifications_slack_url`, write-only sensitive `notifications_secret`,
`log_drain_url`, `root_directory`, `preview_database_branch`, `buildkit_addr`,
`traffic_alert_5xx`, and `wake_alert_ms`. The application data source exposes
the non-secret fields. Unset values clear the corresponding API field on
update; writes preserve write-only secrets that the API never returns.

The acceptance run also caught and fixed application import: the importer only
seeded `id`, while `Read` looks up by `slug`, so an imported application could
not be found. It now seeds both, and the acceptance test imports
`stratus_application.probe` with `ImportStateVerify` (ignoring the two
write-only secrets).

Verified live: `go vet`, provider/client tests (8 unit + 2 acceptance), the
full acceptance apply/update/import/destroy run with all settings set and
rotated, and the dev stack returned to 6 pods/0 Jobs.

### Terraform `stratus_domain` resource (loop 740)

The Terraform provider now manages custom environment domains. `stratus_domain`
takes `environment` and `hostname` (both replace on change), reports `id`,
`kind`, and `status`, imports with `<environment>/<hostname>`, and deletes
through the existing domain API (which also removes the hostname from the
environment).

Verified against the live control plane:

- Client unit coverage extended for listing and deleting domains; provider
  tests (7 unit + 2 acceptance) and `go vet` passed.
- The live acceptance test applied `tfprobe.example.test` under the probe
  environment (`kind=custom`, `status=active`), imported it with
  `tfprobe-production/tfprobe.example.test` (`ImportStateVerify`), and
  destroyed the stack. The database showed 0 domains / 0 tfprobe applications
  afterwards; the dev stack stayed healthy (0 Jobs, gateway rolled out cleanly).

### Terraform application approval webhook fields (loop 739)

The Go Terraform provider now manages the per-application approval webhook
fields added in loop 736. `stratus_application` gains `approval_webhook_url`
(in-place, unset clears and falls back to the organization webhook) and
write-only sensitive `approval_webhook_secret` (unset/empty clears the sealed
secret). The `stratus_application` data source exposes the URL; reads never
overwrite the secret because the API never returns it.

Verified against the live control plane:

- `go vet ./...` and `go test ./...` passed (7 unit tests + 2 acceptance tests,
  including new patch-construction tests for setting and clearing fields).
- The live acceptance test applied, updated, imported, and destroyed the full
  probe stack with the approval webhook URL/secret set and rotated.
- A manual `terraform apply` created `tfwhprobe`; the database showed the URL
  and a sealed `enc:v1:` secret. Changing both fields updated the URL and
  resealed the secret. `terraform destroy` removed the app (0 rows remained);
  0 Jobs, 6 pods on the dev stack.

### BuildKit in the local-image install (loop 738)

The local-image second-release harness now accepts `STRATUS_INSTALL_BUILDKIT=1`
(`STRATUS_INSTALL_BUILDKIT_IMAGE`/`STRATUS_INSTALL_BUILDKIT_PORT` override the
defaults): it reuses the image already present in the kind node (or loads it
from the host), enables the chart BuildKit Deployment, waits for rollout, and
runs `buildctl debug workers` through a port-forward.

This exposed a second real chart bug: the BuildKit pod CrashLooped with
`[rootlesskit:parent] error: failed to setup UID/GID map: newuidmap ...
operation not permitted`. The rootless image relies on file capabilities on
`newuidmap`/`newgidmap`, and the chart's `capabilities.drop: ["ALL"]` removed
the bounding capabilities they need. The chart now keeps `drop: ["ALL"]` and
adds back only `SETUID` and `SETGID`.

Verified on the dev cluster with registry and BuildKit together:

- `helm install stratus-two` rolled out control plane, gateway, registry, and
  BuildKit; `/api/health` returned `status: ok`, `/v2/_catalog` returned 200
  `{"repositories":[]}`, and `buildctl debug workers` listed one worker
  supporting all platforms.
- A scratch Dockerfile built through the release BuildKit
  (`buildctl build --output type=local`) copied `hello` into the output
  directory; the control plane printed
  `STRATUS_BUILDKIT_ADDR=tcp://stratus-two-buildkit:1234`.
- Cleanup uninstalled the release, deleted the namespace, dropped
  `stratus_two`, and removed staged images; the dev release stayed at 6 pods,
  0 Jobs, disk ~6.9 GB.

BuildKit now joins external Postgres, bundled CNPG, and the bundled Zot
registry in the local-image harness. Published images and a fresh host remain
the v0.1 acceptance gaps. Tests unchanged at 309 control-plane + 31 operator
(460 total).

### Zot registry in the local-image install (loop 737)

The local-image second-release harness now accepts `STRATUS_INSTALL_REGISTRY=1`
(`STRATUS_INSTALL_REGISTRY_IMAGE`/`STRATUS_INSTALL_REGISTRY_PORT` override the
defaults): it loads the Zot image into kind, enables the chart registry, waits
for its Deployment, and probes `/v2/_catalog` through a port-forward. This
exposed a real chart bug: the registry ConfigMap still carried a legacy
`distributions` key that Zot v2 rejects (`Config has invalid keys:
distributions`), so the registry pod CrashLooped. The chart now renders the
minimal v2 config (`storage.rootDirectory` + `http`).

Verified on the dev cluster:

- `helm install stratus-two` with the registry enabled rolled out the control
  plane, gateway, and registry; `/api/health` returned `{"status":"ok",
  "database":true,"organizations":0,...}`; the control plane printed
  `STRATUS_REGISTRY=stratus-two-registry:5000`.
- The registry pod reached 1/1 and `/v2/_catalog` returned **200**
  `{"repositories":[]}` (logged by Zot v2 as an HTTP 200). The second release
  database had 47 tables and 0 organizations.
- Cleanup uninstalled the release, deleted the namespace, dropped `stratus_two`,
  and removed the staged images; the dev release stayed healthy (6 pods, 0
  Jobs).

BuildKit remains outside this harness (its image is not present locally); CNPG
was verified in loop 633. The prebuilt Linux binaries in `stratus-linux-bin`
predate loops 735/736, so their embedded migrations end at `2027_03_17`; the
chart and registry behavior are independent. Tests unchanged at 309
control-plane + 31 operator (460 total).

### Per-application approval webhooks (loop 736)

Applications gained `approval_webhook_url` and a sealed
`approval_webhook_secret` (migration `2027_03_18`). Approval events
(`requested`/`decided`/`reminder`/`expired`) prefer the application override
and fall back to the organization webhook URL and per-organization secret;
reminders now use the organization secret too. `PATCH
/api/applications/{slug}` validates http(s) URLs, seals the secret, masks
audit changes, and never serializes it. The dashboard settings form, CLI
`app-update --approval-webhook-url/--approval-webhook-secret/
--clear-approval-webhook-secret`, MCP `update_application`, OpenAPI, TS
schema, and generated Rust client were updated.

Verified live on the dev stack after `migrate --force` (1 migration) and
restarting with the rebuilt binary:

- `PATCH` with `ftp://bad` returned **422**; setting a URL + secret returned
  **200** echoing the URL with no secret field; the application list showed the
  URL.
- A temporary `require_approval` agent token bound to `siren` calling
  `DELETE /api/tokens/999999` with confirm returned **202** approval 75. A
  local hook received `approval.requested` whose `X-Stratus-Signature` matched
  HMAC-SHA256 over the body with the application secret; human rejection fired
  `approval.decided` with a matching signature and **200**.
- Cleaned: temp token deleted (**204**), URL/secret cleared, probe delivery
  rows and approval 75 deleted, 0 approvals, 0 Jobs, health **200**.
- `npm run types:check`, `npm run build`, `cargo clippy --lib -D warnings`,
  `cargo fmt --check`, CLI/MCP `cargo check`, regenerated Rust client, and
  **309** control-plane tests passed.

### Per-delivery retry dashboard view (loop 735)

Platform admins can inspect and retry webhook deliveries across every
application at `/notifications` (linked from the dashboard header and the
platform metrics page). The page mirrors the cross-application API filters:
application, status (`delivered`/`failed`), event (exact or `prefix*`), last N
days, plus limit/offset pagination with total counts. Each row links to the
application's delivery log and posts to the existing retry endpoint with
`return_to=notifications` so success returns to the same view; a retryable row
creates a new delivery through the retrying log. Non-admins get 403 and
anonymous requests redirect to `/login`.

Verified live with a seeded failed probe delivery and a local hook:

- `/notifications?status=failed&application=siren&event=probe.*&days=1`
  returned only the probe (total 1), echoed the filters, and carried the retry
  form with a CSRF token; `limit=2&offset=0` returned total 11.
- Posting the retry form returned **302** `Location: /notifications`, the hook
  received the payload, and the new delivery row was `delivered` with response
  **200** while the original row stayed `failed`.
- The dashboard bundle included the `/notifications` link; an unauthenticated
  request redirected to `/login`. Probe rows were removed afterwards.
- `npm run types:check`, `npm run build`, `cargo clippy --lib -D warnings`,
  and **308** control-plane tests passed.

### Compaction preparation (loop 734)

Final live check before compaction: health/`/llms.txt`/MCP 200, 6 pods,
deployment 249, 0 Jobs/approvals, 7 tokens none expiring, disk 2.9 GB,
`kind-stratus`, tree clean at `f4b90a5`. docs/08 now carries the exact context
position (~749k), migration frontier (`2027_03_17`), live state, and resume
prompt. No code changed.

### Pass summary (loop 732)

`docs/34-pass-summary.md` condenses loops 638-731 into one page: shipped
features, verification numbers, open blockers, and resume steps. README links
it.

No code changed.

### Resume prompt (loop 731)

docs/08 gained a copy-paste resume prompt for the post-compaction session,
including the live state and the next candidates. No code changed.

### Decision log (loop 730)

`docs/33-decision-log.md` indexes the ADRs with status, code mapping, open
decisions, and the rules for superseding a decision.

No code changed.

### Final state (loop 729)

End of pass: CI/doctor green, health/`/llms.txt`/MCP 200, 6 pods, deployment
249, 0 Jobs, 0 approvals, disk 3.0 GB, tree clean. The handoff is ready for
compaction.

### Metrics and telemetry catalog (loop 728)

`docs/32-metrics-and-telemetry.md` lists scrapable endpoints, stored samples,
alerts and delivery channels, dashboard surfaces, logs, a spike-debug recipe,
retention, and cardinality guidance.

No code changed.

### Roadmap (loop 727)

`docs/31-roadmap.md` separates the shipped v0.1 surface from the v0.1 launch
blockers, v0.2 (publishing, Zot/BuildKit, HA, upgrade drill), v0.3 (second
runtime, load/cost work), v1.0 contracts, out-of-scope items, and the order in
which items get picked.

No code changed.

### Support matrix (loop 726)

`docs/30-support-matrix.md` states what is supported today (Laravel Rust only,
with the shared platform/agent features), what is planned per runtime, the
blocked infra items, out-of-scope work (billing, a Stratus-owned agent), and
the compatibility contracts.

No code changed.

### Final handoff state (loop 725)

The handoff again records the current context position (~734k), the loop
history, and the documentation set. No code changed.

### Troubleshooting guide (loop 724)

`docs/29-troubleshooting.md` maps symptoms to first checks and fixes across the
control plane, deployments, data plane, agents/approvals, usage/audit, and the
local build environment, with an escalation-data checklist.

No code changed.

### Upgrade guide (loop 723)

`docs/28-upgrade-guide.md` covers the upgrade order (control plane -> operator
-> gateway -> clients), forward-only migrations, compatibility notes (body
digests, confirm bypass removal, unknown slugs, pins, scope ladder), rollback,
agent upgrades, post-upgrade checks, and versioning policy.

No code changed.

### Release-candidate CI and live checks (loop 722)

`make ci` passed and `make doctor` passed on the release-candidate head.
Health/`/llms.txt`/MCP were 200; 6 pods (production auto-zeroed), 0 Jobs, 0
approvals; the fleet deployment list returned 249 `succeeded`; disk 3.1 GB;
tree clean.

### Retention and backup policy (loop 721)

`docs/27-data-retention-and-backups.md` documents control-plane retention
windows and jobs, tenant data/backups, the restore order (Postgres + sealing key
first), policy choices, and legal/operational notes.

No code changed.

### Security checklist (loop 720)

`docs/26-security-checklist.md` covers credentials/sealing, token policy,
approvals, edge/network, secrets/data/backups, webhooks, supply chain, audit and
incident response, and a pre-launch minimum.

No code changed.

### Autonomy ladder guide (loop 719)

`docs/25-autonomy-ladder.md` turns ADR-0010's L0-L4 into concrete tokens and
guardrails (scopes, bindings, pins, budgets, `require_approval`, webhooks,
rotation), with a selection table, anti-patterns, and a new-fleet checklist.

No code changed.

### FAQ (loop 718)

`docs/24-faq.md` answers the recurring questions: managed vs self-hosted, no
embedded agent, 428/202/409/429 meanings, agent decision bans, signed links,
spend metering, webhooks, HA/backup limits, rotation, scopes, and where the
agent docs live.

No code changed.

### Final handoff refresh (loop 717)

The handoff records the ~719k context position, the latest counts (360 REST
operations, 290 tools, 13 resources, 11 prompts, 261 schemas, 306 CLI
commands), deployment 249, and the refreshed documentation set. No code
changed.

### Launch checklist (loop 716)

`docs/23-launch-checklist.md` lists the v1.0 gate: images/supply chain,
install/upgrade, identity, delivery/data, agent fleet, operations,
documentation, and a final fresh-host acceptance run, separating done items
from the blocked ones (publishing, OIDC, host, HA, DNS credentials).

No code changed.

### Glossary (loop 715)

`docs/22-glossary.md` defines the platform vocabulary (tokens, digests,
approvals, effects, usage buckets, MCP profiles, retention, sealing, and more)
for new contributors and agents.

No code changed.

### Agent workflow cookbook (loop 714)

`docs/21-agent-workflow-cookbook.md` collects copy-paste recipes: token
provisioning, deploys, approval retries, human inbox actions, fleet usage,
denial/webhook investigation, webhook setup, token updates, rotation,
deployment approvals, MCP setup, and retention. README/docs/13 link it.

No code changed.

### Final validation after the deployment list (loop 713)

Doctor passed; health/`/llms.txt`/MCP 200; 6 pods (production auto-zeroed after
the doctor wake), 0 Jobs, 0 approvals; the fleet deployment list returned 249
`succeeded`; disk 3.0 GB.

### Cross-application deployment list (loop 712)

`GET /api/deployments` (platform admin) lists recent deployments across
applications with `status` and `application` filters; unknown application slugs
are 404. `stratus://deployments` and `review_deployments` expose the same view to
MCP agents for queued/failed triage.

Verified live: the list started at deployment 249, the succeeded/siren filter
held, an unknown app returned 404, and the MCP resource/prompt rendered.

### Testing and verification guide (loop 711)

`docs/20-testing-and-verification.md` documents the seven test layers, the
framework conventions (fakes, timestamps, model fields), the live loop harness,
fake listeners, common failure modes, committed gates, and what a good loop
record contains. README links it.

No code changed.

### Final compaction handoff (loop 710)

The handoff now states the real context position (~693k/1M), the exact 750k stop
rule, current counts, deployment 249, and the migration frontier. No code
changed.

### Client models and CLI command index (loop 709)

The interface reference now lists all 261 OpenAPI schema names and all 306 CLI
commands with descriptions, generated from the spec and `stratus --help`.

No code changed.

### Verification index (loop 708)

`docs/19-verification-index.md` indexes all 105 loop records in this file with
line numbers, linked from README. Generated, so it stays cheap to refresh.

No code changed.

### Release notes (loop 707)

`docs/18-release-notes.md` summarizes the fleet pass for humans: identity,
approvals, usage/cost/alerts, discovery, verification, compatibility breaks
(body-bound digests, confirm bypass removal, client/IP pins), and the remaining
non-agent blockers. README links it.

No code changed.

### Final live state audit (loop 706)

After the fleet work: doctor passed, health/`/llms.txt`/MCP were 200, staging's
latest deployment was 249 `succeeded`, no Jobs/approvals/queued deployments
existed, all 7 tokens were non-expiring, and disk was 4.7 GB on `kind-stratus`.

Note: `make doctor` probes the local app URL and can transiently wake
production (host `127.0.0.1`); scale-to-zero returns it to 0 replicas within
~20 seconds.

### Usage page environment and actor selectors (loop 705)

The usage page now exposes the filters added in loop 698: environment and actor
selectors in the form, carried into the API CSV link, built from environments
visible under the selected organization/application.

Verified live: `environment=staging&actor=agent` rendered only the
environment-scoped agent probe, excluded the human platform token, echoed both
filters, listed the environments, and an unknown environment returned 404.

### Compaction handoff refresh (loop 704)

docs/08 now describes the completed fleet surface (instead of listing it as
open work), the current live state (deployment 249, 6 pods, 0 jobs/approvals,
disk 3.7 GB), the migration frontier (`2027_03_17`), the 750k stop rule, and a
refreshed candidate list. docs/09 records the low-disk and leftover-deployment
lessons from this pass.

No code changed.

### Generated changelog (loop 703)

`CHANGELOG.md` is generated from the last 400 commits (7 dates) with loop
verification left in docs/07 and the handoff in docs/08. README links it.

No code changed.

### Fleet overview command (loop 702)

`stratus fleet [--days N]` prints one screen: requests split by agent/human,
tokens used, top client, pending approvals, usage spikes, and expiring tokens.
It combines `/usage/api`, `/approvals?status=pending`, `/usage/api/spikes`, and
`/tokens`; `--json` returns the same object.

Verified live: the table and JSON agreed (the request count moves between calls
because the CLI calls are themselves metered). Two leftover probe tokens were
removed during cleanup.

### Environments resource and review prompt (loop 701)

`stratus://environments` flattens each application's environments (app,
replicas, scale-to-zero, paused, scheduler), and `review_environments` asks for
a read-only summary of paused or zero-replica environments.

Verified over HTTP: the resource listed/read all three environments and the
prompt rendered.

### Final agent deploy and state validation (loop 700)

The final acceptance deploy used an agent token scoped to application siren and
environment staging: `stratus deploy staging --image siren:linux` reached
deployment 249 `succeeded`, `Host: staging.siren.local` returned 200, and
`/usage/api?environment=staging&actor=agent` attributed the 5 requests to
`final-e2e`.

`make doctor` passed, health/`/llms.txt`/MCP were 200, 6 pods ran with 0 Jobs,
0 approvals, no queued deployments, and production was back at 0 replicas. Disk
was 3.7 GB. The probe token and usage rows were removed.

### Generated environment-variable index (loop 699)

`docs/17-environment-variables.md` scans the source tree and lists all 207
`STRATUS_*`/integration variables grouped by area with the files that read
them. Key defaults stay in the interface reference.

No code changed.

### Environment and actor usage filters (loop 698)

Usage records now store the token's environment, and the report/series/spike
endpoints accept `environment` (slug) and `actor` (`human` or `agent`) in
addition to organization/application/token/client. CLI and MCP pass them
through; unknown environment slugs are 404.

Verified live with an agent token bound to staging: the agent filter returned
it, the human filter excluded it, the series counted its requests, and an
unknown environment returned 404.

### Generated interface reference (loop 697)

`docs/16-interface-reference.md` is generated from the OpenAPI spec and the
running MCP server: 360 REST operations, 290 tools, 11 resources, 9 prompts,
the MCP profile rules, agent environment variables, and CLI highlights.
README and docs/13 link it.

No code changed.

### Per-row decisions in the approval inbox (loop 696)

Each pending row now has Approve and Reject forms posting to the existing
session+CSRF web routes, so a reviewer can decide one item without opening the
detail page or selecting checkboxes. Bulk actions remain for batches.

The routes were exercised in loops 651/662; this loop is presentation only and
the built bundle contains the new controls.

### Cross-application delivery inspection (loop 695)

Webhook history can now be inspected globally:

- `GET /api/notifications` (platform admin) lists recent deliveries with
  `status`, `application`, `event` (exact or `prefix*`), and `limit`.
- CLI `notification-deliveries` and MCP `stratus://notifications` expose the
  same data; `review_webhook_failures` summarizes failures and points at the
  per-application retry without retrying automatically.

Verified live with seeded failed/delivered rows: the API and CLI returned only
the failed probe, the MCP resource included it, and the prompt rendered.

### Architecture and threat model (loop 694)

`docs/15-architecture-and-threat-model.md` documents the control/data planes,
the request path (including budgets, metering, and the effect gate ordering),
secrets at rest, the agent threat table, failure domains, and extension points.
README links it next to the fleet runbook.

No code changed.

### Full MCP approval loop (loop 693)

Acceptance for the agent-first loop over MCP:

- An `admin` agent token pinned to `stratus-mcp/*` called
  `delete_application` with `confirm: true`; the server returned
  `202 approval_required` with approval 74 and a body-bound digest.
- The agent's own approve attempt was rejected; a human approved it.
- The same MCP tool call with `_approval: 74` executed the delete (the target
  was absent, so the handler returned 404), consumed the approval, and wrote
  `approval.consumed` with the agent token as actor and the approved digest.

### Approval inbox application filter (loop 692)

The approvals page now carries the application filter alongside the status and
kind tabs: a selector built from applications the viewer may see, with the
active status/kind preserved in the form.

Verified live with an action approval for siren: the siren page contained it,
the `application=other` page did not, and the selector data/filter were echoed.

### Audit MCP resource and review prompt (loop 691)

`stratus://audit` returns the 50 most recent audit events, and `review_audit`
asks for a read-only summary of denials, failures, approval activity, and the
actors/clients involved (optional `limit` argument).

Verified over HTTP: the resource listed and returned 50 rows, and the prompt
with `limit=25` rendered the requested instruction.

### Per-organization webhook secrets (loop 690)

Webhook signing no longer has to share one platform secret:

- `organizations.webhook_secret` is sealed at rest, write-only in the API
  (`webhook_secret` on organization update, `null` clears), never serialized,
  and shown only indirectly through webhook tests/audits.
- Approval, reminder, budget, spike, token-expiry, and test deliveries use the
  organization secret when set, then fall back to `STRATUS_WEBHOOK_SECRET`.
- CLI `org-update --webhook-secret` and MCP `update_organization` accept it.

Verified live: a test event carried an HMAC matching the organization secret,
clearing the secret made the next event unsigned, and the CLI-set value was
stored sealed.

### Fleet runbook and ADR status (loop 689)

`docs/14-agent-fleet-operations.md` collects the operational model shipped in
loops 634-688: provisioning checklist, approval flow, monitoring surfaces,
webhook catalog, error → action table, retention, and known limits. The
ADR-0010 appendix maps each decision area to its implementation loops, and
README/docs/13 link the runbook.

No code changed; documentation only.

### Per-token IP allowlists (loop 688)

Tokens can be pinned to known egress addresses in addition to clients:

- `allowed_ips` holds comma-separated addresses/CIDRs; the middleware checks
  the caller's address before scopes and audits/presents
  `403 token_ip_not_allowed` on mismatch. `null` or empty accepts any address.
- Create/update accept it (CLI `--allowed-ips`), token rows show it, and MCP
  `update_token` can change it.

Verified live: a loopback-pinned token worked normally, a spoofed
`X-Real-IP` was rejected and audited, clearing the list restored access, and a
CLI-created token enforced the same rule.

### Handoff deploy and state checks (loop 687)

Final acceptance for this pass: an agent deploy token (application siren,
`allowed_clients=stratus-cli/*`, 50 requests) deployed staging with
`stratus deploy staging --image siren:linux`. Deployment 248 reached
`succeeded`, `Host: staging.siren.local` returned 200, and the usage report
attributed the 5 requests to `handoff-e2e`, actor `agent`, client
`stratus-cli/0.1.0`.

`make doctor` passed; control-plane health, `/llms.txt`, and MCP `/healthz`
were 200; 6 pods ran with 0 Jobs, 0 approvals, and no queued deployments;
production was scaled back to 0; disk was 9.3 GB. The probe token and its usage
rows were removed.

### Documentation refresh for the fleet features (loop 686)

README, `docs/10`, and the install runbook were stale after loops 650-685.
They now describe the agent-fleet surface (scopes, budgets, client pins,
body-bound approvals, human-only decisions, usage attribution/series/spikes,
retrying webhooks) and carry the current counts: 305 control-plane tests, 31
operator tests, 290 MCP tools, and the stdio + remote HTTP transports.

### Token and series MCP resources (loop 685)

Agents can inspect the fleet and its trends directly:

- `stratus://tokens` returns the token inventory (scopes, budgets, 24h/30d
  requests, last client, expiry) and `stratus://usage/api/series` returns the
  7-day daily series.
- `review_token_hygiene` asks for unused/stale/expiring tokens, client pins,
  and approval requirements, explicitly without revoking or changing anything.

Verified over HTTP: both resources listed and read, the inventory carried
request counts, the series had seven points, and the prompt rendered the
read-only instruction.

### Budget and spike alerts use the delivery log (loop 684)

Organization API-budget warnings and usage-spike alerts previously made one
best-effort POST. They now go through `notifications::application_event`, so
they retry three times with backoff, appear in the delivery history, and audit
the attempt count and delivery id.

Verified live with the flaky listener (500, 500, 200): a 2-request budget at
50% was posted three times, the app_budget delivery row ended delivered with
attempts=3, and the audit carried the attempt count.

### Approval inbox kind links (loop 683)

The approval page now exposes the kind filter added in loop 675: an
All kinds / Deployments / Actions row that preserves the current status tab
in its links.

Verified live with one action and one deployment approval: the action page
contained only `kind=action` rows and the deployment page only
`kind=deployment` rows.

### Audit subscription client filters (loop 682)

Audit webhooks can route by client as well as action and actor:

- `audit_subscriptions.clients` holds comma-separated client patterns
  (`*`, exact names, or prefixes); empty/`*` matches every client, and a
  filtered subscription does not match events without a client.
- Create/update accept `clients`, list rows show it, and CLI
  `audit-subscription-create/update --clients` plus MCP tools expose it.

Verified live: a subscription limited to `probe-client/*` delivered a
`token.created` event from that client and skipped the same action from
`other-client/1.0`.

### Usage page application selector (loop 681)

The dashboard usage page can now focus on one application:

- `/usage?application=<slug>&organization=<slug>&days=N` filters the API
  attribution report, the daily series, and the per-token table; the selector
  is built from applications visible in the chosen organization.
- CSV links carry both filters; an unknown slug returns 404.

Verified live: the page data for `application=siren` contained only the
siren-scoped probe token, its series showed the two requests, the applications
list included siren, and an unknown slug returned 404.

### Usage filters by application (loop 680)

Attribution can be narrowed to one application:

- `/usage/api`, `/usage/api/series` (+ CSV), and `/usage/api/spikes` (+ CSV)
  accept `application` (slug); tokens bound to that application are selected,
  unbound/platform tokens are excluded, and an unknown slug is `404`.
- CLI usage-api/series/spikes and MCP get_api_usage/series/spikes accept it.

Verified live: a token scoped to siren produced rows under
`application=siren` and excluded the platform token; the series and CSV
matched; CLI and MCP returned the probe token.

### Notification delivery retention (loop 679)

Webhook history also grew without bound. `notifications:prune` deletes
`notification_deliveries` older than `STRATUS_NOTIFICATION_RETENTION_DAYS`
(default 30), runs daily at 04:15, supports `--dry-run`/`--older-than-days`,
and audits `notification.pruned`.

Verified live: a 40-day-old delivery was counted by the dry run, removed by the
real run, the same-day delivery survived, and the audit recorded the count.

### Usage series and spike CSV exports (loop 678)

Fleet reporting can leave the UI:

- `/api/usage/api/series/export` and `/api/usage/api/spikes/export` return
  `date,requests` and the spike columns as CSV, using the same filters as the
  JSON endpoints.
- CLI `usage-api-series --output` and `usage-api-spikes --output` write the
  same CSV locally.

Verified live: the series export had one header plus seven daily rows matching
the JSON series, and the spikes export returned its header.

### Usage bucket retention (loop 677)

Hourly resource and API buckets grew without bound. `usage:prune` now deletes
both tables past `STRATUS_USAGE_RETENTION_DAYS` (default 90) and runs daily at
04:10; `--dry-run` and `--older-than-days` are available, and each real run
audits `usage.pruned` with both counts.

Verified live: a 100-day-old resource bucket and API bucket were counted by the
dry run, removed by the real run, the current-day API rows were untouched, and
the audit row recorded the counts.

### Token updates (loop 676)

Tokens can now be adjusted without rotating the secret:

- `PATCH /api/tokens/{id}` changes name, scopes, lifetime budget (reset to 0),
  `require_approval`, `allowed_clients`, `rate_limit_override`, and expiry
  (`expires_in_days: null` clears it). Actor and scope bindings stay immutable.
- Every change audits `token.updated`; CLI `token-update` and MCP
  `update_token` expose it.

Verified live: an agent read/5 token became admin/10 with approval required, a
client pin, a 3/min limit, and a two-day expiry; the pin rejected another
client, a destructive call returned 202 (action approvals need the admin
capability), and CLI/MCP further updates landed.

### Approval kind and application filters (loop 675)

The approval queue can be narrowed to what a reviewer is looking at:

- `/api/approvals` accepts `kind` (`deployment` or `action`) and `application`
  (slug), in addition to status/subject/pagination.
- Rows now include `kind`; the dashboard shows a small kind badge, and CLI
  `approvals --kind --application` plus MCP `list_approvals` accept both.

Verified live with one action and one deployment approval for the same
application: each kind filter returned only its own rows and excluded the
other, and CLI/MCP matched.

### Audit client column and filter (loop 674)

Self-reported clients were merged into audit metadata; they are now a column:

- `audit_logs.client` is written from `X-Stratus-Client` on every audit row
  (metadata still carries it), and `/api/audit-logs` accepts `client` with the
  same exact-or-`*` matching as the other filters.
- CSV export includes the column; CLI `audit --client` and MCP
  `list_audit_logs` accept it.

Verified live: a token created with `X-Stratus-Client: acme-bot/2.0` was found
through the API, CSV, CLI, and MCP filters, and every returned row carried the
client.

### CLI stops on a deployment awaiting approval (loop 673)

`stratus deploy` used to poll a queued deployment forever when staging required
approval. It now recognizes `awaiting_approval`, prints the approval id and a
pointer to the signed link, and returns instead of waiting; the deploy starts
when a human approves.

Verified live with staging in approval mode: the agent deploy returned in under
15 seconds with the approval message, a human approved, and the same deployment
reached `succeeded`; the flag and probe credential were then removed.

### Dashboard fleet card (loop 672)

The landing page now surfaces the agent fleet:

- A three-column card shows 24h API requests split by agent/human, active
  tokens and the top client, and the current spike count, linking to `/usage`.
- The handler reuses `api_usage::report(1, ...)` and `spikes()` so the numbers
  match the usage page and API.

Verified live: after two agent requests the dashboard data reported
`agent_requests >= 2`, the split summed to the total, and tokens/clients were
populated.

### Webhook validation and test delivery (loop 671)

Organization webhooks are now verifiable before they matter:

- Create/update reject `notification_url` values that are not absolute
  `http(s)` URLs with `422`.
- `POST /api/organizations/{org}/webhook-test` sends `organization.test`
  through the retrying delivery log and returns `delivered`, status, attempts,
  and delivery id; CLI `org-webhook-test` and MCP
  `test_organization_webhook` use it. No URL configured is a clear `422`.

Verified live: `ftp://…` was rejected, a valid listener received
`organization.test` on the first attempt, CLI and MCP reported delivered, and
clearing the URL produced the 422 guidance.

### Token expiry alerts for fleets (loop 670)

Expiry alerts were email-only and skipped tokens without a user, which is most
agent credentials. They now also reach the organization webhook:

- Tokens expiring inside `STRATUS_TOKEN_EXPIRY_ALERT_DAYS` (default 7) send
  `token.expiry_alert` with id, name, actor, expiry, and days left through the
  retrying delivery log; email still goes to the owning user when set.
- The organization is resolved from the token, its application, or its
  environment; a 24-hour audit cooldown prevents repeats.
- `tokens:expiry-alerts` runs the check on demand.

Verified live: an application-scoped agent token expiring in one day produced
one webhook with the right token id, a delivered row, and a channels audit; a
second run sent nothing.

### Deployment approval end to end (loop 669)

The deployment-approval path was exercised with an agent token:

- Staging was set to `requireApproval`. An agent `deploy` token queued
  deployment 244, which returned `awaiting_approval` and stayed `queued` with
  no `approved_at`.
- A pending deployment approval (id 65) appeared for the deployment digest;
  the agent's attempt to decide it was rejected (client binding blocked the
  headerless curl before the decision check).
- A human approved; the deployment reached `succeeded` and the staging rollout
  completed.
- Staging's flag was reset to false and the probe token/approval were removed.

### Body-bound action approvals (loop 668)

Action digests previously covered only the method and path, so an approval for
one payload could authorize another request to the same endpoint. The digest
now includes the raw body bytes:

- Approval-required agents have their body buffered before the digest is
  computed; the same bytes are preserved for the handler on retry.
- Creating an approval and comparing a retry both use
  `sha256(method|path|body)`. A different payload gets `409 approval_mismatch`;
  distinct payloads create distinct pending approvals.
- Requests without a body keep the old shape with an empty body component.

Verified live: `POST /metrics/prune {"older_than_days":365}` produced an
approval; retrying with `30` was rejected as a mismatch, retrying with the
approved body executed and consumed it, and two different payloads created two
approvals.

### Audit approved-action execution (loop 667)

Using a one-shot approval now leaves a trace beyond `consumed_at`:

- `approvals::consume` writes `approval.consumed` with the kind, digest,
  subject, and deciding actor.
- The middleware scopes that write to the executing token's actor, so the row
  names the credential that actually ran the action, not a generic `api`.

Verified live: an agent token retried an approved delete with
`X-Stratus-Approval`; the handler returned 404 for the missing target, the
approval was consumed, and the audit row named the agent token with the same
digest the human approved.

### Retrying approved actions from the CLI and MCP (loop 666)

A `202 approval_required` used to leave agents to construct the retry by hand:

- CLI has a global `--approval <id>` (or `STRATUS_APPROVAL`), forwarded as
  `X-Stratus-Approval` on every request. A 202 now fails with a message that
  names the approval id and the exact retry flag.
- MCP tools accept `_approval` in their arguments; the server strips it from
  the tool input and attaches the header for that call.
- The dashboard and signed links are unchanged.
- Verification exposed a bypass: `X-Stratus-Confirm: true` skipped
  `require_approval` entirely. The gate now requires an approved request
  regardless of confirmation, and the CLI treats `202` as an error instead of
  reporting a delete as done.

Verified live: an agent token hit 202 (including with a confirm header), a
human approved, and the same CLI command with `--approval` executed; the MCP
tool with `_approval` consumed a second approved request.

### Daily API usage series (loop 665)

Fleet trends are now queryable and visible:

- `GET /api/usage/api/series?days=30[&organization=&token=&client=]` returns
  zero-filled UTC-day buckets; the sum matches the attribution report for the
  same filters, give or take the report request itself (metered before it
  runs).
- The dashboard `/usage` page renders the same series as a simple bar row
  above the per-token table.
- CLI `usage-api-series` and MCP `get_api_usage_series` read the endpoint.

Verified live: seven buckets started at UTC midnight, their total matched the
7-day report within its own metered request, a token and a client filter each
showed the two probe requests on the current day, and the dashboard data
carried the series.

### Approval reminders for every approval (loop 664)

Reminders previously covered only queued deployments and only email. They now
cover every pending approval (deployment and action) over webhook and email:

- `approvals:remind` and the daily schedule scan approvals older than
  `STRATUS_APPROVAL_REMINDER_HOURS` (default 12), skip expired ones, and send
  `approval.reminder` to the organization webhook through the retrying
  delivery log, plus email to the application/org address when set.
- A 24-hour `approval.reminder` audit row keyed to the approval id suppresses
  repeats; metadata names the channels and delivery id.

Verified live: a backdated action approval produced one reminder webhook with
the signed `/a/{id}` link, a delivered `approval.reminder` row, and an audit
row; a second run sent nothing.

### Per-token rate limits (loop 663)

Fleet fairness no longer depends on one platform-wide window:

- A token can carry `rate_limit_override` (API/CLI `--rate-limit`); the
  middleware uses it instead of `STRATUS_API_RATE_LIMIT_PER_MINUTE`, while
  `null` keeps the default. Token rows show both the override and the
  effective window.
- The limiter still stores one fixed window per token, so it works across
  replicas.

Verified live: a token with a 2/minute override passed two calls, refused the
third with `429` and `x-ratelimit-limit: 2`, while a sibling token without an
override kept the platform default and passed all three.

### Agents cannot decide approvals (loop 662)

An admin-scope agent token could previously call the approval decision routes
itself, defeating the point of `require_approval`. The API now blocks it:

- `/approvals/{id}/approve|reject|amend|ask`, `/approvals/bulk`, and
  `/deployments/{id}/approve|reject` return `403 agent_cannot_decide` for
  `actor=agent` tokens and audit `token.decision_blocked`.
- Human tokens and the signed `/a/{id}` email links are unaffected; the
  decision remains a human action bound to the digest.
- `tokens::is_decision_path` is a pure, tested classifier.

Verified live: an agent admin token got 403 on single, bulk, and deployment
approve; the attempts were audited; a human token approved the same request;
and a signed link without a session approved a second one as `approval-link`.

### Siren end-to-end with an agent deploy token (loop 661)

The Siren acceptance path was rerun through the agent-first interface rather
than a human token:

- Created an `agent` token with the `deploy` scope, application `siren`,
  `allowed_clients=stratus-cli/*`, and a 50-request budget. A headerless curl
  got `403 client_not_allowed`.
- `stratus deploy staging --image siren:linux` with that token queued
  deployment 243, followed it through health checks, and reached `succeeded`
  in ~22 seconds; the staging pod rolled out and `Host: staging.siren.local`
  returned `200` through the gateway.
- `GET /api/usage/api?days=1` attributed all 13 requests to
  `siren-agent-e2e`, actor `agent`, client `stratus-cli/0.1.0`.

No code changed; this is the regression check that the new scopes, client
binding, metering, and deploy path do not break the dogfood fixture.

### Approval webhooks use the retrying delivery log (loop 660)

Approval webhooks no longer make a single best-effort POST:

- `approval.requested`/`decided`/`expired` deliveries go through the same
  `NotificationDelivery` path as deployment notifications: three attempts with
  backoff, a stored payload, response code, and error.
- Every delivery appears in the application's notification history, so the
  existing retry endpoint can redeliver it. Audit rows now include `attempts`
  and `delivery_id`.
- `X-Stratus-Event` is sent on every delivery (previously only when a signing
  secret existed).

Verified live with a listener that returned 500, 500, then 200: the approval
webhook was posted three times with the matching approval id, the delivery row
ended `delivered` with `attempts=3` and `response_code=200`, and the audit
metadata recorded the retry count.

### Token inventory with request counts (loop 659)

The token fleet view now answers "is this credential actually used?":

- `/api/tokens`, the dashboard `/tokens` page, and the CSV export attach
  `requests_24h` and `requests_30d`, computed from one pass over the usage
  buckets.
- The CSV also gained its missing `allowed_clients` column.
- CLI `tokens` prints a `24H/30D` column next to budget and rate-limit state.

Verified live: a fresh token made three requests and the API, CSV, CLI, and
dashboard page all reported 3/24h and 3/30d for it.

### MCP fleet usage resources (loop 658)

Agents can now read fleet usage without composing tool calls:

- `stratus://usage/api` returns the 7-day per-token/client report and
  `stratus://usage/api/spikes` returns current spikes.
- The `review_fleet_usage` prompt asks for total requests, top tokens and
  clients with shares, the agent/human split, and spikes above 3x, explicitly
  read-only (no budget, scope, or approval changes).
- Prompt numeric arguments are parsed from strings, so `days` works the way
  MCP clients send it (this also fixes `inspect_usage` and preview numbers).

Verified over HTTP: `resources/list` included both URIs, each read returned
the expected JSON, and `review_fleet_usage` with `days=30` produced the 30-day
read-only instruction.

### Organization API budget warnings (loop 657)

Spend safety now warns before the 429:

- When an org-scoped token pushes `api_requests_used` past
  `usage_alert_threshold` percent of `api_request_budget`, the organization's
  `notification_url` receives `organization.api_budget` with used, limit,
  percent, and reset time. The payload is signed with
  `STRATUS_WEBHOOK_SECRET` when set.
- `organizations.api_requests_alerted_at` holds a once-per-window marker;
  raising or changing the budget resets the window and the marker.
- Warning and delivery outcomes are audited as
  `organization.api_budget_warning` / `_delivered` / `_failed`.

Verified live: with a 4-request budget and a 50% threshold, request 2
delivered one warning (used=2), requests 3 and 4 did not repeat it, and
raising the budget to 10 started a fresh window that warned again at 5/10.

### Approval inbox filters and pagination (loop 656)

The approvals list is now a queue that scales:

- `GET /api/approvals` accepts `status`, `subject`, `limit` (default 50, max
  200), and `offset`; visibility is still checked per row.
- The dashboard `/approvals` page gets status tabs with counts (pending,
  approved, rejected, amended, expired, all), keeps the same pagination, and
  preserves the checkbox/bulk actions.
- CLI `approvals --status pending --limit 20` and the MCP `list_approvals`
  tool (now with limit/offset) use the same query.

Verified live: three pending approvals and one rejected approval produced
counts, `?status=pending` listed only pending rows, `limit=1` returned one,
and the CLI/MCP filters matched the API.

### Usage page organization scoping (loop 655)

The `/usage` dashboard page previously rendered the API attribution report for
every organization regardless of `billing:read` visibility. It now resolves
the organization filter and permitted set once:

- Both the resource report and the per-token API report use the same
  `scope()` helper, so a user restricted to one organization cannot see
  another organization's tokens or requests.
- The page takes an `organization` query parameter, shows a selector built
  from the visible organizations, and carries the filter into both CSV links.
- `/api/usage`, `/api/usage/current`, `/api/usage/api`, and
  `/api/usage/api/spikes` share the helper, removing four copies of the
  authorization logic.

Verified live: a second organization with one token produced a report visible
under `?organization=probe-usage`, absent from `?organization=local`, and the
dashboard pages matched; the selector rendered "All organizations".

### Token client binding (loop 654)

Tokens can now be pinned to the clients allowed to use them:

- `allowed_clients` on a token is a comma-separated list; `stratus-cli/*`
  (or any trailing `*`) matches a prefix, otherwise the client must match
  exactly. `null`/empty accepts any client, including calls without the
  header.
- When a token has a list, a request from another (or missing) client gets
  `403 client_not_allowed`, and the rejection is audited as
  `token.client_rejected` with the presented and allowed clients.
- Token create (API/CLI `--allowed-clients`) stores the list; token rows and
  CSV exports show it, and the OpenAPI schema includes the field.

Verified live: a token pinned to `stratus-cli/*` accepted a request carrying
`X-Stratus-Client: stratus-cli/0.1.0`, rejected the same call with
`stratus-mcp/0.1.0` and with no header (403), and the rejection appeared in
the audit log.

### API usage spike alerts (loop 653)

Attribution now watches the fleet:

- `GET /api/usage/api/spikes` lists tokens whose last 24 hours are at least
  `STRATUS_API_USAGE_SPIKE_FACTOR` (default 3) times their prior 7-day daily
  average, with at least `STRATUS_API_USAGE_SPIKE_MIN_REQUESTS` (default 50)
  requests and an existing baseline (a brand-new token does not alert).
- `usage:api-spikes` (hourly at :20) groups spikes per organization, POSTs
  `api_usage.spike` to `notification_url` with the top tokens, and signs it
  with `STRATUS_WEBHOOK_SECRET` when set. A 24-hour audit-based cooldown keeps
  it to one webhook per organization per day; outcomes are audited as
  `api_usage.spike_sent` / `api_usage.spike_failed`.
- CLI `usage-api-spikes` and MCP `get_api_usage_spikes` read the same report.

Verified live: an application-scoped token with seeded 5/day baseline sent 60
requests; the report showed it at ~12x baseline, the console command delivered
one `api_usage.spike` webhook to a local listener with the token's 24h volume
and baseline, a second run was suppressed by the cooldown, and CLI/MCP
returned the same row.

### Approval webhooks (loop 652)

Approvals now leave the platform instead of only emailing:

- When an approval is requested (`approval.requested`), decided
  (`approval.decided`), or expires (`approval.expired`), the organization's
  `notification_url` receives a JSON webhook. Delivery is fire-and-forget
  (`laravel::task::spawn`), so a slow webhook cannot delay the API response.
- Payload: `{"event", "approval": {id, kind, subject, summary, digest, status,
  requested_by, expires_at, decided_by, decision_note, url}}` where `url` is
  the signed no-login decision link. Headers `X-Stratus-Event` and
  `X-Stratus-Approval` identify the delivery.
- If `STRATUS_APPROVAL_WEBHOOK_SECRET` is set, the body is signed with
  `X-Stratus-Signature: sha256=...`. Delivery outcomes are audited as
  `approval.webhook_delivered` / `approval.webhook_failed`.
- Only approvals tied to an application (directly or through an environment)
  resolve an organization and therefore a webhook.

Verified live: an application-scoped agent requested an approval and a local
listener received `approval.requested` with the matching id, digest, and
signed `/a/{id}` URL; approving it produced `approval.decided` with status
`approved` and the deciding actor, and both deliveries were audited.

### Bulk approval decisions (loop 651)

The approval inbox is now a working queue rather than a list:

- `POST /api/approvals/bulk` takes `{"ids":[...],"decision":"approve|reject",
  "note"?:...}`. Every id is checked independently (`can_decide`), so a
  non-pending row, missing id, or unauthorized id is reported in `skipped`
  and does not abort the rest.
- Deployment approvals route through the same digest/expiry checks as a
  single decision; action approvals reuse the existing decide path and audit
  event. An unknown decision returns `422 invalid_decision`.
- `/api/approvals` POSTs require the `admin` capability (agents cannot bulk
  approve with a deploy credential).
- The dashboard `/approvals` page gets checkboxes, "Approve selected" /
  "Reject selected", and a fetched `X-CSRF-TOKEN` POST; CLI
  `approval-bulk <ids> <decision>` and MCP `bulk_decide_approvals` use the
  same endpoint.

Verified live: three agent action approvals bulk-rejected with no skips, an
invalid decision returned 422, two more were bulk-approved via the CLI, the
MCP tool approved one and reported a missing id as skipped, and two dashboard
decisions via session + CSRF header landed as rejected.

### API usage attribution per token and client (loop 650)

Every admitted bearer-token request now increments an hourly
`api_usage_records` bucket keyed by token, `X-Stratus-Client`, and actor kind.
Metering failures never fail the request, and `STRATUS_API_USAGE_METERING=0`
turns it off. `STRATUS_API_COST_MICROS_PER_1K_REQUESTS` (micro-USD per 1,000
requests, default 0) prices the report; shares and costs are computed per
token and per client.

- `GET /api/usage/api?days=30[&organization=]` returns totals, per-token rows
  with nested client breakdowns, and a client rollup.
- `GET /api/usage/api/export` streams the same data as CSV.
- The dashboard `/usage` page shows an "API requests by token" table with
  actor, clients, share, and cost.
- CLI `usage-api` / `usage-api-export`, MCP `get_api_usage`, and the generated
  Rust client expose the same report.

Verified live: an `agent` token sent 3 `probe-cli/1.0.0`, 2 `probe-mcp/1.0.0`,
and 1 unlabelled request; the report attributed all 6 to the token (actor
`agent`, shares summing to 1.0), CSV rows matched, the CLI and MCP tool
returned the same data, and the dashboard page rendered the section.

While verifying loop 651, approval-gated `202` responses were found to return
before the rate-limit, budget, and metering block. Those now run first, so an
agent that spams destructive requests still spends its budget and appears in
the usage report even when nothing executes.

### Token rotation overlap (loop 649)

Rotating a token no longer breaks running agents instantly:

- Rotation moves the old hash to `previous_token_hash` and sets
  `previous_expires_at = now + STRATUS_TOKEN_ROTATION_GRACE_HOURS` (default 24;
  0 disables the overlap). Authentication accepts either hash, so in-flight
  agents keep working while new clients take the new token.
- A daily `tokens:prune-rotations` task (and the console command of the same
  name) clears expired only-previous hashes.
- Rotate responses and token rows expose `previous_expires_at`; the CLI prints
  when the old token stops working; OpenAPI and the generated client include
  the field.

Verified live: rotate returned the new token and overlap expiry, both old and
new tokens authenticated, and after moving `previous_expires_at` into the past
the old token got `401` while the new one stayed `200`.

### Signed approval pages without login (loop 648)

Approval emails now link to a page an approver can use on a phone without a
dashboard session:

- `GET /a/{approval}?signature=...` renders the approval; a missing or wrong
  signature is `403`.
- Decisions POST to `/a/{approval}/approve|reject|amend|ask` with the signature
  in the form. Those routes are outside the dashboard session group and exempt
  from CSRF: the HMAC over the approval id and digest is the capability.
- The page still shows the digest and expiry and refuses non-pending or expired
  requests; dashboard `/approvals` keeps using the session routes.
- Email links (`services::approvals::link`) point at `/a/...`; the Inertia page
  posts to the matching base so both paths share one component.

Verified live without cookies: signed page `200` with `verified: true`, a wrong
signature `403`, approve `302` and the approval moved to `approved`, and amend
with a note produced `amended`.

### Approval resources and review prompt (loop 647)

The MCP server exposes approvals for chat clients that prefer resources and
prompts over tools:

- `stratus://approvals` lists pending decision requests (requester, digest,
  expiry); each pending approval also appears as `stratus://approvals/{id}`
  with its signed link.
- A `review_approvals` prompt instructs the model to summarize every pending
  approval and explicitly not to decide until the human names a decision.

Verified over HTTP: `resources/list` includes the approvals resource and
per-approval entries, `resources/read` returns the pending request, and
`prompts/get review_approvals` returns the guardrail text.

### Client attribution (loop 646)

Requests can name the client that made them:

- `X-Stratus-Client` (trimmed, printable, 100 chars max) is stored on the
  token as `last_used_client` and merged into every audit event as
  `metadata.client`. Dashboard sessions record `stratus-dashboard`.
- The CLI sends `stratus-cli/<version>`; the MCP server sends
  `stratus-mcp/<version>`.
- The token list, CSV export, dashboard rows, and audit metadata expose it;
  OpenAPI and the generated client include the field.

Verified live: a CLI request set `last_used_client` to `stratus-cli/<version>`
on the agent token, an MCP call recorded `stratus-mcp/<version>` in the audit
metadata, and the dashboard rendered the client next to the last-used address.

### Organization API budgets (loop 645)

A fleet of agent tokens can now be capped per organization:

- `organizations.api_request_budget` limits API requests per rolling 30-day
  window; `api_requests_used` and `api_requests_window_started_at` track the
  window. `None` is unlimited.
- Only organization-scoped tokens count; platform (unscoped) credentials stay
  exempt, so an operator cannot lock themselves out with an agent token.
- Past the limit, requests get `429` with
  `code: organization_budget_exhausted`, `budget_requests`, `budget_used`,
  `resets_at`, and `X-Stratus-Org-Budget-*` headers.
- Setting a budget (or changing it) starts a fresh window, so an exhausted
  organization can recover immediately.
- Surfaces: organization JSON and PATCH, CLI `org-update --api-budget`,
  `create_organization`/`update_organization` in MCP, the dashboard
  organization form (blank clears), OpenAPI + generated client.

Verified live with an organization-scoped token:

| Check | Result |
|---|---|
| Budget 3, four calls | `200,200,200,429 organization_budget_exhausted` |
| 429 headers/body | limit 3, used 3, `resets_at` present |
| Unscoped admin token | unaffected |
| Budget raised | used reset to 0 and requests succeed |

### MCP client setup command (loop 644)

`stratus mcp-config` prints a ready-to-paste client configuration for the
current install:

- `--client claude|codex|cursor|opencode|json` (default `json`).
- The endpoint comes from `--url`, then `STRATUS_MCP_URL`, then `<api>/mcp`.
- `--profile read|deploy|admin` adds a note naming the server profile
  (`STRATUS_MCP_PROFILE` is a server-side setting for remote MCP).
- Unknown clients or profiles fail with a clear error.

Verified output: Claude Code (`claude mcp add ... --header`), Codex CLI,
Cursor `mcpServers` JSON, OpenCode `mcp` remote JSON, and the generic JSON
form; the profile note appears when requested.

### Approval notifications and dashboard count (loop 643)

Requests now announce themselves:

- Every approval creation records an `approval.requested` audit event
  (kind, digest, summary, requester), so audit subscriptions and webhooks fire
  for both deployment and action requests.
- Action approvals email the application's notification address with a
  dedicated template (summary, digest, deadline, signed link), when the token
  is application-scoped. Deployment approvals keep their existing email.
- The dashboard index shows a "N approvals waiting" banner linking to
  `/approvals`; the count respects the viewer's access.

Verified live: a pending action request appeared in the audit log as
`approval.requested`, the dashboard payload reported `pending_approvals: 1`
for an authenticated session, and deciding the request cleared the count.

### MCP tool profiles (loop 642)

The MCP server can expose a curated catalog per client instead of all 284
tools:

- `STRATUS_MCP_PROFILE` or `--profile` accepts `read`, `deploy`, or `admin`.
  Unset/unknown defaults to `admin`; `--profile` rejects unknown values at
  startup.
- `read` lists only read-only tools (`readOnlyHint`).
- `deploy` adds the deployment family: `deploy`, `deploy_environment`,
  `rollback_environment`, `cancel_deployment`, canary start/promote/abort,
  `run_command`, `create_preview`, and the retry tools. It excludes deletes,
  secret/variable writes, and approval decisions.
- `deploy`/`admin` still enforce the destructive effect gate, capabilities, and
  budgets; a profile is a catalog, not a second permission system.
- `tools/list` is filtered, out-of-profile calls are refused with a clear
  message, and `initialize` names the active profile.

Verified live on separate ports:

| Profile | Catalog |
|---|---|
| `read` | read-only subset |
| `deploy` | read + deploy family (`deploy` present, `set_env_secret` and `delete_application` absent) |
| `admin` (default) | 284 tools |
| Out-of-profile call | `isError` naming the profile |

### Action approvals for agent tokens (loop 641)

An agent token can now require a human decision before any destructive action,
not just deployment approval settings:

- `api_tokens.require_approval` turns the `428` confirm gate into an approval
  flow. A destructive request returns `202` with `code: approval_required`, an
  `approval_id`, the `sha256(method|path)` digest, and an expiry.
- A human approves it (`POST /api/approvals/{id}/approve` or the dashboard).
  The agent retries the identical request with `X-Stratus-Approval: <id>`.
- Each approval executes at most once: approving then using it sets
  `consumed_at`, and a reused link or a different method/path is refused with
  `409` (`approval_consumed`, `approval_not_approved`, `approval_mismatch`,
  `approval_expired`).
- Approve/reject now work for any approval kind; deployment approvals still
  release or cancel their deployment. Amend/ask/expire cover action approvals
  too.
- Surfaces: token create/update on API/CLI/MCP/dashboard, OpenAPI + client,
  `/llms.txt`.

Verified live with a throwaway application:

| Check | Result |
|---|---|
| Agent token (`require_approval`) DELETE | `202 approval_required` + digest |
| Retry with the id before approval | `409 approval_not_approved` |
| Approve, then retry with the id | `204`, application deleted |
| Reuse the same approval | `409 approval_consumed` |
| Approval for one path used on another | `409 approval_mismatch` |
| Amend an action approval | `amended`, retry refused |
| Expire, then retry | `409 approval_expired` |
| Agent without the policy | `428` (unchanged) |

### Digest-bound approvals (loop 640)

Approvals are now first-class records instead of a flag on a queued
deployment:

- `approvals` rows carry `kind`, `subject`, `digest`, `summary`,
  `requested_by`, `expires_at`, and a decision (`pending`, `approved`,
  `rejected`, `amended`, `expired`) with who decided and why.
- The digest is `sha256(image|commit)`. Approving re-computes it from the
  deployment and refuses when it no longer matches, so a decision cannot be
  replayed onto a different artifact.
- Email links are HMAC-signed over `approval:{id}:{digest}`; the dashboard page
  shows whether the presented link is verified. Links expire with the approval.
- Approve releases the deployment; reject, amend, and expiry cancel it. `ask`
  attaches a question and keeps the approval pending.
- `STRATUS_APPROVAL_TTL_HOURS` (default 48) sets the deadline;
  `approvals:expire` runs every five minutes and is also a console command.
- Surfaces: `/api/approvals` (list/detail/amend/ask), deployment
  approve/reject, dashboard `/approvals` list and detail page with
  approve/reject/amend/ask forms, CLI `approvals`/`approval`/`approval-decide`,
  MCP `list_approvals`/`get_approval`/`decide_approval`, OpenAPI + client.

Verified live:

| Check | Result |
|---|---|
| Deploy with `require_approval` | `awaiting_approval` + `approval_id`, `approval_digest`, expiry |
| Approval list/detail | pending row, digest, signed link |
| Approve | approval `approved`, deployment queued |
| Reject | approval `rejected`, deployment `cancelled` |
| Amend with note | approval `amended`, deployment cancelled with the note |
| Ask | approval stays `pending` with the question attached |
| Expire past deadline | approval `expired`, deployment cancelled |
| Signed page without a session | redirects to login |

### Capability scopes and token budgets (loop 639)

Token scopes became a capability ladder, and tokens can carry a lifetime
request budget:

- `read` < `deploy` (deploy, rollback, restart, cancel, commands, canary)
  < `manage` (configuration and resource writes) < `admin` (destructive
  actions plus tokens, users, roles, members, clusters, maintenance).
  `write` is the legacy full credential and ranks as `admin`, so existing
  `read,write` tokens keep working.
- The control plane derives the required capability from method, path, and the
  effect classifier. A token that lacks it gets `403` with
  `code: insufficient_scope`, `required`, and `granted`.
- `budget_requests` caps lifetime API requests. Requests past the cap get `429`
  with `code: budget_exhausted`; responses carry `X-Stratus-Budget-Limit` and
  `X-Stratus-Budget-Remaining`. Rejected requests (401/403/428) do not spend
  budget.
- Surfaces: dashboard form/rows, CSV, OpenAPI, generated client, CLI
  (`token-create --scopes read,deploy --budget 100`, `tokens` table), MCP
  (`create_api_token` scopes enum and `budget_requests`).

Verified live:

| Check | Result |
|---|---|
| `read,deploy` agent token: `GET /api/applications` | `200`, budget headers |
| Same token: `PATCH /api/environments/staging` | `403 insufficient_scope` (`required=manage`) |
| Same token: `DELETE /api/applications/...` | `403` (admin), not `428` |
| Same token: `POST /api/environments/missing/deploy` | `404` (scope allowed) |
| `budget_requests=3`, four reads | `200,200,200,429 budget_exhausted` |
| `read,write` admin token | unchanged (`GET /api/tokens` 200) |
| CLI/MCP token creation with scopes and budget | echoed back |

### Control-plane effect policy and agent tokens (loop 638)

The destructive-effect policy moved from the MCP server into the control plane,
so every client is gated the same way:

- API tokens now carry `actor`: `human` (default) or `agent`
  (`POST /api/tokens`, CLI `token-create --actor agent`, MCP `create_api_token`,
  dashboard select).
- `services/effects.rs` classifies requests: reads, writes, and destructive
  effects (every DELETE except the maintenance/canary toggles, plus
  prune/purge/restore/promote-replica/cleanup/terminate/delete-prefix/
  delete-pattern/revoke/discard/reset/clear paths).
- An **agent** token that sends a destructive request without confirmation gets
  `428 Precondition Required` and a server-generated plan (method, path,
  segments, `would`). Human tokens and dashboard sessions are unchanged.
- `X-Stratus-Dry-Run: true` on any bearer request returns a `200` plan and
  executes nothing; endpoints with their own `dry_run` input plan in the
  handler so their preview stays accurate.
- `X-Stratus-Confirm: true` executes. The CLI sends it with `--yes` or
  `STRATUS_CONFIRM=true`; the MCP server forwards `confirm`/`dry_run` from the
  tool call and no longer decides on its own.

Verified live:

| Check | Result |
|---|---|
| Agent token `DELETE /api/applications/<probe>` | `428` + plan |
| Same with `X-Stratus-Dry-Run: true` | `200` plan, application still present |
| Same with `X-Stratus-Confirm: true` | deleted |
| Human token `DELETE` without headers | deleted (unchanged) |
| `stratus --yes app-delete` (and `STRATUS_CONFIRM=true`) with an agent token | deleted |
| `POST /api/previews/prune` with body `dry_run` | handler plan, nothing pruned |
| Token create with `actor=agent` / invalid actor | `actor` echoed / `422` |

### Agent discovery and quickstart (loop 637)

`GET /llms.txt` is a public, plain-text discovery document for agents. It names
the live MCP URL (`STRATUS_MCP_URL`, default `<APP_URL>/mcp`), the JSON API,
OpenAPI, dashboard and base domain, the bearer model, the first-deploy recipe,
and the safety rules (confirm/dry-run, write-only secrets, approvals).

`docs/13-agent-quickstart.md` expands the same material for people: token
creation, client setup for Claude Code/Codex/Cursor/OpenCode, a safe first
deploy loop, and troubleshooting. It is explicit about what is not there yet
(agent scopes, budgets, digest-bound approvals, tool profiles).

Verified live: `/llms.txt` returns 200 with the MCP URL, `confirm`/`dry_run`,
and the deploy recipe; the control-plane test covers the content.

### MCP effect annotations and destructive gates (loop 636)

The MCP catalog now carries effect annotations and the server enforces a
confirmation gate for destructive tools:

- `annotations`: `readOnlyHint`, `destructiveHint`, `openWorldHint` on all 281
  tools, derived from tool names (destructive prefixes such as `delete_`,
  `prune_`, `purge_`, `cleanup_`, `terminate_`, `reset_`, `revoke_`).
- Destructive tools require `confirm: true`; `dry_run: true` returns a plan and
  executes nothing. `confirm` is stripped before forwarding when the tool did
  not declare it (the catalog records which tools already support it).
- `confirm`/`dry_run` are added to destructive tool schemas so agents can
  discover them.

Verified live over the remote endpoint:

| Check | Result |
|---|---|
| `delete_database` | `destructiveHint=true`, schema adds `confirm`/`dry_run` |
| `list_applications` | `readOnlyHint=true`, not destructive |
| Call without `confirm` | `isError`, message explains confirm/dry-run |
| Call with `dry_run` | plan returned, nothing executed |
| Call with `confirm` | forwarded to the API (404 for a missing database) |

The classification and gate live in the MCP server for now; moving the policy
into the control plane (so the API and CLI share it) is the next effect-gate
step.

### Remote MCP over Streamable HTTP (loop 635)

`stratus-mcp --http <addr>` (or `STRATUS_MCP_ADDR`) now serves MCP over
Streamable HTTP alongside stdio, with the ADR-0010 bearer model:

- `POST /mcp` accepts single or batch JSON-RPC; notifications return 202.
- Every request requires a bearer token, validated against the control plane
  before any tool runs (401 otherwise).
- `GET /mcp` is 405 (POST-only), `/healthz` is open, and
  `STRATUS_MCP_ALLOWED_ORIGINS` rejects unexpected browser Origins (403).
- Requests are stateless; the token is never stored.

Verified live on `127.0.0.1:8081` with the dev token:

| Check | Result |
|---|---|
| `initialize` | `protocolVersion 2025-06-18`, server `stratus` |
| `tools/list` | **281** tools |
| `tools/call list_applications` | JSON application data |
| Batch initialize + ping | two responses; notification-only POST **202** |
| No token / bad token | **401** |
| Origin `https://evil.example` | **403** |
| `GET /mcp` / `GET /healthz` | **405** / **200** |

The ADR decisions are in `docs/adr/0010-agent-first-interface-and-security.md`;
effect gates, agent tokens, and approvals are the next slices.

### MySQL version selection (loop 628)

The MySQL image tag now follows `spec.version`: `8.0` runs `mysql:8.0`, `8.4`
(default) runs `mysql:8.4`, and `STRATUS_MYSQL_IMAGE` still overrides both for
air-gapped installs. The API rejects other MySQL versions with 422.

Verified live on `mysql-80`:

| Check | Result |
|---|---|
| Create `version: 8.0` | Image `mysql:8.0`, pod ready |
| Server version | `8.0.46` |
| Create `version: 9.1` | **422** `MySQL version must be 8.0 or 8.4` |

Tests 281 control-plane + 31 operator (423 total).

### PostgreSQL metrics (loop 627)

Managed Postgres Deployments now include a
`prometheuscommunity/postgres-exporter:v0.15.0` sidecar (configurable with
`STRATUS_PG_EXPORTER_IMAGE`) on port 9187, using the pod's credentials through a
DSN built in the shell, and the database Service exposes a `metrics` port.
MySQL keeps its 9104 exporter.

Verified live on `pg-metrics`:

| Check | Result |
|---|---|
| Pod | `postgres` + `exporter`, **2/2 Running** |
| Service ports | `postgres:5432`, `metrics:9187` |
| Exporter scrape | `pg_up 1`, 484 `pg_*` series |

Tests 281 control-plane + 31 operator (423 total).

### MySQL metrics (loop 626)

MySQL Deployments now include a `prom/mysqld-exporter:v0.16.0` sidecar
(configurable with `STRATUS_MYSQL_EXPORTER_IMAGE`) on port 9104, reading the
local server with the pod's root password, and the database Service exposes a
`metrics` port. Any Prometheus can scrape `<database>:9104`; no ServiceMonitor
is rendered because the CRDs are optional.

Verified live on `mysql-metrics`:

| Check | Result |
|---|---|
| Pod | `mysql` + `exporter`, **2/2 Running** |
| Service ports | `mysql:3306`, `metrics:9104` |
| Exporter scrape | `mysql_up 1`, `mysql_global_status_uptime 29`, 466 status series |

The exporter connects as root inside the pod for now; a dedicated
Process/Replication-Client user is a future improvement. Tests 281 control-plane
+ 31 operator (423 total).

### MySQL backups (loop 625)

Backups are engine-aware now:

- **On demand:** a `mysqldump` Job (`--single-transaction --no-tablespaces
  --routines --triggers`) writes to the shared `stratus-backups` PVC; list,
  download, delete, cleanup, and upload reuse the shared machinery.
- **Restore:** drops and recreates `stratus` as root, then imports the dump;
  restoring into another database (clone) uses that database's credentials.
- **Verify:** creates a `drill_*` database, imports the dump, counts tables,
  and drops it.
- **Scheduled:** `backupSchedule` is allowed for MySQL and the operator renders
  a `mysqldump` CronJob (same image/env, `stratus-backups` claim); clearing the
  schedule deletes the CronJob.
- `restore-to-time` (PITR from WAL) stays Postgres-only with a clear error.

Verified live on `mysql-backup` (one `ledger` row):

| Check | Result |
|---|---|
| `POST /backups` | Job succeeded; dump 1971 bytes with a `CREATE TABLE` |
| Download | 1971-byte `mysqldump` file |
| Insert second row, then restore | Job succeeded; row count back to 1 (`first`) |
| `POST /verify` | `verified=true`, `tables=1` |
| `POST /clone` `mysql-clone` | new MySQL database ready; restore Job succeeded; row `first` present |
| `PATCH backup_schedule` | CronJob `*/5 * * * *`, `mysql:8.4`, `--no-tablespaces`, `stratus-backups` |
| Clear schedule | CronJob deleted |

Tests 281 control-plane + 31 operator (423 total); the operator test now covers
the MySQL backup CronJob.

### MySQL tuning: slow queries, parameters, maintenance (loop 624)

The remaining runtime endpoints became engine-aware:

- **Slow queries** read `performance_schema.events_statements_summary_by_digest`
  (calls, total/mean duration, rows, digest text) and reset truncates that
  table.
- **Parameters** expose a MySQL allowlist (max_connections, table_open_cache,
  thread_cache_size, innodb_buffer_pool_size, innodb_log_file_size,
  innodb_io_capacity, innodb_flush_log_at_trx_commit, long_query_time,
  slow_query_log) with bounds validation and `SET GLOBAL`; the same endpoint
  still serves the Postgres allowlist on Postgres.
- **Maintenance** maps `vacuum`/`analyze` to `OPTIMIZE TABLE`/`ANALYZE TABLE`,
  across every base table when no table is given, with backticked identifiers.

Verified live on `mysql-tune`:

| Check | Result |
|---|---|
| `GET /parameters` | MySQL values with units and restart hints |
| `PUT /parameters/max_connections` `200` | reflected in the response |
| `max_connections=99999999` / `work_mem` | **422** with bounds / not-editable messages |
| `GET /slow-queries` | digest rows (create/insert plus the parameter query) |
| `POST /slow-queries/reset` | 200 |
| `POST /maintenance` analyze on a table | `status: OK` |

Parameter history still reads the audit log, so it works for both engines.
Tests 281 control-plane (validation bounds) + 31 operator (423 total).

### MySQL stats, activity, and users (loop 623)

The stats and user services now resolve the engine from the `Database` CR and
run `mysql` in the pod instead of `psql`:

- **Stats:** database size, connections, active connections, table count,
  InnoDB buffer-pool hit ratio, and uptime from
  `information_schema`/`performance_schema`.
- **Tables:** `information_schema.tables` rows and sizes.
- **Activity:** `information_schema.processlist` as root, so sessions from
  platform-created users are visible.
- **Terminate:** `KILL` as root.
- **Users:** `CREATE USER 'name'@'%'`, `GRANT SELECT` or
  `SELECT/INSERT/UPDATE/DELETE ON stratus.*`, `ALTER USER` rotation, and
  `DROP USER`, executed as root inside the pod; the `<db>-user-<name>` Secret
  records the `mysql://...:3306` URL.
- Slow queries, parameters, maintenance, extensions, restore-to-time,
  promote-replica, and backups stay guarded with 422 (Postgres-only).

Verified live with `mysql-ops` and a 2-row `ops_probe` table:

| Check | Result |
|---|---|
| `GET /databases/mysql-ops/stats` | `size_bytes=16384`, `tables=1`, `connections=1`, `cache_hit_percent=93.6`, `uptime_seconds=870` |
| `GET /databases/mysql-ops/tables` | `ops_probe`, 2 rows, 16 KiB |
| `select sleep(120)` in another session | activity listed pid 114 with the query |
| `POST /activity/114/terminate` | 200 `terminated:true`; the client got `ERROR 2013`, activity empty |
| Read-only user | `SELECT` returned 2; `INSERT` denied |
| Rotate | old password rejected, new password works |
| Delete user | 204; login rejected and the Secret removed |

Tests 280 control-plane (MySQL query/grants tests) + 31 operator (422 total).

### Bundled MySQL provisioning (loop 622)

The operator only knew Postgres, so a `Database` with `engine: mysql` silently
became a Postgres server. The first MySQL slice now provisions a real server:

- `mysql:8.4` Deployment (configurable with `STRATUS_MYSQL_IMAGE`), PVC at
  `/var/lib/mysql`, port 3306, `mysqladmin ping` readiness, Recreate strategy.
- `MYSQL_DATABASE=stratus`, `MYSQL_USER=stratus`, and `MYSQL_PASSWORD` /
  `MYSQL_ROOT_PASSWORD` from the generated `<name>-credentials` Secret.
- Service (and direct/wake services for scale-to-zero) on 3306 and an
  `mysql://` `DATABASE_URL` in `<name>-env`.
- No WAL PVC, `pg_hba` ConfigMap, base backup, pg_dump CronJob, extensions, or
  read replicas; stale Postgres-only resources are deleted on reconcile.
- The API validates `engine` (`postgres`/`postgresql`/`mysql`), defaults MySQL
  to version `8.4`, and rejects extensions, pooling, read replicas, and
  scheduled backups with 422. Stats, tables, parameters, maintenance, slow
  queries, terminate, restore, extensions, promote, users, and backups return
  `422 ... not available for bundled MySQL yet`.

Verified live on the dev cluster with `mysql-probe`:

| Check | Result |
|---|---|
| Create with `engine: mysql` | 200; CR `engine=mysql version=8.4`, Deployment/Service/PVC/Secrets created |
| Pod | `mysql:8.4` **1/1 Running**, no WAL PVC or `pg_hba` ConfigMap |
| `mysql -ustratus` query | `8.4.13`; database `stratus` present |
| CR status (recreated probe) | `ready=true`, `host=mysql-status.default.svc.cluster.local`, `port=3306` |
| `DATABASE_URL` | `mysql://stratus:...@mysql-probe.default.svc.cluster.local:3306/stratus` |
| Stats / users / backups | **422** with the MySQL message |
| `engine: mysql` + extensions, or `engine: oracle` | **422** |
| Delete | 204; Deployment, Service, PVC, and Secrets gone |

Tests: 31 operator (new MySQL deployment/env/service/backup test), 278
control-plane (engine normalization and MySQL option rejection). CLI
`database-create` now defaults the version from the engine and MCP/OpenAPI
document the enum.

### ACME certificates through cert-manager (loop 621)

The chart now renders an optional ACME ClusterIssuer (`gateway.tls.acme.*`)
and points `STRATUS_CERT_MANAGER_ISSUER` at it, so per-host Certificates use
Let's Encrypt or any RFC 8555 server. HTTP-01 (ingress class) and DNS-01
(Route53/Cloudflare credentials in the cert-manager namespace) solvers render;
`helm template` checked all three variants and `helm lint` passes.

The control plane also stopped failing the wait on transient `Ready=False`
conditions (`DoesNotExist`/`Issuing`); only `Failed`, `Denied`, and
`InvalidRequest` abort now.

Verified live against Pebble (ACME test server, `PEBBLE_VA_ALWAYS_VALID=1`)
with cert-manager v1.21.3 and `waitInsteadOfSelfCheck: 5s`, since cert-manager's
HTTP-01 self-check cannot reach a kind-only host:

| Check | Result |
|---|---|
| `POST /routes/acme.siren.local/issue` | 200, `issuer=cert-manager:pebble`, expiry from the ACME server |
| Certificate CR / secret | `Ready=True`, secret `stratus-cert-acme.siren.local` |
| Issued leaf | SAN `acme.siren.local`, issuer `CN=Pebble Intermediate CA 655646` |
| Gateway SNI | `openssl s_client -servername acme.siren.local -connect 127.0.0.1:18443` returned the Pebble-issued cert |
| Existing hosts | staging stayed **200** over HTTP and HTTPS after the gateway rolls |

Cleanup removed the app, the certificate (Certificate CR and SNI keys), the
Pebble issuer/namespace, and the temporary start script; the control plane went
back to `stratus-ca` and the other certificates stayed Ready. Tests 276 (417
total). DNS-01 solvers were rendered but not exercised against a real DNS
provider.

### Cross-cluster route telemetry (loop 620)

Route traffic used to come from one gateway scrape in the control plane's own
namespace, so hosts routed to another cluster appeared in the route table with
`requests: 0` forever. `route_traffic::current()` now reads every edge:

1. the local `stratus-gateway:9090` service proxy;
2. each registered cluster's gateway in its `edge_namespace` (default
   `stratus-edge`), through the registration's kubeconfig.

Scrapes have a 3-second timeout, a failing registration is skipped, and
per-host counters merge by largest value (cumulative counters). The routes
page/API/CSV, canary analysis, alerts, and the five-minute sampler all consume
the merged map, so remote hosts now get history rows too.

Verified with a second kind cluster running only the gateway chart and a
routed environment (`agg-mc`, host `agg.siren.local`) whose image probe
failed, so every edge request was a 502:

| Check | Result |
|---|---|
| Remote gateway own metrics | `stratus_gateway_host_requests_total{host="agg.siren.local"} 5` |
| `GET /api/routes?application=agg-mc` | `cluster=alt`, `requests=5`, `errors_5xx=5`, last-request timestamp |
| `POST /api/routes/sample` | `sampled=6`; `route_traffic_samples` row for `agg.siren.local` |
| CLI `routes` | local hosts keep their counters (`staging.siren.local` 20) next to the remote host |

Cleanup deleted the application, registration, second operator, and cluster;
the remote sample row and port-forward were removed and the context restored
to `kind-stratus`. Tests 275 control-plane (416 total).

### Cluster health includes the edge (loop 619)

`GET /clusters/{name}/health` now probes the registered `gateway_url` at
`/healthz` with a 3-second timeout and reports `gatewayUrl`, `gatewayReady`,
`gatewayLatencyMs`, and `gatewayError` alongside the API server version and
namespace check. The CLI prints `gateway=up (Nms)` / `down`.

Verified with a second kind cluster running only the gateway chart:

| Check | Result |
|---|---|
| `cluster-health alt` with the gateway running | `gateway=up (5ms)` |
| Gateway scaled to zero | `gatewayReady=false`, connection error, CLI `gateway=down` |

The same cluster reported `namespaceExists=false` until an application
namespace was created, which is expected for an edge-only registration.

### Egress policy enforcement on Calico (loop 618)

Loop 600 shipped opt-in metadata-blocking egress policies, but kindnet ignores
NetworkPolicy, so enforcement was unproven. A throwaway kind cluster with
`disableDefaultCNI: true` and Calico v3.29.3 (`podSubnet 10.244.0.0/16`) was
used to close that gap.

1. Two namespaces (`egress-probe`, `egress-target`) each with an nginx pod.
   Before any policy the probe fetched the target's welcome page.
2. A DNS-only egress policy in `egress-probe` was applied. After Calico
   programmed it, the target request and `http://example.com` both timed out,
   while `nslookup kubernetes.default` still resolved (10.96.0.10:53) — the
   exact shape Stratus emits.
3. The operator was started with `STRATUS_BLOCK_METADATA=true` against the
   cluster and given an `Environment` CR. It created
   `NetworkPolicy/netpol-demo`: DNS to `kube-system` on 53 (UDP/TCP), then
   `0.0.0.0/0` with `except: 169.254.0.0/16`, `policyTypes: [Egress]`.

Direct metadata denial cannot be reproduced on kind: there is no metadata
service, and Kubernetes rejects `169.254.169.254` as a Service external IP
(link-local range), so the CIDR rule is verified by shape while the policy
*class* is verified by live enforcement. A cloud/on-prem cluster with a
metadata endpoint is the remaining real-world check.

Cleanup: operator stopped, cluster deleted, context restored, disk back to
~5 GB.

### Remote-edge TLS sync (loop 617)

Cluster registrations take `edge_namespace` (default `stratus-edge`). The
control plane now replicates the gateway TLS Secrets (`stratus-gateway-tls`
and `stratus-gateway-certificates`) into a registered edge namespace when the
cluster is registered and whenever a certificate is issued (both the internal
CA and cert-manager paths). Sync replaces the Secrets, then rolls the remote
gateway so it reloads its certificate directory. `maintenance:sync-certificates`
re-runs the replication. The gateway chart gained a
`tls.certificatesSecret` mount at `/certs`.

Verified across two clusters:

| Check | Result |
|---|---|
| Helm install with `tls.enabled` + both Secrets | pod starts once sync creates them |
| Register `alt` with `edge_namespace=stratus-edge` | `stratus-gateway-certificates` (13 keys) and `stratus-gateway-tls` copied |
| Issue `tls-mc.siren.local` via `/routes/{host}/issue` | per-host cert appeared in the remote Secret |
| Remote gateway auto-rolled by the issue | deployment annotation changed |
| HTTPS through the remote edge | **200**, nginx; served cert SAN `DNS:tls-mc.siren.local`, issuer `CN=Stratus Local CA` |
| Local gateway for the same host | **404** (environment is remote) |

The edge does not need cert-manager or the CA; it only receives the issued
material. Cleanup removed the app, registration, second operator, cluster, and
the test certificate keys.

### Per-cluster edge gateway (loop 616)

Clusters can record a public edge URL (`gateway_url`, nullable), exposed on
create/list, the CLI (`cluster-add --gateway-url`, a GATEWAY column), MCP
`create_cluster`, and the OpenAPI client. The routes table also carries
`cluster` and `gateway_url` per host (web rows, JSON, CSV).

A standalone chart, `deploy/helm/gateway`, installs only the edge gateway in a
data-plane cluster (Namespace, ServiceAccount, ClusterRole/Binding for
CRs/endpoints/secrets, Deployment, Service; optional in-gateway TLS). CI and
`make helm-lint` render/lint it.

Verified across two clusters:

| Check | Result |
|---|---|
| `helm install edge deploy/helm/gateway` in `stratus-alt` | gateway pod 1/1 Running |
| Register `alt` with `--gateway-url http://127.0.0.1:19084` | 200; CLI shows the GATEWAY column |
| Environment `edge2-mc` deployed to alt | `readyReplicas=1`, `rollout=complete` |
| Request through the **remote** gateway | **200**, nginx welcome page |
| Same Host through the local gateway | **404** (not in this cluster) |
| `GET /api/routes` | row shows `cluster=alt`, `gateway_url=http://127.0.0.1:19084` |

Cleanup removed the app, registration, second operator, and cluster. TLS for a
remote edge still has to be provided by the operator (Secret or a load
balancer/ingress in front); ACME/DNS automation is unchanged.

### A real second cluster (loop 615)

`kind` v0.33.0 was installed (`go install sigs.k8s.io/kind@latest`) and a
second, independent kind cluster `stratus-alt` (v1.32.2) was created next to
the dev cluster. The CRDs were applied, and a second operator process was
started against its kubeconfig with the same sealing key; it watched every
namespace in that cluster.

The cluster was registered as `alt` (API `https://127.0.0.1:<port>`, namespace
`multicluster-probe`) and application `remote-mc` was created with
`cluster=alt`:

| Check | Result |
|---|---|
| Environment `remote-mc` (`nginx-unprivileged:alpine`) | CR, Secret, Deployment, and pod in the **second** cluster; `readyReplicas=1`, `rollout=complete` |
| Routed command `echo cross-cluster-ok` | Job ran in the second cluster; log printed `cross-cluster-ok` |
| Managed cache `remote-cache` | Cache CR + Valkey pod **1/1 Running** in the second cluster; `GET /caches/remote-cache` **200** |
| Dev cluster `default` | no `remote-mc` Environment/Secret/Cache |
| Delete app | 204; all resources removed from the second cluster |

The Siren image was too large to unpack inside the constrained Docker VM
(~3 GB, disk-full during `crictl pull`), so the proof used a small non-root
web image; the full Siren dogfood already ran on the same-cluster `alt` in
loop 614. Edge traffic is still same-cluster only: the second cluster has no
gateway, so its apps are reachable by port-forward until a per-cluster edge
gateway exists.

Cleanup: application deleted, registration removed, second operator stopped,
kind cluster deleted, and the project target directories pruned (disk back to
~7.8 GB).

### Routed environments at the edge (loop 614)

The gateway already watches `Environment`/`Reverb` CRs across every namespace
in its cluster and builds upstreams as `<name>.<namespace>.svc`, so an
environment deployed to another namespace on the same cluster is reachable at
the edge. The control-plane route table was the missing piece: it listed only
`STRATUS_NAMESPACE`. The routes page/API/CSV, host→application lookup, and
certificate issuance now resolve environments through
`clusters::candidate_scopes`, with host→application locating the owning
namespace before issuing.

Verified end to end with a full routed Siren (`edge-mc`, namespace
`multicluster-probe`):

| Step | Result |
|---|---|
| Managed database `edge-db` | Postgres pod Running; `edge-db-env` Secret with `DATABASE_URL` |
| Environment with `resources=["edge-db"]` | Deployment `envFrom: edge-db-env`; pod 1/1 |
| Routed command `/usr/local/bin/siren migrate --force` | Job in alt; **9 migrations ran** |
| Routed command `/usr/local/bin/siren db:seed --force` | **Database seeded** |
| `GET /up`, `/siren`, `/api/version` via the edge (HTTP) | **200 / 200 / 200** |
| `GET /siren` via HTTPS | **200** (wildcard `*.siren.local` cert) |
| `GET /api/routes` | includes `edge-mc.siren.local` after the fix |

Remaining for genuinely remote clusters: edge traffic needs a gateway
reachable from that cluster (the local gateway cannot dial a remote Service
network). The injected Reverb host and preview URLs have the same constraint.

### Multi-cluster Reverb, previews, and org secrets (loop 613)

The last local-only pieces moved to the application's cluster:

- **Organization shared secrets** are copied beside the CR on environment
  creation and re-replicated whenever the organization's secret changes.
  Replication replaces the Secret (delete + create) so removed keys disappear,
  and deleting the last key removes the remote Secret.
- **Managed Reverb** resolves the environment's cluster: `attach`, `status`,
  `detach`, and `remove` take a `ResourceScope`, with `*_for(&Environment)`
  helpers; the CR, its Deployment, and the injected variables live with the
  environment. The orphan sweep iterates every registration.
- **Previews** (CR, derived environment, database branch jobs, update/delete)
  use the application's cluster. `PreviewTarget`/`PreviewBranches` gained
  `with_client` and `ResourceScope` exposes both.

Verified live with `full-mc` (`cluster=alt`, `multicluster-probe`):

| Step | Result |
|---|---|
| Org secret PUT `/organizations/local/secrets` | replicated `org-local-secrets` into alt (`SHARED_PROBE=v1`) |
| New environment | secret copied on creation; deleting it and creating `full-mc2` restored it |
| Org secret replace / delete | `v2` replicated; deleting the last key removed the alt Secret |
| Reverb attach | **200**; `Reverb/full-mc-reverb` + Deployment in alt, env vars `BROADCAST_CONNECTION=reverb`, `REVERB_HOST=stratus-gateway.default.svc...` |
| Reverb detach | **200**; CR and Deployment gone |
| Preview create | **200**; `Preview/full-mc-pr-7` + `Environment/full-mc-pr-7` in alt |
| Preview list | status advanced to **ready** from the routed CR |
| Preview update | host patched on the alt CR |
| Preview delete | **204**; CR and derived environment removed |
| Delete app | 204; everything in alt removed, `default` untouched |

Remaining for a real second cluster: the injected `REVERB_HOST` and preview
gateway URLs point at the control plane's gateway, which is local-only; edge
traffic needs a reachable gateway per cluster.

### Multi-cluster managed resources (loop 612)

Managed resources now live on the application's cluster. `clusters` gained
`ResourceScope` (client + namespace + optional cluster name) with constructors
for applications/environments, a locator that checks the local cluster then
every registration, and pinned resources/secrets/backups/stats/users/valkey/
restart targets. The access layer resolves CR ownership through the locator,
so permissions work for routed resources.

Routed end to end: database, cache, and bucket handlers (create/read/update/
pause/resume/delete, SQL stats, slow queries, users, backups, restores, S3
objects/presigns), backups, dashboard pages, environment logs/events/metrics/
status/resources, queue handlers (including SQS credentials, purge, depth,
autoscale hints), application overview and resource previews, the delete
cascade, usage metering, cache/queue sampling, autoscale, backlog alerts,
environment health, and the log sink. Previews and managed Reverb are still
local-only and now reject routed applications with **422**.

Verified live with `res-mc` (`cluster=alt`, namespace `multicluster-probe`):

| Step | Result |
|---|---|
| Managed database create | **200**; `Database/res-mc-db`, `-env` and `-credentials` Secrets, 1Gi data + 2Gi WAL PVCs, Postgres pod **1/1 Running** in alt |
| Managed cache create | **200**; `Cache/res-mc-cache`, `-env` Secret, 1Gi PVC, Valkey pod **1/1 Running** |
| Bucket create | **200**; `Secret/res-mc-bucket-env` (7 keys) in alt |
| Reads | show 200 for all three; DB `ready=true` with the alt host, `tables=[]`, `extensions=[plpgsql 1.0]`, cache `stats` from the alt pod |
| Pause/resume | **200**/**200** |
| Backup | **200**; Job `res-mc-db-backup-*` ran in alt, second run **Complete**, list shows `succeeded` |
| `default` namespace | no `res-mc` resources |
| Delete app | 204; Database/Cache CRs and all Secrets removed; backup Jobs required the cascade fix below |

The first backup attempt failed because it raced the Postgres startup; the
retry succeeded. Application deletion initially left the backup Jobs behind
(the CR does not own them), so `delete_cascade` now calls
`delete_for_database` before deleting each Database CR.

### Multi-cluster deploy routing (loop 610)

Applications gain a nullable `cluster` (a registered cluster name). `POST
/applications` and `PATCH /applications/{app}` accept it, an unknown name is
**422**, and the JSON/OpenAPI/client expose it; the CLI has `ship --cluster`
and `app-update --cluster`, and MCP `update_application` accepts `cluster`.

Routing resolves once per operation:

- `clusters::for_application` / `for_environment` return the registered
  client + namespace, or the local client + `STRATUS_NAMESPACE` when unset.
- `EnvironmentTarget`, `EnvironmentSecrets`, `CommandTarget`, and
  `OperatorDeployTarget` gained `with_client` and `for_environment`; the
  environment lifecycle (create/clone/update/delete/show/doctor/variables/
  commands) and the deploy job (spec read, build Job namespace, CR update) use
  them, so secrets land beside the CR.
- Managed databases, caches, queues, buckets, and Reverb/canary/preview writes
  are not cluster-scoped yet: creating them for a routed application returns
  **422** instead of silently writing to `default`.

Verified live by registering the dev cluster as `alt`
(`multicluster-probe`, `ready=true v1.32.2`) and creating `probe-mc`:

| Step | Result |
|---|---|
| App create `cluster=alt` | 200; `"cluster":"alt"` in the response |
| App create `cluster=nope` | **422** `cluster `nope` is not registered` |
| Environment create (`siren:linux`, one secret) | 200 |
| In `multicluster-probe` | `Environment/probe-mc`, `Deployment/probe-mc`, `Secret/probe-mc-secrets` (`PROBE_SECRET=from-alt`) |
| Deploy | 200 → deployment 230 **succeeded**, pod `probe-mc-*` **1/1 Running**, CR `rollout=complete`, `readyReplicas=1` |
| In `default` | no `probe-mc` Environment/Deployment/Secret |
| Database on routed app | **422** `managed databases are not supported on remote cluster `alt` yet` |

Cleanup: deleting the application through the API removed the CR and Secret in
`multicluster-probe` (the cascade now resolves each environment's cluster), the
namespace was deleted, and the cluster registration is empty.

Still local-only for routed apps: managed resource CRs, Reverb, canaries,
previews, gateway traffic, and the metrics/health panels (their services still
call `Client::try_default`). A real second cluster also needs the registry and
gateway reachable from it.

The Terraform provider's `stratus_application` gained `cluster` as well
(loop 611): `terraform apply` with `cluster = "alt"` created the app on the
registry, the second plan was empty, removing the attribute updated it to
`null` (local), and `destroy` removed it.

### Cluster registry (loop 609)

First slice of v1.0 multi-cluster: a `clusters` table stores a kubeconfig
(sealed with the secrets key), an API URL, and a namespace. `GET/POST
/clusters`, `DELETE /clusters/{name}`, and `GET /clusters/{name}/health` are
platform-admin only; the CLI has `clusters`, `cluster-add`, `cluster-remove`,
`cluster-health`, and MCP has the four matching tools.

Verified live against the dev cluster, registered as `alt` with the
`multicluster-probe` namespace:

- `POST /clusters` returned the summary (no kubeconfig); the row in Postgres
  starts with `enc:v1:` (10,103 chars), so the kubeconfig is sealed at rest.
- `GET /clusters/alt/health` returned `ready=true`, `version=v1.32.2`, and
  `namespaceExists=true`.
- CLI `clusters`/`cluster-health alt` printed the same, and
  `cluster-add alt2` → `cluster-health alt2` → `cluster-remove alt2` worked
  end to end.
- Deleting `alt` returned 204, health then 404, and the list was empty.

Deploy routing (application → cluster) is the next slice; every service still
uses the local client today. OpenAPI for the cluster paths is also pending.

### Digest-pinned images (loop 608, verified)

Environments gained `require_image_digest` (settings key
`requireImageDigest`): with it on, a deploy that passes an image without
`@sha256:<64 hex>` is rejected with **422** before anything is queued.
Exposed on create/update, OpenAPI, CLI `env-update --require-image-digest`,
and MCP `update_environment`.

Verified live after freeing disk and rebuilding:

- `POST /applications/{app}/environments` with `require_image_digest: true`
  stored `requireImageDigest` in the settings.
- Deploying `siren:linux` returned **422** "image must be pinned by digest
  (`@sha256:...`) for this environment".
- Deploying `siren@sha256:<64 a's>` was accepted (deployment 228 queued).
- Patching the flag to `false` made the same tagged deploy succeed
  (deployment 229, CR image `siren:linux`).

The release rebuild only succeeded after moving the dev Zot registry data to
the external SSD (see the disk note in `docs/08`).

### SQS queue backend (loop 607)

Queues can now sample their backlog from an external SQS queue instead of the
managed Redis. `POST /applications/{app}/queues` accepts `backend: sqs`,
`queue_url`, `region`, an optional `endpoint`, and the access keys; the control
plane writes `<queue>-sqs` and stores `backend`/`sqsUrl`/`sqsRegion` (and
`sqsEndpoint`) on the CR. The operator injects `SQS_QUEUE_URL`, `SQS_REGION`,
`QUEUE_BACKEND=sqs`, and `AWS_ACCESS_KEY_ID`/`AWS_SECRET_ACCESS_KEY` from that
Secret. Autoscaling, the depth endpoint, history sampling, and alerts all share
`autoscale::queue_depth`, which dispatches to `GetQueueAttributes` (SigV4,
service `sqs`) for SQS queues.

Verified with a local SQS stub that checks the SigV4 header and
`GetQueueAttributes` body (depth 65 = 60 visible + 5 in flight):

- The depth endpoint returned **65**; the stub saw
  `Credential=AKIASTUB/20261211/us-east-1/sqs/aws4_request` and path
  `/123456789012/probe`.
- `POST /queues/autoscale` produced one change (65 → 4 workers, bounds 1–5);
  the Queue CR set `desiredWorkers: 4` and the worker Deployment scaled to 4.
- The worker pod spec carried the SQS env vars with the credential refs.
- `POST /queues/history/sample` stored a depth-65 sample.
- With the stub returning `AccessDenied`, the depth endpoint returned **503**
  and autoscale reported no changes.
- Deleting the app removed the queue CR, its Deployment, and both the `-env`
  and `-sqs` Secrets.

### Provider release artifacts (loop 606)

`scripts/provider-release.py` builds the Terraform registry artifacts
(`terraform-provider-stratus_<version>_<os>_<arch>.zip`, `SHA256SUMS`, and a
protocol-6.0 manifest). A tag-triggered `Provider release` workflow runs it
and opens a draft GitHub release.

Verified locally with version 0.1.0 for darwin_arm64 and linux_amd64:

- Each zip contains `terraform-provider-stratus_v0.1.0` at its root.
- The manifest `h1:` hashes matched `golang.org/x/mod/sumdb/dirhash` exactly
  for both archives.
- A filesystem mirror (unpacked layout, no `dev_overrides`) served the
  darwin_arm64 artifact: `terraform init` accepted it and `terraform apply`
  read `siren` and `local`, returning `organization_id = 1` and
  `runtime = laravel-rust`.

The workflow itself has not run because GitHub Actions billing is still
blocked; the script and artifacts are verified, the release step is not.

Two API gaps surfaced and were fixed:

- `CreateDatabase.backup_schedule` was accepted and silently dropped for
  external databases. It now returns **422** "backups are not available for
  external databases", and the provider blocks it at plan time.
- Deleting an application left `<resource>-env` Secrets behind. The cascade
  now deletes them along with the CRs; verified by deleting an app with an
  external cache (`tf3`) and seeing both secrets go.

### Ralph prompt avoids tracked background jobs (loop 759)

The first live ralph run committed loop 758 (`94e3065`) and then hung at
`waiting for 3 background jobs`: the iteration had launched the gateway
port-forwards and the control plane with the shell tool's background mode,
and `opencode run` waits for tracked background jobs before exiting. The
deadline did not kill it (loop 757), so it would have waited for the 3600 s
cap. Killing the client released the loop and took the three services with
it; they were restarted detached.

Updated the ralph prompt (and docs/09) to launch long-lived services with
`nohup ... >log 2>&1 &` and reuse running ones. Restarted the control plane
with `/tmp/start-cp-keyfile.sh`, the 18084/18443 gateway forwards; `/api/health`
200, staging HTTP/HTTPS 200, 6 pods, tree clean.

### Admission-time image verification (loop 758)

Added an opt-in `ValidatingAdmissionPolicy` to the Stratus chart
(`isolation.imagePolicy`): tenant pods must use images from configured
registry prefixes and/or digest-pinned images (`@sha256:<64 hex>`). The policy
matches application/canary/preview pods and build, command, deploy-command,
and post-deploy Job pods, checks every regular/init/ephemeral container, and
fails closed. Command and deploy-command Job pod templates now carry the
`stratus.dev/component`/environment labels the policy selects on; the
control-plane unit test asserts the command labels.

Verified live on kind (`kind-stratus`, Kubernetes 1.32):

- `make chart-check` passed, including the new `image-policy` render (31
  documents); enabling the policy with no rule fails render.
- With `allowedPrefixes={siren:}`, server-side admission dry runs allowed a
  `stratus.dev/application` pod using `siren:linux` and an unlabelled `nginx`
  pod, while denying a labelled `nginx:latest` pod and a command pod with a
  disallowed init container with
  `image is not from an allowed Stratus registry prefix`.
- With `allowedPrefixes={siren@,registry.example.com/stratus/}` and
  `requireDigest=true`, a digest-pinned `siren@sha256:<64 a's>` pod was
  allowed, while a tag-only pod and a short-digest build pod were denied.
- Rebuilt and restarted the control plane; `POST /api/environments/staging/commands`
  created a Job whose pod carried `stratus.dev/component=command` and
  `stratus.dev/environment=staging`, then the command was deleted. Policy,
  binding, and probe objects were cleaned up; tests **309** control-plane
  (462 total), staging still **200**, 0 Jobs.

### Kubelet pids-limit preflight (loop 760)

Added a kubelet `podPidsLimit` check to `scripts/preflight.sh` (read from each
node's `/proxy/configz`) and documented `--kubelet-arg pod-max-pids=512` in the
k3s install runbook. Per-process limits are a kubelet setting, not a pod field,
so this makes an unlimited node visible before install instead of silently
leaving tenant pods able to fork-bomb the host.

Verified:

- `bash -n scripts/preflight.sh` passed.
- `make preflight` on `kind-stratus` reported
  `warn  kubelet pod pids limit on stratus-control-plane is unlimited (podPidsLimit=-1); ...` and stayed ready (3 warnings).
- With a stubbed kubectl returning `podPidsLimit: 512`, preflight reported
  `ok    kubelet pod pids limit on stratus-control-plane is 512`.
- With configz unreadable, preflight warned that the limit could not be read.

### Control-plane Postgres backup and restore (loop 761)

Added `scripts/backup-control-plane.sh` with `backup` and `restore`. The
default path runs `pg_dump`/`psql` through `kubectl exec` in the local
Postgres (`deploy/stratus-postgres` in `default`, auto-detecting a CNPG pod if
no deployment exists) and supports `--namespace`, `--pod`, `--database`,
`--user`, and `--url`/`STRATUS_CONTROL_PLANE_DATABASE_URL` for an external
database with local Postgres clients. Backups are plain SQL with
`--clean --if-exists`, written mode 0600 alongside a `.sha256` sidecar;
restores create a missing target database, refuse an existing one without
`--force`, and use `ON_ERROR_STOP=1`. `make backup-control-plane` wraps the
default backup, `/backups` is ignored by git, and docs/12, 23, 27, and 28
document the backup and restore drill.

Verified:

- `bash -n scripts/backup-control-plane.sh scripts/test-backup-control-plane.sh`
  passed; `scripts/test-backup-control-plane.sh` passed offline with fake
  `kubectl`/`pg_dump`/`psql` (0600 file + checksum, scratch create, refuse
  existing, `--force`, bad database/file/option rejection, direct URL mode);
  `make ci`'s shell step now runs both.
- Live against kind: `./scripts/backup-control-plane.sh backup --output
  /tmp/stratus-cp-backup-probe.sql` wrote **962,166 bytes**
  (`sha256 fa3ab4d83412c0ffe98428a450288716b60e1f7f1a4fc9d3296f009a16056738`)
  with mode `0600`.
- Live restore into `stratus_restore_check` created the database and restored
  **49 public tables**; source and restored counts matched at
  `organizations=1 applications=1 environments=3 migrations=98`.
- A second restore into the existing scratch database was refused
  (`already exists; pass --force ...` or choose a scratch database); the
  scratch database was dropped and the probe dump removed, leaving 6 pods and
  0 Jobs.

### Fleet load-test rehearsal and concurrency fix (loop 763)

Added `scripts/fleet-rehearsal.py` with offline contract tests
(`scripts/test-fleet-rehearsal.py`, wired into `make ci` and the CI shell
job), `make load-fleet`, and the runbook/capacity notes in docs/14. The
rehearsal creates throwaway fleet, budget, and approval-storm tokens; runs
concurrent reads with latency/throughput reporting and per-token/client
attribution checks; fires a concurrent budget exhaustion batch; and storms
approval-required destructive requests, then verifies human-only decisions,
single-use execution, and rejected retries. Probe tokens are deleted and
pending approvals rejected on success or failure.

The first live run surfaced a real concurrency bug: concurrent requests for
the same token lost `budget_used` increments (expected 6, got 5) and
concurrent usage metering raced to insert duplicate `(token, client, hour)`
rows. Fixed by:

- `services/token_admission.rs`: token budget, organization budget, and
  rate-window admission now lock the token/organization rows in one
  transaction before updating counters.
- `services/api_usage.rs` + migration `2027_03_19_000000_add_unique_api_usage_bucket`:
  existing duplicate buckets are summed into the lowest id, a unique
  `(token_id, client, period_start)` index is added, and metering uses an
  atomic upsert with `requests + excluded.requests`.

Verified:

- `python3 scripts/test-fleet-rehearsal.py` passed offline (success path with
  concurrent reads, concurrent budget exhaustion, approval storm/cleanup;
  missing-endpoint failure still cleans up probe tokens).
- Control plane rebuilt with `scripts/build-watchdog.py` and restarted;
  migration `2027_03_19_000000_add_unique_api_usage_bucket` applied
  (`api_usage_records_bucket_unique` present).
- Live rehearsal after the fix:
  `fleet: tokens=8 requests=48 concurrency=12 rps=1476.6 p50=7.3ms p95=8.6ms p99=8.8ms statuses=200=48 attributed=8/8`;
  `budget: limit=3 admitted=3 denied=2 code=budget_exhausted headers=ok`;
  `approvals: storm=6 approved=1 rejected=5 agent_decision=blocked single_use=ok`;
  `PASS`, `cleanup: probe tokens removed (21/21)`.
- Throwaway approvals removed, probe usage buckets removed (back to 56
  existing records), no `load-*` tokens left, 0 approvals, 6 pods, 0 Jobs;
  staging/HTTPS 200.

### Per-cluster capacity plan (loop 764)

Added `docs/35-capacity-plan.md` and `scripts/capacity-plan.py` with offline
tests (`scripts/test-capacity-plan.py`, wired into `make ci` and the CI shell
job) plus `make capacity-plan`. Live mode reads node allocatable capacity,
active pod requests (max of app containers and init containers), PVC storage,
control-plane app/environment/preview/resource counts, and `/metrics`
Postgres connection gauges; it reports headroom and max additional units
after a configurable reserve. Target checks (`--apps/--environments/--previews`
with optional `--preview-database`) exit 1 with the exceeded dimensions, and
`--plan-only` works offline against a hypothetical node shape.

Verified:

- `python3 -m py_compile scripts/capacity-plan.py scripts/test-capacity-plan.py`
  and `python3 scripts/test-capacity-plan.py` passed (7 tests: quantity
  parsing, fit/max math, fake kubectl/API live report, preview database,
  plan-only success/failure, storage ceiling and text output).
- Live dev kind report with `STRATUS_TOKEN=$(cat /tmp/stratus-token)`:
  `allocatable: cpu=10.00 mem=7.82Gi pods=110 usable_after_reserve(cpu=8.00 mem=6.25Gi pods=88)`;
  `current: cpu=0.95 mem=290.00Mi pods=18 pvc=8.00Gi (3/3 bound)`;
  `counts: apps=1 environments=2 previews=1 databases=0 caches=0 queues=0`;
  `postgres: used=11.0 max=100 saturation=0.11 threshold=0.8 replica_budget=8`;
  `headroom: cpu=7.05 mem=5.97Gi pods=70`;
  `additional: environments=47 (limited_by=memory) previews=47 (limited_by=memory)`.
- Live target check `--apps 4 --environments 10 --previews 5 --preview-database`
  returned `target: ... requires cpu=3.25 mem=3.88Gi pods=31 storage=21.00Gi -> fits`
  (exit 0). Offline 2 vCPU/4Gi plan: 11 environments or 3 previews with
  branch DB; 4 apps/4 envs/1 preview+DB fits at 1.25 CPU/1.62Gi/17 pods/13Gi;
  adding an environment fails CPU and exits 1.
- No probe resources left on the cluster; 6 pods, 0 Jobs; no Rust rebuild;
  tests unchanged (311 control-plane / 464 total), disk ~6.1 GB.

### Operations runbook rehearsals (loop 765)

Added `docs/36-operations-runbook.md` with rehearsed recovery procedures for
Postgres down, operator down, gateway down, webhook endpoint down, and disk
full, plus detection commands, alert mapping, and post-rehearsal state. Linked
from `docs/23` (checked), `docs/29`, and `README.md`.

Verified live on kind (`kind-stratus`), restoring state after each scenario:

- **Postgres down:** scaled `stratus-postgres` to 0 → `/api/health` 500
  `Server Error`, `/api/organizations` 500, staging 500 (its `siren` database
  shares the instance), gateway still up; scaled to 1, restarted the 55432
  port-forward → `/api/health` 200 `database=true, organizations=1`, staging
  200, no data loss.
- **Operator down:** stopped the host operator, applied a throwaway
  `Environment` `runbook-op-probe`; after 6 s the Deployment was `NotFound`
  and CR status empty, `make doctor` reported `FAIL no operator process
  (environment CRs will not reconcile)`; restarted the operator detached with
  `RUST_LOG=info STRATUS_SECRET_KEY_FILE=/tmp/stratus-key nohup
  /tmp/stratus-operator ... &` → reconciled in ~2 s (`1/1` Deployment and pod),
  `make doctor` green; deleting the CR removed everything.
- **Gateway down:** scaled `stratus-gateway` to 0 → `0/0`, no endpoints, edge
  curl `000`, API health 200 and staging pod `1/1`; scaled to 1, rollout
  complete, restarted 18084/18443 port-forwards detached → staging HTTP and
  HTTPS both 200.
- **Webhook endpoint down:** local listener baseline delivered (id 84);
  stopped listener → `organization.test` delivery failed after 3 attempts
  (`Connection refused`, id 85); restarted listener → new test delivered
  (id 86). Application-level retry: Siren `notifications_url` failed delivery
  87 after 3 attempts, then `/notification-deliveries/87/retry` created
  delivered delivery 88 (`attempts=1, response_code=200`). Cleaned rows, audit
  rows, listener, and restored both URLs. Found a gap: organization-scoped
  deliveries return 404 `application not found` on retry because the handler
  looks up an application slug; documented as next loop candidate.
- **Disk full:** isolated 16 MiB tmpfs mounted inside the kind node, filled to
  100%, overflow write failed with
  `dd: error writing ...: No space left on device`; removing files and
  unmounting restored 0% while node root stayed at 5.5 GiB free, DiskPressure
  stayed `False`, and API/staging stayed 200.
- Also restored the missing dev sealing keyfile `/tmp/stratus-key` from
  `.dev/env` before restarting the operator (the running processes had cached
  the key; a fresh operator needs the file to open sealed CR values).

Final state: 6 pods in `default`, production 0, 0 Jobs, no probe CRs or
deliveries, health/staging/HTTPS 200, disk ~6.1 GiB; no Rust rebuild; tests
unchanged (311 control-plane / 464 total).

### Organization webhook delivery retry (loop 766)

Fixed `POST /api/notification-deliveries/{id}/retry` for organization-scoped
deliveries (`organization.*`, `api_usage.spike`, and organization-owned
`token.expiry_alert`). The handler now classifies the delivery owner from the
event, authorizes application deliveries with application write access and
organization deliveries with `organization:manage` (after checking token
scope), and preserves the original `application`/`event` metadata when
recording the retry. Dashboard retries of organization deliveries redirect
back to `/notifications`. Two unit tests cover owner classification and the
dashboard redirect target.

Verified live on kind (`kind-stratus`):

- `POST /api/organizations/local/webhook-test` with the listener down failed
  delivery 89 (`attempts=3`, `Connection refused`); after restarting the
  listener, `POST /api/notification-deliveries/89/retry` returned
  `{"delivery":94,"retried":89,"event":"organization.test"}` and the new row
  was `application=local`, `event=organization.test`, `status=delivered`,
  `attempts=1`, `response_code=200` (found and fixed a metadata-loss bug in
  retry where the row was stored as `application=unknown`).
- Application retry regression: Siren notification test delivered id 91 and
  the listener received the retried/test payload.
- Cleaned up probe deliveries 89-94 and audit rows 3429/3431, restored both
  `notification_url` and `notifications_url` to null, stopped the listener.
  Control plane rebuilt with `scripts/build-watchdog.py`, restarted detached;
  tests **313** control-plane (466 total); health/staging/HTTPS 200, 6 pods,
  0 Jobs, disk ~5.9 GB.

### Break-glass admin and sealing key rotation (loop 767)

Documented the break-glass admin procedure (offline unbound platform admin
token, shared dashboard password, direct database recovery) and the two-key
sealing rotation procedure in `docs/36-operations-runbook.md` sections 6-7,
checked off `docs/23` section 3, and linked the procedures from `docs/15`,
`docs/24`, `docs/26`, and `docs/28`.

The live rehearsal exposed two gaps that were fixed:

- **Password login after session revocation.** `POST /login` with an email
  stored `SESSION_USER_KEY` but not `SESSION_VERSION_KEY`, so after
  "sign out everywhere" (or any credential bump) a fresh password login was
  immediately rejected until version 0 matched again. Login now stores
  `user.session_version`; `session_version_matches` centralizes the check.
- **Credential changes did not revoke sessions or audit admin resets.** Admin
  `PATCH /api/users/{id}` password changes, self-service password changes, and
  `/reset-password` completions now bump `session_version` (`User::next_session_version`)
  so old dashboard sessions stop working; admin changes write
  `user.password_updated` and the other audit metadata carries the new
  version. Self-service keeps the current session signed in.
- **Snapshots ignored the mounted sealing key file.** `services/snapshots.rs`
  only read `STRATUS_SECRET_KEY`/`APP_KEY`; it now uses the shared crate's
  exported `key_materials()` (mounted key file wins, previous-file/env keys,
  `APP_KEY` fallback), so rotating the key file also re-seals deployment
  snapshots. A dry run then apply moved 5 snapshots sealed with `APP_KEY` onto
  the file key; the next dry run reported 0.

Verified live on kind (`kind-stratus`) with throwaway `bg-probe@example.test`:

- Member login `/users` **403**; break-glass CLI `member-role ... owner` →
  **200** without re-login. Sign-out-everywhere invalidated the cookie; fresh
  password login returned root **200** (previously redirected back to `/login`
  because version 1 was never stored).
- `stratus user-password` bumped version 2 → 3, wrote
  `user.password_updated {"email":"bg-probe@example.test","session_version":3}`,
  and the old session redirected to `/login`; login with the new password
  worked. Self-service change password kept the current session **200** and
  revoked a sibling session to `/login`. `/forgot-password` logged a valid
  reset link (`MAIL_MAILER=log`); completing it bumped version to 5, wrote
  `user.password_reset` with `session_version: 5`, invalidated the old session,
  and login with the new password returned **200**.
- Legacy shared dashboard password (`email=` blank, `stratus-dev`) still
  returned `/users` **200**. Direct SQL `update memberships set role='owner'`
  took effect on the live session without re-login; a SQL-minted unbound
  `read,admin` token (SHA-256 hash insert with timestamps) returned `/api/users`
  **200** and was deleted.
- Key rotation rehearsal with the new binary: K0 → K1 with K0 in
  `STRATUS_SECRET_KEY_PREVIOUS` moved **12 CR values + 6 snapshots**; apply
  then dry run 0, staging HTTP/HTTPS 200, operator error lines 0; dropping
  previous restarted both processes with K1 only and dry run stayed 0; rotating
  K1 → K0 moved 12 + 6 back, restored `/tmp/stratus-key` byte-identical to the
  saved K0, dropped previous key, health/staging/HTTPS 200.
- Cleaned up probe user id 45, memberships, password resets, SQL probe tokens,
  and probe audit rows; temporary key files removed. Control plane rebuilt with
  `scripts/build-watchdog.py` (final binary current) and restarted detached;
  operator restarted detached with the key file. Also cleared two pre-existing
  clippy findings (`services/commands.rs` needless struct update;
  `services/token_admission.rs` boxed large `Admission` fields), so
  `cargo clippy -D warnings` passes for the control plane and secrets crate.
  Tests **315** control-plane (468 total), secrets crate 10; 6 pods, 0 Jobs,
  disk ~6.0 GiB.

## Credential lifecycle audit coverage (loop 768)

Verified and closed the `docs/23` section 3 credential audit item. Existing
creation/update/rotate/delete coverage for tokens, users (including password
resets/changes and 2FA), invitations, org/env/application/cluster/provider
secrets, registry/ECR credentials, buckets, deploy hooks, and database users
was reviewed; SSH credentials do not exist in this repo. Gaps found and fixed:

- **Expired token rejections** now audit `token.expired_rejected` (actor = token
  name, metadata reason/path/ip/client/expires_at, no hash) for both `expires_at`
  and `rotation_overlap`; rotating also rejects an expired old hash explicitly
  with **401** instead of the generic invalid-token message.
- **Rotation cleanup** (`tokens:prune-rotations`) audits `token.rotation_pruned`
  with the token id/name and previous expiry before clearing the old hash.
- **Database users** wrote duplicate, inconsistent rows (`database_user.*` from
  the service plus `database.user_*` from the handler). The service is now the
  single writer using the documented `database.user_created` / `_rotated` /
  `_deleted` actions (metadata has user/privileges, never URLs/passwords).
- **Deploy-hook rotation** no longer writes the hook URL (which contains the
  bearer token) into `deployment.hook_rotated`; it records only the rate limit.
- **Audit subscription secrets** now report `clients`, `has_secret`, and
  `secret_changed`/`secret_set` on updates without the value; clearing a secret
  with an explicit empty/null now actually clears it (`Sometimes<Option<String>>`).
- **User deletion** revokes bound API tokens (and SCIM user deletion does too
  when the user row is removed), recording `revoked_tokens` in `user.deleted` /
  `scim.user.deleted`. Password-reset links audit
  `user.password_reset_requested` on creation.
- **Deletion cascades** now audit `application.deleted` and
  `organization.deleted` (with force/cascaded counts); bucket creation records
  `credentials_set`; provider connection/reconnection records `replaced`;
  dashboard org-secret edits now replicate like the API; the reseal pass audits
  `secrets.resealed` with counts only (dry runs are not audited).

Verified live on kind (`kind-stratus`):

- Expired token **401** wrote `token.expired_rejected` reason `expires_at`;
  rotation overlap expiry wrote reason `rotation_overlap`; pruning command
  cleared 1 previous hash, wrote `token.rotation_pruned`, and the new token
  stayed **200**.
- Production deploy hook rotate/revoke wrote `deployment.hook_rotated`
  `{"rate_limit_per_minute":10}` (no `deploy_` token or URL) and restored
  `enabled: false`.
- Audit subscription create/rotate/clear/delete wrote created/updated/deleted
  rows with `has_secret`/`secret_changed`/`secret_set` and no secret value.
- Throwaway user password update audited `user.password_updated`; deleting the
  user wrote `revoked_tokens: 1`, the bound token immediately returned **401**,
  and its row was removed. Invitation create/revoke, app/bucket create/delete
  (secret removed from Kubernetes), organization delete, org-secret set/remove,
  reseal (`secrets.resealed`, 0 changes), and database user create/rotate/delete
  each produced exactly one canonical row; legacy `database_user.*` rows were
  absent.
- Probe tokens, user, invitation, app, bucket, org, audit subscription,
  database, and audit rows were removed afterwards; production remained scaled
  to 0. Tests **318** control-plane (471 total); 6 pods, 0 Jobs, staging
  HTTP/HTTPS **200**, disk ~5.8 GiB.

## Release supply-chain artifacts (loop 770)

Closed the `docs/23` section 1 item "SBOM generation and secret scan in CI are
present (`make ci`); attach them to the release".

- Added `scripts/secret-scan.py`: dependency-free scan of tracked files (or
  `--path`), skipping lockfiles and built dashboard assets; high-signal rules
  for private keys, `stratus_` tokens, AWS/GitHub/Slack/OpenAI/Google/JWT
  formats plus a placeholder-filtered generic secret assignment rule. It writes
  `dist/secret-scan.json` with redacted previews only and exits non-zero on
  findings. Known public fixtures (the SAML test RSA key, AWS SigV4 example
  key, placeholder values) are allowlisted.
- Added `scripts/release-artifacts.py`: runs `scripts/sbom.py --check` and the
  secret scan, copies release artifacts into the output directory, writes
  `release-manifest.json` (version, component count, scan status, sizes and
  SHA-256 digests) and `SHA256SUMS`, and bundles everything as
  `stratus-<version>-release.tar.gz`. Any scan finding aborts packaging.
- `scripts/chart-publish.sh` now attaches the SBOM, scan report, manifest,
  checksums, and release bundle in `dist/` before pushing the chart to OCI.
  `.github/workflows/provider-release.yml` uses the same packaging for the
  provider draft release; CI (`ci.yml`, `images.yml`) and `make ci` run the
  secret scan and `scripts/test-secret-scan.py` (6 offline tests).
- Updated `deploy/helm/stratus/README.md` (artifact list and consumption),
  `docs/12`, `docs/06`, `docs/10`, `docs/20`, `docs/23`, `docs/26`.

Verified live against a throwaway local Zot on `127.0.0.1:5051` (the dev Zot
was stopped and restored to its stopped state; its catalog still has only
`siren` + `stratus/rust`):

- `STRATUS_CHART_REGISTRY=127.0.0.1:5051/stratus make chart-publish` wrote
  `sbom.cdx.json` (802 components: 711 Rust from 10 lockfiles + 91 Go),
  `secret-scan.json` (`status=clean`, 618 files, 0 findings),
  `release-manifest.json` (version 0.1.0, 3 artifacts), `SHA256SUMS`, and
  `stratus-0.1.0-release.tar.gz` (5 files); pushed and read back
  `stratus/stratus:0.1.0` (digest
  `sha256:55d9334276d03b21fc3c0b34e4471e01227d1b88fe17cab2c8615b07a30e168b`),
  and the probe catalog listed `stratus/stratus` tag `0.1.0`.
- `shasum -a 256 -c SHA256SUMS` reported OK for all four checksummed files;
  `scripts/chart-check.sh`, `scripts/test-secret-scan.py` (6), capacity-plan
  tests, fleet-rehearsal tests, `bash -n`, and `py_compile` all passed.
- Cleaned up the probe Zot container and `dist/`; no Rust rebuild or migration.
  Live checks after cleanup: 6 pods, 0 Jobs, health/staging/HTTPS **200**,
  disk ~3.8 GiB free.

## Upgrade rehearsal (loop 771)

Closed the `docs/23` section 2 item "Upgrade from v0.1 to v0.2 with migrations
and rollback notes". Added `scripts/rehearse-upgrade.sh` (`make
upgrade-rehearsal`) and tightened `docs/28` from the live run.

- The rehearsal applies chart CRDs server-side (`kubectl apply --server-side
  --force-conflicts`), installs release `upgrade-probe` at chart 0.1.0 in its
  own namespace against a throwaway Postgres database from the local kind
  images, and seeds an organization, application, unscoped token, org secret,
  and audit rows through the API. It verifies `/up` and `/api/health`, the
  org/app/token/org-secret rows, and that the release Secret's `APP_KEY` and
  `STRATUS_SECRET_KEY` checksums are recorded.
- It dumps the pre-upgrade database with `scripts/backup-control-plane.sh`
  (106,583 bytes, sha256 `257ac6b5…`), verifies the `.sha256` sidecar, and
  restores into `stratus_upgrade_restore` (47 public tables; organization,
  application, token, and migration counts match) before dropping the scratch
  database.
- A temporary chart copy bumps `Chart.yaml` to 0.2.0; the four local kind
  images are retagged `v0.2` in the node so the pod template rolls without
  rebuilding or reloading images.
- **Phase A (no pending migrations):** `helm upgrade ... --atomic --wait`
  rolled `stratus/control-plane:v0.2`, the migrate init container logged
  `No pending migrations found.`, migration count stayed at 80, and
  health/org/app/token/org-secret/audit/keys were unchanged. `helm rollback 1`
  restored `stratus/control-plane:local` with data intact.
- **Phase B (one pending migration):** dropped `clusters.edge_namespace` and
  removed the `2027_02_26_000000_add_edge_namespace_to_clusters_table` row to
  simulate the new binary's migration. The v0.2 upgrade's init container
  logged `Migrating \`2027_02_26_000000_add_edge_namespace_to_clusters_table\`...`
  and `1 migration ran.`, recreated the column, and preserved all data/keys.
  `helm rollback 1` restored the old pods but the migrated column stayed
  (forward-only rule).
- Findings that tightened `docs/28`: CRDs under `crds/` are not updated by
  `helm upgrade` (apply them server-side before the rollout); the migrate init
  container logs `No pending migrations found.` on a no-op upgrade and runs on
  every pod start; the chart's `lookup` preserves `APP_KEY`/`STRATUS_SECRET_KEY`
  across upgrades; and `helm rollback` after a migration leaves the migrated
  schema in place, so restore or roll forward explicitly.
- Caveat: the dev kind `stratus/*:local` images were built from the loop-629
  Linux smoke-test binary (80 migrations, laravel-rust 0.1.4, predating
  `/llms.txt` and the 19 later migrations in current source), so the script
  simulates one pending migration and does not assert new-binary endpoints.
  Build current Linux images before the real v0.2 release rehearsal.

Verified live on kind:

```
==> install v0.1 release upgrade-probe in upgrade-probe
    migrate init container (fresh install):
      80 migrations ran.
==> seed data and verify org secret
    ok: health, org/app/token/secret present, audit rows, sealing keys and org secret unchanged
    migrations applied: 80; audit rows: 3; org secret stored
==> backup pre-upgrade database and rehearse restore
backup: wrote .../pre-upgrade.sql (106583 bytes, sha256 257ac6b5…)
restore: restored ... into stratus_upgrade_restore (47 public tables)
    backup checksum ok; restored stratus_upgrade_restore row counts match
==> phase A: upgrade to 0.2.0 with no pending migrations
    migrate init container:
      No pending migrations found.
    ok: health, org/app/token/secret present, audit rows, sealing keys and org secret unchanged
    pod image: stratus/control-plane:v0.2; deployed revision: 2
==> phase A rollback: revision 1 with no new migrations
    rolled back to stratus/control-plane:local with data intact
==> phase B: simulate a pending 0.2.0 migration (2027_02_26_000000_add_edge_namespace_to_clusters_table)
    pending migrations: 1 (dropped clusters.edge_namespace)
    migrate init container:
      Migrating `2027_02_26_000000_add_edge_namespace_to_clusters_table`...
      1 migration ran.
    migration applied and clusters.edge_namespace recreated
==> phase B rollback: schema stays migrated (forward-only rule)
    helm rollback restored old pods; migrated column and data remain
==> upgrade rehearsal passed
```

Cleanup removed the release, namespace, both databases, and `v0.2` retags;
live checks after cleanup: 6 pods, 0 Jobs, health/staging HTTP+HTTPS 200, disk
~3.8 GiB free. No Rust rebuild; tests unchanged (318 control-plane / 471
total).

## Environment-level compute attribution (loop 772)

Closed the `docs/23` section 5 item "Environment-level compute attribution
(API requests only)" / `docs/31` v0.2 item.

- `services::usage::environment_report` joins hourly `compute` buckets
  (`environment/{slug}`, `replica_seconds`) with API request buckets attributed
  to environment-scoped tokens. Requests from other tokens stay in
  `unattributed_api_requests`, and the report carries `compute_boundary` /
  `api_request_boundary` strings so the missing compute/request linkage is
  explicit. Supports `days`, `organization`, `application`, `environment`.
- `GET /api/usage/environments` (JSON) and `/usage/environments/export` (CSV),
  CLI `usage-environments` (+ `--output` CSV), MCP `get_environment_usage` and
  `stratus://usage/environments`, plus a dashboard `/usage` table and CSV link.
  OpenAPI + generated Rust client, `/llms.txt`, and `review_fleet_usage` prompt
  updated. Three unit tests cover subject parsing, shares/unattributed totals,
  and CSV output.

Verified live on kind (`kind-stratus`) with throwaway tokens
(`probe-env-usage*`, `probe-unscoped-usage`; deleted afterwards):

```
env token (staging-bound) GET /api/environments/staging/status -> 200
unscoped token GET /api/usage/current -> 200
GET /api/usage/environments?days=30 ->
  staging 7200.0 replica-seconds, 3 requests (token environment_id=8)
  production / siren-pr-7 0.0 compute, 0 requests
  totals 7200.0 compute, 1944 requests, 1941 unattributed
GET /api/usage/environments?days=30&environment=staging ->
  [('staging', 7200.0, 3)], unattributed 0, requests 3
CSV -> staging,siren,1,7200.00,3,0.0015 + __unattributed__ row
CLI usage-environments --days 30 / --output /tmp/...csv -> matching rows
MCP tools/list -> 291 tools (has get_environment_usage)
MCP tools/call get_environment_usage -> staging 7200.0 / 3 requests
MCP resources/read stratus://usage/environments -> 3 environment rows
dashboard /usage?days=30 (logged in) -> 200, props environment_usage staging
  7200.0 / 3, built bundle contains the section and CSV link
```

Cleanup removed the four probe tokens, probe `api_usage_records` rows, and
probe token audit rows (`api_usage_records` probe clients gone; staging
compute 7200.0, API requests 0). Final checks: 6 pods, 0 Jobs, health/staging/
HTTPS **200**, production 0, disk **~3.8 GiB** free. Control plane + CLI + MCP
rebuilt with the watchdog on the SSD target and restarted detached. Tests
**321** control-plane (474 total); MCP 7, CLI 5, client 5; 362 REST operations,
291 tools, 14 static resources, 263 schemas, 307 CLI commands, client 242
models / 362 methods.

## Versioned docs site and per-release changelog (loop 773)

Closed the `docs/23` section 7 item. Added `scripts/docs-site.py`: a
dependency-free static renderer for all `docs/**/*.md` pages, root community
files, `CHANGELOG.md` (as a release-labelled changelog page), and `docs/18`
release notes. It renders headings, tables, nested lists, fenced code,
blockquotes, rewrites relative markdown links to `.html`, links repo files to
GitHub, builds relative sidebar navigation, writes `<version>/site-manifest.json`
with page checksums, merges `<output>/versions.json` plus a version index, and
writes a zero-mtime deterministic `stratus-docs-<version>.tar.gz`.
`scripts/test-docs-site.py` covers rendering/links/changelog, deterministic
build/archive, broken markdown link and broken anchor failures, and version
merge across releases. Wired into `make docs-site`/`make docs-check`,
`make ci`, `scripts/ci-local.sh`, and `.github/workflows/ci.yml`;
`scripts/chart-publish.sh` builds the archive and passes it to
`release-artifacts.py` (manifest kind `docs`). Fixed the `scripts/test-secret-scan.py`
fixture literals that tripped its own secret scan, so release packaging is
clean again.

Verification (no cluster resources created; live checks before and after):

```
make docs-check ->
  docs site check: 51 pages, 52 links verified, 575096 archive bytes, deterministic
  Ran 5 tests ... OK
make docs-site ->
  docs site: v0.1.0 at .../dist/docs/0.1.0 (51 pages, 52 files)
  docs archive: .../dist/stratus-docs-0.1.0.tar.gz (575096 bytes)
python3 -m http.server 8090 -d dist/docs (then removed) ->
  200 / 200 /versions.json /0.1.0/index.html /0.1.0/12-first-install.html
  /0.1.0/changelog.html /0.1.0/adr/0001-control-plane-in-laravel.html
  changelog contains "Release v0.1.0"; versions.json latest 0.1.0
release-artifacts.py --artifact dist/stratus-docs-0.1.0.tar.gz ->
  manifest artifact kind docs; release tar contains 5 files; shasum -c OK
secret scan -> clean (622 files scanned)
```

Cleanup removed `dist/`, probe HTTP server/process, and `/tmp` test output.
Live state unchanged: 6 pods, 0 Jobs, health/staging HTTP+HTTPS **200**, disk
**~4.5 GiB** free. No Rust rebuild; tests unchanged (321 control-plane / 474
total) plus 5 docs-site tests and 6 secret-scan tests.

## Second-cluster disaster recovery drill (loop 774)

Added `scripts/rehearse-disaster-recovery.sh` / `make dr-rehearsal` and wired
its syntax check into `make ci`/CI. The script backs up the live dev
control-plane database, pushes the four first-party images plus a tiny probe
app and Postgres/Valkey images to the dev Zot registry, creates a throwaway
kind cluster (`stratus-dr`) with containerd configured to pull from Zot, and
restores the dump into a fresh database before installing the chart.

Verified live:

```
make dr-rehearsal ->
  source: orgs=1 apps=1 envs=3 tokens=7 deployments=72 migrations=99 sealed_snapshots=6 audit=2850
  backup 1019878 bytes, sha256 verified
  Zot: pushed and verified seven manifests
  restore: 49 public tables; org/app/env/token/deployment/migration counts match source
  chart: migrate init container "No pending migrations found."; control-plane image from host.docker.internal:5050
  restored API + token auth ok; 6 sealed snapshots open with restored key (dry-run unopenable=0)
  DR deploy 250 succeeded from Zot; sealed env decrypted into pod; gateway dr-probe.dr.local HTTP 200
```

Cleanup removed `stratus-dr` and pushed tags, restored catalog `siren` +
`stratus/rust`, global context stayed `kind-stratus`, 6 dev pods, 0 Jobs,
health/staging HTTP+HTTPS **200**; no Rust rebuild; tests unchanged (321
control-plane / 474 total).

## Local release-candidate gate and verification index refresh (loop 775)

Ran the local release-candidate gate on `b58ecc6` (loop 774) and closed the
local `docs/23` section 8 checklist item:

```
make doctor -> all checks passed (kind-stratus, 6 pods, 0 Jobs, port-forwards
  55432/56379/18084/18443, control plane /up, staging 200, production woke 200,
  ws health, 4 GB free, /tmp binaries present, tree clean)
make docs-check -> 5 tests OK, 51 pages, 52 links verified, deterministic
make ci (STRATUS_CI_TARGET=/Volumes/PortableSSD/stratus-ci-target) ->
  All CI checks passed (2m32s cold, 32s warm)
  37 domain, 321 control-plane, 31 operator (474 total), 33 gateway,
  14 api-client, 5 Rust client, 10 secrets, 9 Go provider unit tests
```

`scripts/ci-local.sh` now also runs the Terraform provider step from
`.github/workflows/ci.yml` (gofmt, go vet, go test, provider-release 0.0.0-ci
for linux_amd64), so `make ci` actually mirrors the hosted workflow there.

Regenerated `docs/19` through loop 775 with current line numbers. Live cleanup:
production back to 0/0, 6 pods, 0 Jobs, disk ~4.3 GB; working tree clean, all
16 pending commits pushed to `origin/main`.

## Ralph clean no-candidate exit (loop 776)

Ran the loop-775 ralph test live: with every candidate blocked, the fresh
iteration performed the live checks, appended a "No unblocked candidates"
note to `docs/08-current-state.md`, and stopped without committing; ralph
stopped after one iteration with "made no commit". The note was reverted and
the harness made cleaner.

The prompt now says: when every candidate is blocked, edit no files and reply
with the single line `NO_UNBLOCKED_CANDIDATES`. `scripts/ralph.sh` detects the
sentinel and exits **0** ("no unblocked candidates; stopping cleanly") only when
`HEAD` and the tree are unchanged; a sentinel with changes or a no-commit
iteration without the sentinel still exits **1**.

Verified in a throwaway repo with fake opencode binaries: sentinel/no edits ->
exit 0 and clean tree; sentinel + edit -> exit 1; silent no-commit -> exit 1;
`bash -n scripts/ralph.sh` passed. `docs/08` still records that no unblocked
candidates remain.

## Laravel Rust 0.4 control-plane upgrade (loop 777)

Upgraded the control plane from `laravel-rust` **0.1.4** to **0.4.0** across
0.2, 0.3, and 0.4. Applied the breaking changes from the framework's
`CHANGELOG.md` and `docs/upgrade.md`:

- `apps/control-plane/Cargo.toml` pins `=0.4.0`; `Cargo.lock` refreshed
  (the unified database layer drops the old driver graph).
- `laravel::db::migrations!` moved to module scope in `src/app.rs` and
  `.with_migrations(migrations())`; the migration file-touch note moved with it.
- Renamed `AnyTransaction` to `Transaction` in all 99 migrations (190
  occurrences, `use` + signature).
- Confirmed the app had no `419` / `Page Expired` handlers, no `one_of` /
  `not_one_of` / `contains` validation attributes, no `Ulid`, no
  `TypesenseEngine`, no `sqlx` re-exports, and no `load_where` fields.
- `laravel-rust-reverb` 0.4.0 is still single-process in-memory, so ADR-0006
  and sticky routing are unchanged.

Verified live on kind:

```
cargo fmt --check, cargo clippy -D warnings, cargo check -> clean
cargo test --lib -> 321 passed; 0 failed
make ci (STRATUS_CI_TARGET=/Volumes/PortableSSD/stratus-ci-target) ->
  all checks passed (474 total tests, docs 52 pages/53 links, secret scan clean 626 files)
scripts/build-watchdog.py -- cargo build --release -> Finished in 2m41s
  target on /Volumes/PortableSSD/stratus-release-target
  binary sha256 b5b295add256c56c7b71908a049f1235be3332503be6a5e878245810894c2908
  copied to /tmp/stratus-control-plane, restarted detached
/up -> 200; /api/health without token -> 401 (expected); with token -> 200
login page -> 200; POST /login without CSRF -> 403 + x-csrf-error: token-mismatch
POST /login with CSRF + stratus-dev -> 302 /; /tokens /usage /schedules -> 200
throwaway token created (id 224), GET /api/applications & /api/organizations -> 200,
  deleted via web (302 /tokens), reuse -> 401; no probe rows left
staging HTTP 200, staging HTTPS 200; 6 pods, 0 Jobs
```

Tests unchanged: 321 control-plane (474 total). No Siren changes (`../laravel-rust`
stays on 0.2.0); docs/08 updated with the handoff.

## Siren Laravel Rust 0.4 upgrade (loop 778)

Upgraded Siren (`../laravel-rust`) from `laravel-rust` **0.2.0** to **0.4.0**
(crate requirement `0.4`, lockfile refreshed offline). Applied the breaking
changes from the framework's `docs/upgrade.md` (v0.3 and v0.4):

- Renamed `AnyTransaction` to `Transaction` across all 14 migrations (`use` +
  signatures). No `sqlx` imports, `Ulid`/`ulid` usage, `one_of` validation
  attributes, `TypesenseEngine`, `load_where`, `419`/`Page Expired` handlers,
  or CSRF error handlers existed.
- Updated `RequestGuard::user` in `src/http/guards.rs` to take
  `&mut Request` (v0.4 trait signature).
- Route table now includes the framework's `/api/{fallback}` JSON 404 handler
  and the web fallback remains unchanged.
- Siren docs updated (`README.md`, `docs/README.md`,
  `docs/phase-0-checklist.md`: 0.4.0 and the E8 upgrade row).

Verified locally:

```
cargo update --offline -p laravel-rust --precise 0.4.0 -> laravel-rust 0.4.0
cargo fmt --check -> clean
cargo clippy --all-targets -- -D warnings -> clean (38s)
cargo test -> 93 passed; 0 failed (isolated siren_test DB on
  stratus-postgres; database dropped afterwards)
cargo run -- route:list -> OK, includes /api/{fallback}
```

Siren commit: `fd8ff84` (`Upgrade to Laravel Rust 0.4`).

Live rollout is still pending: staging continues to run deployment 249
(`siren:linux`, laravel-rust 0.2.0) with HTTP/HTTPS **200**. Building the
Linux Siren image needs the `stratus/rust:1.100-bookworm` builder image, but
Docker Hub pulls are blocked and the local Zot registry returns **503**
because its bind-mounted storage path `/Volumes/PortableSSD/stratus-zot/registry`
is missing. Restoring that builder image, building and deploying `siren:linux`
is the next step.

## Siren Laravel Rust 0.4 live rollout (loop 779)

Restored the local Zot registry and rebuilt/deployed Siren from commit
`fd8ff84` (Laravel Rust 0.4.0).

- Zot was returning **503** even after restart because the external SSD
  (exFAT/fskit) bind mount listed top-level entries but every subdirectory
  read failed inside the container with `Path not found`. Copied the `siren`
  and `stratus` repository trees into a fresh `/Volumes/PortableSSD/stratus-zot/registry`
  directory (dropping the 3.4 GB `_trivy` cache), restarted `stratus-zot`, and
  `/v2/_catalog` returned **200** with `siren` (`manual-180`) and
  `stratus/rust` (`1.100-bookworm`).
- Loaded the cached `moby/buildkit:rootless` image from the kind node into
  Docker, started BuildKit on `127.0.0.1:1234`, synced `../laravel-rust`
  (`fd8ff84`) to `/tmp/siren-build-src`, and deployed staging with a build
  (`POST /api/environments/staging/deploy {}`).
- BuildKit pulled the base image from Zot, ran `npm ci`, `npm run build`, and
  `cargo build --release`, and pushed
  `host.docker.internal:5050/siren:manual-250`
  (`sha256:ae1055d3ce7b2d03f279813a6ae3b15c4f6b04d56f3145db230515bafebb29af`).
- Deployment **250** reached `succeeded` (deploy command `siren migrate --force`
  passed, rollout became ready). Staging pod `staging-fb4cb8cc6-dw78m` is
  `1/1 Running` on the new image; `staging-reverb` remains on `manual-180`.

Verified live on kind:

```
kubectl get deploy staging -> host.docker.internal:5050/siren:manual-250
GET /up -> 200
GET /siren (Host staging.siren.local) -> 200, 4579 bytes, "Siren Demo status"
GET /siren HTTPS -> 200; GET /up HTTPS -> 200
GET /api/version -> {"laravel":"0.4.0"}
6 pods in default, 0 Jobs, 0 approvals; production remains scale-to-zero
Zot tags: siren [manual-180, manual-250], stratus/rust [1.100-bookworm]
cleanup: BuildKit container removed, registry.old and probe temp files removed
disk: ~4.1 GB free on / (host), ~3.6 GB free in Docker VM
```

No Stratus code or tests changed (321 control-plane / 474 total).

## Laravel PHP runtime Phase 0 (loop 780)

Shipped the Phase 0 runtime abstraction from `docs/37-laravel-php-runtime-plan.md`:

- Added `packages/runtime-specs/php-laravel.yaml` (PHP 8.5/8.6, composer +
  Laravel detection, Nginx + PHP-FPM entrypoint, migrate default, health,
  queue, scheduler).
- Added `stratus_domain::RuntimeKind` (`laravel-rust`, `php-laravel`) and
  `BuildRuntime::LaravelPhp` / `BuildSpec::laravel_php("8.5")` with a PHP
  Dockerfile renderer (composer/npm cache mounts, no Cargo, `/usr/local/bin/php-entrypoint`,
  `php artisan migrate --force` deploy command). Laravel Rust plans are
  unchanged.
- Control-plane applications accept `runtime` on create/update/import
  (unknown values are 422), export/duplicate preserve it, build-plan and
  deploy select the runtime plan, and the GitHub detector returns `php-laravel`
  (supported) when `composer.json` requires `laravel/framework`; plain PHP
  stays unsupported with a reason.
- Doctor dispatches by runtime: existing Laravel Rust rules are untouched;
  PHP gets initial rules for `APP_DEBUG`, `APP_KEY`, PHP version matrix,
  SQLite in production, file cache/session with replicas, database queue
  replicas, ephemeral local disk, Reverb broadcast mismatch, and trusted
  proxies.
- CLI (`ship --runtime`, `app-update --runtime`), MCP `update_application`,
  dashboard runtime selector, OpenAPI schemas, and generated Rust client
  descriptions updated.

Verified live on kind with the rebuilt/restarted control plane:

```
GET /up -> 200; staging /siren -> 200; 6 pods
POST /api/applications runtime=php-laravel -> 200, runtime php-laravel
GET /api/applications/php-phase0-probe/build-plan ->
  binary php-entrypoint, deploy `php artisan migrate --force`
  FROM ghcr.io/stratus/php:8.5-fpm-bookworm; composer cache mount true; cargo false
POST /api/applications runtime=node -> 422 unsupported runtime
PATCH runtime=python -> 422; PATCH laravel-rust -> php-laravel round trip ok
POST /api/applications/import/preview runtime=ruby -> 422
GET /api/environments/staging/doctor -> warnings (Rust rules unchanged)
DELETE /api/applications/php-phase0-probe -> 204; /api/applications back to [siren]
CLI `app-update --help` and `ship --help` list `--runtime`; `apps` lists siren
MCP rebuilt and restarted detached on 127.0.0.1:8081
```

Tests: domain **42** (was 37), control-plane **329** (was 321), operator 31
unchanged; `cargo fmt --check`, clippy, generated client (5 tests), CLI/MCP
checks, frontend types/build. No operator/gateway changes; disk ~2.4 GB free
on `/` (release target on the SSD). Probe application removed; 6 pods, 0 Jobs.

## Ralph sentinel false-positive fix (loop 781)

The 1h ralph run after PHP Phase 0 stopped after one iteration because the
sentinel check scanned the whole loop log with `grep -q
NO_UNBLOCKED_CANDIDATES`; the agent had read `docs/08`, whose loop-776 note and
PHP handoff contain that string, so a clean committed iteration looked like a
no-candidate stop. Changed `scripts/ralph.sh` to `has_no_unblocked_sentinel`:
strip ANSI codes, trim, and match a standalone `NO_UNBLOCKED_CANDIDATES` only
in the last five non-empty lines.

Verified in a throwaway repo with fake opencode binaries: a work iteration
whose output quotes the docs sentinel text now completes 2/2 iterations
(exit 0, commits made); a true sentinel with clean tree exits 0 after one
(0 completed); sentinel + commit exits 1; silent no-commit exits 1. `bash -n`
passed; `docs/09` documents the final-line rule.

Cleaned internal disk: removed go-build (754M), pnpm (431M), Homebrew (133M),
com.apple.python (184M) caches and `/private/tmp/lr-check` + `.nx`; ran Docker
builder/image prune. Disk 2.3 GB -> 3.9 GB free host (1.51 GiB freed).
No product code/tests changed; 474 total tests unchanged.

## Laravel PHP runtime Phase 1 — base image matrix (loop 782)

Shipped the PHP base image slice from `docs/37-laravel-php-runtime-plan.md`:

- Added `deploy/images/php/` with the Debian bookworm PHP-FPM base image
  (`ARG PHP_VERSION=8.5` / `8.6`, `ARG NODE_VERSION=22` / `24`), Nginx,
  Composer 2, Node 22 default, MySQL/Postgres clients, and the Laravel
  extension set (`bcmath ctype curl dom exif fileinfo gd intl mbstring openssl
  pcntl pdo_mysql pdo_pgsql pgsql redis sodium xml zip opcache`) checked at
  build time. Runs as `1000:1000` in `/workspace` with writable `storage/` and
  `bootstrap/cache/`. OCI and `dev.stratus.*` labels carry the PHP/Node
  versions, runtime, and user.
- Added a Phase 1 `php-entrypoint` stub with `--check` and Nginx (8080) +
  PHP-FPM supervision, plus Nginx, PHP-FPM, and `php.ini` production configs.
- Added `scripts/build-php-image.sh` (build 8.5/8.6, `--push` to local Zot,
  `--load-kind`, `--node 24`) and `STRATUS_BUILD_BASE_IMAGE_PHP` (runtime-
  specific local override used by deploy and the build-plan endpoint; Rust
  keeps `STRATUS_BUILD_BASE_IMAGE`). Updated `scripts/dev.sh` docs, image
  workflow (`php-base` 8.5/8.6 multi-arch matrix with SBOM/secret-scan steps),
  `scripts/test-php-image.py` fixture snapshot, and `make ci`/CI shell checks.
- Updated `deploy/images/README.md`, `docs/17`, `docs/30`, `docs/31`,
  `docs/33`/`docs/37` status, and the handoff.

Verified live on kind with the rebuilt/restarted control plane:

```
docker build PHP 8.5 -> stratus/php:8.5-fpm-bookworm (1m24s)
docker run --rm stratus/php:8.5-fpm-bookworm php-entrypoint --check
  -> stratus php runtime ok: PHP 8.5.13, Node v22.24.0, Composer 2.11.4
docker run --rm ... id
  -> uid=1000(app) gid=1000(app) groups=1000(app)
labels: 8.5 22 php-laravel 1000:1000
nginx+php-fpm smoke (index.php mounted at /workspace/public):
  GET / -> 200, body "php-ok 8.5.13"
Zot push host.docker.internal:5050/stratus/php:8.5-fpm-bookworm ->
  digest sha256:3ba405e6dfc875fdb25fc03dd02ebeddbf9633a4b35dd52f4003aea41d486365
GET /v2/_catalog -> {"repositories":["siren","stratus/php","stratus/rust"]}
GET /v2/stratus/php/tags/list -> {"tags":["8.5-fpm-bookworm"]}
kind Pod php-base-probe (image host.docker.internal:5050/stratus/php:8.5-fpm-bookworm)
  phase=Succeeded, imageID ...@sha256:3ba405e6...,
  logs "stratus php runtime ok: PHP 8.5.13, Node v22.24.0, Composer 2.11.4"
  pod deleted; node image removed with crictl rmi; local Docker tag removed
control plane rebuilt via watchdog (1m22s), restarted detached with
  STRATUS_BUILD_BASE_IMAGE_PHP=host.docker.internal:5050/stratus/php:8.5-fpm-bookworm
GET /up -> 200; staging /siren HTTP/HTTPS -> 200; 6 pods, 0 Jobs
GET /api/applications/siren/build-plan -> FROM host.docker.internal:5050/stratus/rust:1.100-bookworm
POST /api/applications (php-phase1-probe, runtime php-laravel) -> 200
GET /api/applications/php-phase1-probe/build-plan ->
  binary php-entrypoint, deploy php artisan migrate --force,
  FROM host.docker.internal:5050/stratus/php:8.5-fpm-bookworm,
  composer cache true, cargo false
DELETE /api/applications/php-phase1-probe -> 204; apps back to [siren]
```

PHP 8.6 was validated statically (`docker manifest inspect
php:8.6-fpm-bookworm`, fixture/workflow/runtime-spec snapshot) but not built
inside the Docker VM because only ~2.5 GB was free; build it with
`scripts/build-php-image.sh 8.6 --push` when disk allows.

Tests: domain **43** (+1), control-plane **331** (+2), operator 31; 490 total;
new `scripts/test-php-image.py` (1). `test-php-image.py` output: `ok: php base
image matrix (2 tags, 19 extensions) matches fixture, runtime spec, workflow,
and local path`. Probe app/pod/temp files cleaned; Zot retains the built
`stratus/php:8.5-fpm-bookworm` tag for Phase 2. Disk ~4.1 GB free on `/`
(~3.6 GB in the Docker VM); tree clean.

## Laravel PHP runtime Phase 2 — build plan and Dockerfile (loop 783)

Shipped `docs/37` Phase 2 in `stratus-domain` and the control plane:

- PHP Dockerfile declares optional BuildKit secret mounts for `composer_auth`
  and `npm_token` (`mode=0444` for the uid-1000 base image), exports
  `COMPOSER_AUTH` from the mounted secret and writes a temporary
  `/tmp/stratus-npmrc` for npm. Non-secret build env renders a temporary
  `/workspace/.env` (`BuildSpec.build_env`, single-quoted safely) and is
  removed before the RUN layer commits. Secret keys (`*_KEY`, `*_SECRET`,
  `*_TOKEN`, `*_PASSWORD`, `*_PRIVATE`, `*_AUTH`, `*_CREDENTIAL`), credential
  URLs, invalid keys, and control characters are filtered out.
- Config cache decision: build-time config caching is skipped by default
  (`ENV STRATUS_CONFIG_CACHE=runtime`); the Phase 3 entrypoint runs
  `php artisan optimize` after rendering runtime `.env`.
  `STRATUS_PHP_CONFIG_CACHE=build` opts into build-time `php artisan optimize`.
  Laravel Rust plans/Dockerfiles are unchanged.
- `BuildPlan` exposes `build_env`, `build_secrets`, and `config_cache`;
  `GET /api/applications/{app}/build-plan?environment=<slug>` and deploy-time
  PHP plans hydrate only that environment's non-secret variables. Per-app
  `build_commands` still override. OpenAPI, generated Rust client, and TS
  schema updated.
- Fixed a real build bug found live: the PHP base image runs as uid 1000, so
  `COPY --chown=1000:1000 . /workspace` replaces the non-root-failing
  `chown -R 1000:1000 /workspace`.
- Added deterministic Dockerfile snapshots in
  `crates/domain/tests/fixtures/php-dockerfile*.txt`; updated
  `packages/runtime-specs/php-laravel.yaml`, `scripts/test-php-image.py`, and
  `docs/17`.

Verified live on kind (control plane rebuilt via watchdog 1m13s, restarted
detached):

```
POST /api/applications (php-phase2-probe, runtime php-laravel) -> 200
PATCH build_commands -> 200
POST /api/applications/php-phase2-probe/environments (probe) -> 200 with
  APP_NAME/ASSET_URL plus APP_KEY/DATABASE_URL/STRIPE_SECRET/NPM_TOKEN
GET .../build-plan?environment=probe -> 200: build_env only APP_NAME+ASSET_URL,
  build_secrets [composer_auth, npm_token], config_cache false,
  Dockerfile secret mounts + printf .env + rm -f .env + ENV STRATUS_CONFIG_CACHE=runtime;
  no secret values in plan JSON or Dockerfile
GET .../build-plan -> 200 empty build_env; ?environment=missing -> 404
GET /api/applications/siren/build-plan -> 200 unchanged Rust Dockerfile
  (no secret mounts, no .env, no STRATUS_CONFIG_CACHE)
BuildKit 0.35.1 built the generated Dockerfile against Zot
  host.docker.internal:5050/stratus/php:8.5-fpm-bookworm with both secrets:
  build verified .env had only APP_NAME/ASSET_URL (no APP_KEY/DATABASE_URL/
  STRIPE_SECRET/NPM_TOKEN), secret hashes matched COMPOSER_AUTH + npmrc;
  final tar had no workspace/.env, /tmp/stratus-npmrc, or secret strings;
  build log had no secret values. A second build without --secret succeeded
  with optional mounts and the same .env cleanup.
DELETE /api/applications/php-phase2-probe -> 204; apps [siren], no probe CRs/secrets
buildkit container removed; 6 pods, 0 Jobs, /up + staging HTTP/HTTPS 200;
disk ~4.0 GB free host / ~2.7 GB Docker VM
```

Tests: domain **50** (+7), control-plane **335** (+4), operator 31,
php-image 1; `cargo fmt --check`, clippy, domain/control-plane tests, and
`test-php-image.py` pass.

## Laravel PHP runtime Phase 3 — runtime entrypoint (loop 784)

Shipped `docs/37` Phase 3 in `deploy/images/php`:

- Replaced the Phase 1 `php-entrypoint` stub with the runtime supervisor:
  creates `storage/` + `bootstrap/cache/` dirs, renders `/workspace/.env`
  atomically from the container's runtime env (double-quoted escapes for
  `\`, `"`, `$`, CR/LF/TAB/FF/VT; mode 0600 owned by uid 1000; filters
  PATH/HOME/base-image `PHP_*`/Kubernetes service-link/`STRATUS_PHP_*`
  variables; never logs values), and skips anything not injected at runtime.
- Runs `php artisan optimize` after the `.env` render only when
  `STRATUS_CONFIG_CACHE=runtime` (set by the PHP Dockerfile renderer);
  `build`/unset skips it. Computes PHP-FPM `pm.max_children` from the cgroup
  v2/v1 memory limit (`floor(memory_mb / 30)`, clamped 2-512, default 4 when
  unlimited) with `PHP_FPM_MAX_CHILDREN` override, renders a runtime pool
  config under `/tmp/stratus/php-fpm.conf`, and runs `php-fpm -F -y` + Nginx
  `-g 'daemon off;'`.
- Forwards Nginx/PHP-FPM logs to stdout/stderr and tails
  `storage/logs/laravel.log` to stdout as a Laravel fallback
  (`STRATUS_PHP_FORWARD_LOGS=0` disables). Traps `TERM`/`INT`/`QUIT`, sends
  `SIGQUIT` to drain Nginx + PHP-FPM, waits up to
  `STRATUS_PHP_SHUTDOWN_TIMEOUT` (default 30s), then escalates.
- Dockerfile adds `STOPSIGNAL SIGTERM` (the upstream php-fpm image inherits
  `SIGQUIT`, which made `docker stop` skip the shell trap in the first live
  run). `--check` now also validates the rendered PHP-FPM config.
- Updated `deploy/images/php/README.md`, `scripts/test-php-image.py` Phase 3
  assertions, `docs/37`, `docs/30`, `docs/31`, `docs/16`, `docs/17`, and the
  handoff.

Verified live on kind with a throwaway PHP fixture image built `FROM` the Zot
`stratus/php:8.5-fpm-bookworm` base (`artisan optimize` + `/up` + `/env` +
`/log`) and deployed as a 512Mi kind Pod with `STRATUS_CONFIG_CACHE=runtime`
(control plane image refreshed in local Docker from the Zot php base because
Docker Hub pulls are blocked; canonical Dockerfile builds the same files):

```
docker run --rm --memory=512m stratus/php:8.5-fpm-bookworm php-entrypoint --check
  -> php-fpm pm.max_children=17 (memory 512MB)
  -> stratus php runtime ok: PHP 8.5.13, Node v22.24.0, Composer 2.11.4
local fixture: /up 200; .env 0600 uid 1000 with only runtime keys
  (APP_ENV/APP_KEY/APP_URL/DB_HOST/DB_PASSWORD/SPECIAL); quote/backslash/$
  /newline/tab escaped as \" \\ \$ \n \t; optimize marker written after .env;
  PHP_FPM_MAX_CHILDREN=3 -> pm.max_children=3 valid; STRATUS_CONFIG_CACHE=build
  skipped optimize; storage/logs/laravel.log tail appeared in docker logs;
  docker stop exit 0 in ~3.1s with "received shutdown signal, draining"
kind Pod php-phase3-probe 1/1 Running (image 512Mi limit):
  logs: rendered 5 environment value(s) into /workspace/.env (mode 0600)
        running php artisan optimize after .env render; fixture artisan optimize ok
        php-fpm pm.max_children=17 (memory 512MB)
  /up 200 {"status":"up","php":"8.5.13","fpm":"fpm-fcgi"}
  .env mode 600 owner 1000:1000; only APP_URL/SPECIAL/APP_ENV/APP_KEY/DB_HOST
  (base-image, Kubernetes service-link, and STRATUS_* vars filtered)
  /env optimized=true dirs=[true,true,true,true,true]; stat 600 1000:1000
  /tmp/stratus/php-fpm-pool.conf pm.max_children=17 start=4 min_spare=4
  max_spare=8; php-fpm -t -y ok
  /log -> storage/logs/laravel.log tailed into kubectl logs
  sh -c 'kill -TERM 1' -> pod Succeeded, container exit 0 Completed,
  logs "received shutdown signal, draining" + FPM "Finishing ... exiting"
cleanup: probe pod, Zot php-phase3-fixture repo/tags (DELETE 202), kind node
  fixture images via crictl rmi, local Docker images/tags and /tmp fixture
  removed; Zot catalog back to siren, stratus/php, stratus/rust (php tag
  digest sha256:a3a6c638bba8267db08325d4a7f4a0cdaf11238298a4e16632e3dea7794b80ab);
  6 default pods, 0 Jobs, health/staging HTTP+HTTPS 200, disk ~3.2 GB free on /
```

Tests: php-image 1 (extended static Phase 3 assertions, `sh -n` clean);
domain **50**, control-plane **335**, operator 31 unchanged (no Rust source
changes). Next: Phase 4 deploy lifecycle wiring, PHP version setting, and
resource `DB_*`/`REDIS_*`/`REVERB_*` env aliases.

## Laravel PHP runtime Phase 4 — deploy lifecycle, PHP version, env aliases (loop 785)

Shipped `docs/37` Phase 4:

- `crates/domain/src/resources.rs`: pure URL-derived Laravel aliases —
  `database_env_aliases` (`DB_CONNECTION` pgsql/mysql, `DB_HOST`, `DB_PORT`,
  `DB_DATABASE`, `DB_USERNAME`, `DB_PASSWORD`, percent-decoded) and
  `redis_env_aliases` (`REDIS_HOST`, `REDIS_PORT`, `REDIS_PASSWORD`,
  `REDIS_DB`, `REDIS_CACHE_DB` with `1` for the default DB), plus
  `sync_database_aliases` / `sync_redis_aliases` that update derived keys
  while preserving explicit user overrides.
- Operator managed Database/Cache env secrets now emit `DATABASE_URL`/
  `REDIS_URL` **and** the aliases; external database/cache attachments in the
  control plane do the same; preview database creation/refresh syncs `DB_*`
  aliases whenever the branch `DATABASE_URL` changes. Reverb already emits
  both `REVERB_*` and `PUSHER_*`.
- PHP version setting: `PHP_VERSION` from environment variables selects the
  base image (`8.5` default, `8.6`, patch forms like `8.5.13` normalize to
  `8.5`); unsupported versions return **422** on `build-plan?environment=` and
  on deploy before a deployment row is queued. `STRATUS_BUILD_BASE_IMAGE_PHP`
  still overrides the full base image for local builds.
- PHP environments created without explicit probe overrides default to
  `healthInitialDelaySeconds=10`, `healthPeriodSeconds=5` (path `/up`);
  default deploy command remains `php artisan migrate --force`.

Verified live on kind with the rebuilt/restarted control plane and operator:

```
POST /api/applications php-phase4-probe runtime=php-laravel -> 200
GET  build-plan -> binary php-entrypoint, deploy `php artisan migrate --force`,
  FROM host.docker.internal:5050/stratus/php:8.5-fpm-bookworm (dev override)
POST /api/applications/php-phase4-probe/environments probe-env
  env {PHP_VERSION:8.6, APP_KEY, APP_DEBUG:false} -> 200
kubectl environment probe-env:
  healthInitialDelaySeconds=10 healthPeriodSeconds=5 env.PHP_VERSION=8.6
GET  build-plan?environment=probe-env -> build_env includes PHP_VERSION=8.6
  (dev STRATUS_BUILD_BASE_IMAGE_PHP override keeps the local 8.5 image tag)
PATCH env PHP_VERSION=8.2 -> 200
GET  build-plan?environment=probe-env -> 422
  "PHP version `8.2` is not available in the base image matrix; use 8.5 or 8.6"
POST /api/environments/probe-env/deploy -> 422 (no deployment queued)
POST external database p4-ext-db -> secret p4-ext-db-env:
  DATABASE_URL + DB_CONNECTION=pgsql DB_HOST=db.example.test DB_PORT=5432
  DB_DATABASE=acme DB_USERNAME=app DB_PASSWORD=<redacted>
POST external cache p4-ext-cache -> secret p4-ext-cache-env:
  REDIS_URL + REDIS_HOST=valkey.example.test REDIS_PORT=6379
  REDIS_PASSWORD=<redacted> REDIS_DB=2 REDIS_CACHE_DB=2
cleanup: probe app/env/db/cache deleted (204); app list back to [siren];
  secrets removed; 6 pods, 0 Jobs, health/staging HTTP+HTTPS 200
```

Note: during the first live pass a deploy was queued against the 8.2 env in
the same second as the PATCH; it was cancelled (deployment 251) and the
validated path returned 422 on retry. Probe deployment/env removed.

Tests: domain **56** (+6), control-plane **337** (+2), operator **31**
(extended alias assertions); fmt/clippy/tests clean. Next: Phase 5 deploy
lifecycle fixture, zero-downtime/rollback/wake.

## Laravel PHP runtime Phase 5 — deploy lifecycle fixture (loop 786)

Shipped `docs/37` Phase 5:

- Added a committed Laravel-contract fixture app at
  `deploy/images/php/fixtures/laravel-app/` (`composer.json`, executable
  `artisan` with `migrate --force` / `optimize` / `schedule:list`, and
  `public/index.php` serving `/up`, `/`, `/env`, `/log`). `migrate` connects
  with the injected `DB_*` aliases, creates an idempotent migration table, and
  prints `fixture migrate ok`; `/env` reports DB/Redis connectivity, alias
  presence, config-cache marker, and rendered `.env` mode/owner/keys without
  leaking secrets. Extended `scripts/test-php-image.py` snapshot checks.
- Fixed a gateway wake race found live: with a short `sleepTimeoutSeconds`,
  `idle_watcher` could scale a host back to zero while `wake_environment` was
  still waiting for its rollout (PHP-FPM warm-up exceeds a 5s timeout). The
  gateway now tracks `waking` hosts, skips idle scale-down during a wake, and
  resets the idle clock when the wake completes (`should_scale_down` unit test;
  gateway source has the fix, running dev gateway image predates the rebuild).

Verified live on kind: git repo served over local `git daemon` and built in a
cluster build Job (`phpfx:manual-252`/`manual-253`, base
`host.docker.internal:5050/stratus/php:8.5-fpm-bookworm`, build command
`composer validate && test -f artisan`). Created `phpfx` (`php-laravel`,
`git://host.docker.internal:9418/php-fixture.git`) with external Postgres
`phpfx-db` (`phpfx` database on `stratus-postgres`) and external Valkey
`phpfx-cache` (db 3), environment `phpfx-env` on `phpfx.siren.local` with
`FIXTURE_RELEASE=v1`, `APP_KEY`, resources `[phpfx-db, phpfx-cache]`:

```
deploy 252 succeeded; audit deployment.commands:
  command="php artisan migrate --force" output="fixture migrate ok table=stratus_fixture_migrations rows=1"
psql phpfx: stratus_fixture_migrations -> (1, v1)
/up -> 200; /env -> release=v1 app_env=production db_ok=true db_rows=1 redis_ok=true
  config_cached=true config_release=v1 env_file_mode=600 env_file_owner=1000
  db_aliases all true (pgsql, DATABASE_URL + DB_*); redis_aliases all true
  env_file_keys 19 keys (APP_KEY/DB_*/REDIS_*/APP_URL/FIXTURE_RELEASE...)
pod logs: rendered .env (mode 0600), php artisan optimize release=v1,
  php-fpm pm.max_children=4, forwarded "[...] fixture log line release=v1"
zero-downtime redeploy v2 (deployment 253): 1392/1392 HTTP 200, releases v1->v2
rollback to release 252 (deployment 254): 648/648 HTTP 200, releases v2->v1,
  image manual-252 restored, /env release=v1 config_release=v1 db_rows=1
  (rollback skipped migrate; config snapshot restored)
scale-to-zero (sleep_timeout 30s): idle -> spec.replicas=0 / 0 pods;
  first /up -> 200 in 12.06s, spec.replicas=1, ready=1, /env still healthy
cleanup: app/env/resources/secrets deleted (cascade), phpfx DB dropped,
  Zot manual-252/253 manifests deleted, buildkit + phpfx node images removed,
  git daemon stopped; catalog [siren, stratus/php, stratus/rust]; 6 pods,
  0 Jobs, health/staging HTTP+HTTPS 200, host disk ~1.8 GB free
```

Tests: php-image 1 (extended fixture checks); gateway wake test passes (33 lib
+ 15 bin). No control-plane/operator/CLI/MCP rebuild needed. Next: Phase 6
queues/Horizon, scheduler, worker sizing.

## Laravel PHP runtime Phase 6 — queues, scheduler, worker sizing (loop 787)

Shipped `docs/37` Phase 6:

- Added `services/runtime_commands.rs` in the control plane: Laravel PHP
  environments default to `schedulerCommand: ["php","artisan","schedule:run"]`
  on create unless overridden; the scheduler run API uses the configured
  command or `php artisan schedule:run`, and `schedule:list` dispatches to
  `php artisan schedule:list` for PHP (`laravel-rust` behavior unchanged).
- New `php-laravel` queues default to
  `["php","artisan","queue:work","--queue=<name>"]` in both dashboard and API
  create paths; explicit `command` overrides are preserved (Horizon opt-in uses
  `["php","artisan","horizon"]` and must stay awake, never paused/scaled to 0).
- Operator queue worker Deployments inherit the environment CPU/memory
  requests/limits, run non-root with `allowPrivilegeEscalation: false`, and get
  a 90 s termination grace so the current job finishes on SIGTERM.
- Fixture `artisan` now supports `schedule:run` and `queue:work`
  (`--once`/`--stop-when-empty` records a row in `stratus_fixture_jobs`
  via `DB_*` aliases; long-running mode prints started/idle and exits on
  SIGTERM); `scripts/test-php-image.py` asserts the new commands.

Verified live on kind (control plane + operator rebuilt via watchdog, restarted
detached): built a throwaway fixture image `FROM` the Zot PHP base and pushed
`stratus/php-fixture:phase6`; created `phpq6` (`php-laravel`) and environment
`phpq6-env` (`scheduler: true`, `cpu_request: 100m`, `memory_limit: 256Mi`,
`FIXTURE_RELEASE=phase6`, Postgres aliases to `stratus-postgres`). Results:

```
CR phpq6-env scheduler=true schedulerCommand=["php","artisan","schedule:run"]
CronJob phpq6-env-scheduler command ["php","artisan","schedule:run"]
POST /api/environments/phpq6-env/scheduler/run -> 200
  audit/job log "fixture schedule:run ok"
POST /api/environments/phpq6-env/schedule -> 200 command "php artisan schedule:list"
  log "fixture schedule: no scheduled commands"
kubectl create job --from=cronjob/phpq6-env-scheduler -> "fixture schedule:run ok"
POST /api/applications/phpq6/queues (queue_name notifications) -> 200
  spec.command ["php","artisan","queue:work","--queue=notifications"]
Deployment phpq6-workers command ["php","artisan","queue:work","--queue=notifications"]
  resources limits.memory=256Mi requests.cpu=100m grace=90
  pod 1/1 Running, log "fixture queue:work started queue=notifications"
POST commands "php artisan queue:work --queue=notifications --once" ->
  log "fixture queue:work ok queue=notifications"; DB stratus_fixture_jobs
  count=1 max(queue)=notifications; pod env APP_ENV/FIXTURE_RELEASE present
```

Cleanup: app deleted (204 cascades env/queue/CR/Deployment/CronJob/commands/
secrets), fixture table dropped, Zot `stratus/php-fixture` manifest deleted and
catalog back to `[siren, stratus/php, stratus/rust]`, local Docker fixture/base
images and kind node fixture image removed, temp fixture dir removed; 6 pods,
0 Jobs, health/staging HTTP+HTTPS 200, host disk ~4.7 GB free.

Tests: control plane **339** (net +2: runtime command tests replace the moved
`commands.rs` scheduler tests and add queue default tests), operator **32**
(+1 sizing test, queue worker assertions extended); php-image 1 extended;
fmt clean; clippy passes with pre-existing warnings in unrelated files.
Next: Phase 7 Octane/FrankenPHP mode + worker sizing/override
(deploy-time `schedule:list` wake capture is a follow-up).

## Laravel PHP runtime Phase 7 — Octane/FrankenPHP mode and worker sizing (loop 788)

Shipped `docs/37` Phase 7:

- Added `PHP_RUNTIME=fpm|octane` (default `fpm`) validated on build-plan and
  deploy (`422` for unsupported values), selecting the
  `ghcr.io/stratus/php:{php}-octane-bookworm` FrankenPHP base variant and
  baking `ENV PHP_RUNTIME=octane` into the generated Dockerfile. Added fast
  entrypoint bootstrap/cache support to the existing PHP plans.
- Added `deploy/images/php/Dockerfile.octane` (FrankenPHP/Caddy base, same
  Composer/Node/Laravel extensions/uid 1000/entrypoint), `--server octane` in
  `scripts/build-php-image.sh`, the `php-base` workflow matrix entries
  (`8.5`/`8.6` `-octane-bookworm`), runtime-spec server block, and snapshot/
  fixture checks (`scripts/test-php-image.py`).
- Extended `php-entrypoint` with Octane mode: reads `PHP_RUNTIME`, computes
  workers as one third of the FPM pool (`floor(memory_mb/30)` clamped 2..512,
  minimum 1) or honors `OCTANE_WORKERS` / `LARAVEL_CLOUD_OCTANE_WORKERS`
  (clamped 1..512), starts `php artisan octane:start --server=frankenphp
  --host=0.0.0.0 --port=8080 --workers=<n>` in place of Nginx + PHP-FPM,
  supervises it, shares `.env` rendering/optimize/log forwarding/graceful
  `SIGTERM` drain, skips internal knobs in `.env`, and validates the
  `frankenphp` binary in `--check` mode.
- Control-plane validation (`resolve_php_runtime`, `resolve_octane_workers`)
  rejects invalid `PHP_RUNTIME` and worker values before a deployment queues;
  the fixture app now supports `octane:start` (execs a built-in PHP server on
  the requested host/port) and reports `php_runtime`/`octane_workers` on
  `/env`. Domain adds `php_octane_workers` and Octane Dockerfile snapshots.

Verified live on kind (control plane rebuilt via watchdog 1m14s and restarted
detached; Zot `stratus/php:8.5-fpm-bookworm` refreshed with the updated
entrypoint; throwaway fixture image `stratus/php-fixture:phase7` built from
Zot and pushed; created `phpoct` runtime `php-laravel` with probe environments):

```
GET /api/applications/phpoct/build-plan?environment=phpoct-invalid -> 422
  PHP runtime `swoole` is not supported; use fpm or octane
POST /api/environments/phpoct-invalid/deploy -> 422 (same message, not queued)
GET /api/applications/phpoct/build-plan?environment=phpoct-oct -> 200
  FROM host.docker.internal:5050/stratus/php:8.5-fpm-bookworm (dev override)
  ENV PHP_RUNTIME=octane
  ENV STRATUS_CONFIG_CACHE=runtime
deploy 255 -> succeeded; pod log:
  php-entrypoint: rendered 1 environment value(s) into /workspace/.env (mode 0600)
  php-entrypoint: octane workers=5 (memory 512MB)
  fixture octane:start server=frankenphp host=0.0.0.0 port=8080 workers=5
GET host phpoct-oct.siren.local /up -> 200
GET /env -> php_runtime=octane octane_workers= env_file_mode=600 owner=1000
  env_file_keys=[FIXTURE_RELEASE] (PHP_RUNTIME/LARAVEL_CLOUD_OCTANE_WORKERS
  not written into .env)
PUT /api/environments/phpoct-oct/variables LARAVEL_CLOUD_OCTANE_WORKERS=7 ->
  staged; deploy 256 -> succeeded; new pod log:
  php-entrypoint: octane workers=7 (override)
  fixture octane:start server=frankenphp host=0.0.0.0 port=8080 workers=7
GET /env -> php_runtime=octane octane_workers=7; /up -> 200
PATCH scale_to_zero=true sleep_timeout_seconds=30 -> idle spec.replicas=0 /
  0 pods; first /up -> 200 in 12.16s, pod 1/1 Running
cleanup: app deleted 204 (cascade env/CR/deployments); Zot
  stratus/php-fixture manifest deleted (catalog back to siren, stratus/php,
  stratus/rust); local Docker fixture/base images and temp dirs removed;
  node fixture image removed; 6 pods, 0 Jobs, health/staging HTTP+HTTPS 200,
  host disk ~4.7 GB free
```

Caveat: the `-octane-bookworm` FrankenPHP Dockerfile was validated by the
offline image matrix/snapshot tests and workflow matrix, not built on this
machine (Docker Hub frankenphp pull not attempted under tight disk). The live
fixture used the local updated FPM base image with the shared entrypoint and
the fixture's `octane:start` server, proving control-plane selection,
entrypoint mode/worker sizing, health, redeploy, and scale-to-zero wake.

Tests: domain **58** (+2), control plane **340** (+1), php-image 1 extended;
fmt clean; clippy clean for changed files (pre-existing warnings elsewhere).
Next: Phase 8 per-runtime doctor rules + dashboard/CLI/MCP surfacing
(`schedule:list` wake capture remains a follow-up).

## Laravel PHP runtime Phase 8 — doctor rules and runtime summary surfaces (loop 789)

Shipped `docs/37` Phase 8:

- Extended `services/doctor.rs` PHP rules (Rust rules unchanged): blockers for
  unsupported `PHP_RUNTIME`, invalid `OCTANE_WORKERS` /
  `LARAVEL_CLOUD_OCTANE_WORKERS`, and repository facts for unsupported PHP
  requirements (`require.php` / `config.platform.php` < 8.3) and required
  `ext-*` extensions missing from the base image; warnings for legacy 8.3/8.4
  constraints, missing `composer.lock`, `package.json` without a lockfile,
  `PHP_RUNTIME=octane` without `laravel/octane`, managed Reverb without
  `laravel/reverb`, and prebuilt images without `deployCommand`; info notes for
  Octane mode, queue-worker sizing/90 s grace guidance, and scheduler defaults.
  Repository facts are fetched best-effort from GitHub root contents +
  `composer.json` with a 4 s timeout when the org has a token and the
  application repository is `owner/name` (including `root_directory`), and are
  skipped silently otherwise.
- Added `services/runtime_commands.rs::runtime_summary` (`RuntimeSummary`)
  resolving `runtime`, `php_version`, `server` (`fpm`/`octane`),
  `octane_workers` + source (`override`/`memory-derived` from the spec
  `memoryLimit`), effective schedule/queue/deploy commands, health path/delay/
  period, and worker-sizing guidance. `GET /environments/{env}/doctor` returns
  it as `doctor.runtime`; the dashboard environment page has a new Runtime
  section (tracked Vite assets rebuilt), CLI `stratus doctor` prints a runtime
  summary line, and MCP `environment_doctor` returns the endpoint JSON with an
  updated description. OpenAPI adds `RuntimeSummary` and requires
  `DoctorReport.runtime`; generated Rust client now has 243 models / 362
  methods and the client test covers the new response shape.
- Verified live on kind after rebuilding/restarting control plane + CLI + MCP
  detached via the watchdog (74 s / 24 s / 33 s) and `npm run types:check` +
  `npm run build`:

```
GET /api/environments/staging/doctor (Laravel Rust unchanged rules):
  warnings=1 info=2; runtime {runtime:"laravel-rust", php_version:null,
  server:null, schedule_command:"./app schedule:run",
  queue_command:"./siren queue:work --queue=<name>",
  deploy_command:"/usr/local/bin/siren migrate --force", health_path:"/up"}
throwaway php-doctor-probe (runtime php-laravel) + doctor-probe env
  (memoryLimit 512Mi, APP_ENV=production, APP_DEBUG=true, PHP_VERSION=8.4,
  PHP_RUNTIME=octane, DB_CONNECTION=sqlite, CACHE_STORE=file,
  SESSION_DRIVER=file, QUEUE_CONNECTION=database, FILESYSTEM_DISK=local,
  BROADCAST_CONNECTION=log):
GET /api/environments/doctor-probe/doctor -> blockers=3 warnings=2 info=4
  checks: app_debug, missing_app_key, sqlite_production (blockers);
  legacy_php_version, local_filesystem (warnings); php_octane_runtime,
  queue_worker_guidance, schedule_guidance, trust_proxies (info)
  runtime: {runtime:"php-laravel", php_version:null, server:"octane",
  octane_workers:5, octane_workers_source:"memory-derived",
  schedule_command:"php artisan schedule:run",
  queue_command:"php artisan queue:work --queue=<name>",
  deploy_command:"php artisan migrate --force", health_path:"/up",
  health_initial_delay_seconds:10, health_period_seconds:5, worker_sizing:...}
stratus doctor doctor-probe -> runtime=php-laravel | server=octane |
  octane_workers=5 (memory-derived) | schedule=php artisan schedule:run |
  queue=php artisan queue:work --queue=<name>, then checks + exits on blockers
MCP stdio tools/call environment_doctor {environment:"doctor-probe"} ->
  status blockers, server octane, octane_workers 5
cleanup: doctor-probe env + php-doctor-probe app deleted (cascade CR/
  deployments); 6 pods, 0 Jobs, staging HTTP/HTTPS 200, Zot catalog
  [siren, stratus/php, stratus/rust], host disk ~4.7 GB free
```

Tests: control plane **344** (+4: PHP doctor rules/repository checks, runtime
summary defaults/override/prebuilt/Rust), client 5; fmt clean. Next: Phase 9
E2E fixtures/previews/scale-to-zero live verification (`schedule:list` wake
capture remains a follow-up).

## Laravel PHP runtime Phase 9 — fixture E2E, previews, scale-to-zero (loop 790)

Shipped `docs/37` Phase 9 live acceptance and fixed a preview-branch gap found
on kind:

- Preview database branching now resolves the base environment's
  `DATABASE_URL` with the same precedence as the operator's pod env: explicit
  `spec.env` (opened for sealed values) first, then `envFrom` secrets in
  increasing priority (organization, attached `<resource>-env` secrets,
  environment `<env>-secrets`). Added `resolve_database_url` and
  `base_database_url` in `services/preview_branches.rs`; `create_preview` and
  `refresh_database` use them, and refresh now reads preview env through
  `variables_from_spec` (sealed-safe). Previously a resource-backed environment
  failed with `base environment ... has no DATABASE_URL` because managed and
  external resources inject their URL from `<resource>-env` Secrets rather
  than `spec.env`. Unit test covers explicit precedence, blank values, and
  `envFrom` order.

Verified live on kind: fixture repository served over local `git daemon` with
`main` (`6691061`) and `preview-branch` (`3c0808c`); app `phpe2e`
(`php-laravel`, `git://host.docker.internal:9418/php-fixture.git`), external
Postgres `phpe2edb` (`phpe2e` on `stratus-postgres`) and external Valkey
`phpe2ecache` (db 5); environment `phpe2e-main` (`phpe2e.siren.local`,
scheduler true, `memoryLimit=256Mi`, `FIXTURE_RELEASE=e2e-main`):

```
deploy 257 succeeded from main commit 6691061 via in-cluster build Job
  -> host.docker.internal:5050/phpe2e:manual-257
GET host phpe2e.siren.local /up -> 200
GET /env -> release=e2e-main db_ok=true db_rows=1 redis_ok=true
  config_cached=true config_release=e2e-main env_file_mode=600 owner=1000
  db_aliases all true (DB_CONNECTION/DB_HOST/DB_PORT/DB_DATABASE/DB_USERNAME/
  DB_PASSWORD/DATABASE_URL); redis_aliases all true
pod logs: rendered 22 environment values, fixture optimize ok release=e2e-main,
  php-fpm pm.max_children=8 (memory 256MB), forwarded fixture log line
POST /api/environments/phpe2e-main/scheduler/run -> 200
  job log "fixture schedule:run ok"; CronJob run Complete
POST /api/environments/phpe2e-main/schedule -> 200 command
  "php artisan schedule:list" -> "fixture schedule: no scheduled commands"
POST /api/applications/phpe2e/queues (phpe2eq, notifications, 1/1) -> 200
  spec.command ["php","artisan","queue:work","--queue=notifications"]
  Deployment phpe2eq grace=90 limits.memory=256Mi; pod 1/1 Running log
  "fixture queue:work started queue=notifications"
POST command "php artisan queue:work --queue=notifications --once" -> 200
  job log "fixture queue:work ok queue=notifications";
  stratus_fixture_jobs -> notifications|1
POST /api/applications/phpe2e/previews PR 9 (preview-branch,
  database_branch=true, pr-9.phpe2e.siren.local, FIXTURE_RELEASE=e2e-pr9) -> 200
  branch Job copied phpe2e -> phpe2e_pr_9 (migration row e2e-main)
  Preview spec env: branch DATABASE_URL + all DB_* aliases; derived env
  inherited base env/resources + scale-to-zero 30s
deploy 258 succeeded from preview-branch commit 3c0808c -> isolated
  host.docker.internal:5050/phpe2e:manual-258
GET host pr-9.phpe2e.siren.local /up -> 200
GET /env -> release=e2e-pr9 db_ok=true db_rows=1 redis_ok=true
  config_cached=true config_release=e2e-pr9 env 0600/1000, all aliases true
POST /api/previews/83/database/refresh -> 200 database
  phpe2e_pr_9_1797469000489 previous phpe2e_pr_9
  new branch copied row e2e-main, old branch dropped (only new DB remained);
  Preview + derived env DATABASE_URL/DB_* updated; preview /env healthy
DELETE /api/previews/83 -> 204
  drop Job removed branch DB (only phpe2e remained); Preview + derived
  Environment gone; gateway host -> 404; previews list []
PATCH phpe2e-main scale_to_zero=true sleep_timeout_seconds=30 -> 200
  idle -> spec.replicas=0; first /up -> 200 in 12.11s; /env healthy
cleanup: app deleted 204 (cascade env/resources/queue/secrets/deployments),
  database phpe2e dropped, branch/drop Jobs deleted, Zot phpe2e manifests
  deleted (catalog [siren, stratus/php, stratus/rust]), node phpe2e/buildkit/
  stale php-fixture images removed, git daemon stopped, temp dirs removed;
  6 pods, 0 Jobs, staging HTTP/HTTPS 200, API auth 200, host disk ~4.3 GiB
```

Tests: control plane **345** (+1 preview database URL resolution), client 5;
fmt and clippy (`-D warnings`) clean. Next PHP follow-up: deploy-time
`schedule:list` wake capture for sleeping environments.

## Laravel PHP runtime — deploy-time `schedule:list` wake capture (loop 791)

Closed the remaining PHP scheduler follow-up from `docs/37` §5.4/§9:

- `crates/domain/src/schedule.rs` adds dependency-free 5-field UTC cron
  validation/matching (lists, ranges, steps, Sunday 0/7, DOM/DOW OR semantics)
  and `parse_schedule_list`, which extracts unique cron expressions from
  Laravel/Symfony table rows or plain whitespace rows.
- Deploy target captures `php artisan schedule:list` as a one-shot Job after
  the PHP rollout (image + env/secrets/resources), parses its log, and patches
  `spec.scheduleWakeTimes` on the `Environment` CR. Capture is best-effort: a
  failed or timed-out capture logs a warning and never fails the deploy.
  Rollback/retry/approval paths reuse the same deploy job.
- `EnvironmentSpec`/CRD gain `scheduleWakeTimes`; the operator evaluates it in
  UTC and wakes a sleeping scale-to-zero environment (`replicas: 0`,
  `scheduler: true`, not paused, outside an asleep awake window) by patching
  `replicas: 1`, requeueing at most every 15 s while wake times are stored.
  Existing scheduler API/dashboard/CLI/MCP surfaces are unchanged; PHP doctor
  schedule guidance mentions the capture and the `onOneServer()` caveat. The
  fixture artisan supports `FIXTURE_SCHEDULE_CRON`/`FIXTURE_SCHEDULE_TASK`.
- Verified live on kind with throwaway app `php-wake-probe` (`php-laravel`) +
  env `php-wake-probe-env` (`scheduler: true`, `scaleToZero: true`, prebuilt
  fixture image `host.docker.internal:5050/stratus/php-fixture:schedule` built
  from the Zot PHP base):
  - deploy 259 succeeded; capture Job logged the fixture table and the CR
    stored `scheduleWakeTimes: ["* * * * *"]`.
  - redeploy 260 with `FIXTURE_SCHEDULE_CRON=15 1 * * *` succeeded and replaced
    the CR value with `["15 1 * * *"]`.
  - User-visible scheduler preserved: CronJob `php-wake-probe-env-scheduler`
    `* * * * *` command `["php","artisan","schedule:run"]`; gateway `/up` 200.
  - patched CR `replicas: 0` at 01:13:54 UTC; operator kept it at 0 through
    01:15:02 and logged `waking sleeping environment for scheduled task` at
    01:15:09, patching `replicas: 1` and rolling the Deployment to `1/1` Ready.
  - cleanup: app deleted 204 (env/CR/CronJob/pods gone), Zot
    `stratus/php-fixture` manifest deleted (catalog back to
    `[siren, stratus/php, stratus/rust]`), host/node fixture images and temp
    files removed; 6 default pods, 0 Jobs, control-plane/gateway health 200,
    staging HTTP/HTTPS 200, API auth 200, host disk ~4.7 GiB free.

Tests: domain **61** (+3 cron parsing/matching), control plane **346** (+1 PHP
deploy capture best-effort), operator **33** (+1 sleeping-env wake due);
fmt and clippy (`-D warnings`) clean. Control plane and operator release
binaries rebuilt via watchdog and restarted detached.

## Laravel PHP runtime — wake-time observability (loop 792)

- `services/environments.rs::schedule_wake_times_from_spec` reads the captured
  `scheduleWakeTimes` list from the `Environment` CR spec.
  `GET /environments/{environment}/status` now includes `schedule_wake_times`
  and `schedule_wake_count` (alongside `replicas.desired`/`scale_to_zero` and
  deployment/resources). OpenAPI `EnvironmentStatus` and the generated Rust
  client are updated; MCP `get_environment_status` returns the fields through
  the API.
- The dashboard environment page receives `schedule_wake_times` and shows
  `Captured scheduled wakes (N): <cron list>` in the Scaling and scheduler
  section. CLI `stratus env-status` prints
  `scheduled wakes: N (<cron>, ...)` or `scheduled wakes: none`.
- Verified live on kind with throwaway app `wake-probe` (runtime
  `php-laravel`) + env `wake-observe`; patched the CR to `replicas: 0`,
  `scaleToZero: true`, `scheduler: true`,
  `scheduleWakeTimes: ["15 1 * * *","*/15 * * * *"]`:
  - `GET /api/environments/wake-observe/status` returned
    `schedule_wake_times: ["15 1 * * *","*/15 * * * *"]`,
    `schedule_wake_count: 2`, `replicas: {desired: 0, scale_to_zero: true}`.
  - Staging status returned empty `schedule_wake_times: []` (count 0) and CLI
    printed `scheduled wakes: none`.
  - CLI `env-status wake-observe` printed
    `scheduled wakes: 2 (15 1 * * *, */15 * * * *)`; `--json` matched the API.
  - MCP `tools/call get_environment_status` returned count 2 and both cron
    expressions; dashboard `/environments/wake-observe` Inertia props carried
    `schedule_wake_times: ["15 1 * * *","*/15 * * * *"]`.
  - Cleanup: DELETE app 204 (CR gone), 6 pods, 0 Jobs, health/API/staging
    HTTP+HTTPS 200, Zot catalog `[siren, stratus/php, stratus/rust]`, host disk
    ~4.5 GiB free.

Tests: control plane **347** (+1 spec wake-time reader), CLI **6** (+1
formatter), client 5 (updated typed status fixture); fmt and clippy
(`-D warnings`) clean. Control plane, CLI, and MCP release binaries rebuilt
via watchdog and restarted detached; frontend types/build clean.

## Laravel PHP runtime — next scheduled wake time (loop 793)

- `crates/domain/src/schedule.rs` adds `next_cron_occurrence(expression,
  after_epoch_seconds)` (strictly next matching UTC minute, efficient
  day/hour/minute scan with an eight-year horizon for February 29) and
  `format_utc(epoch_seconds)` (RFC 3339 `Z` timestamp); both exported from the
  domain crate.
- `services/environments.rs::schedule_next_wake_at_from_spec` takes the
  earliest next occurrence across captured `scheduleWakeTimes` after a given
  epoch and formats it. `GET /environments/{environment}/status` now returns
  `schedule_next_wake_at` (RFC 3339 or null) alongside the wake list/count;
  OpenAPI `EnvironmentStatus` and the generated Rust client are updated; MCP
  `get_environment_status` returns the field through the API.
- The dashboard environment page receives `schedule_next_wake_at` and shows
  `Next scheduled wake (UTC): <timestamp>` in the Scaling and scheduler
  section when present. CLI `stratus env-status` appends `— next <timestamp>`
  to the captured wakes line when available.
- Verified live on kind with throwaway app `wake-next-probe` (runtime
  `php-laravel`) + env `wake-next-observe`; patched the CR to `replicas: 0`,
  `scaleToZero: true`, `scheduler: true`,
  `scheduleWakeTimes: ["15 1 * * *","*/15 * * * *"]`:
  - `GET /api/environments/wake-next-observe/status` returned
    `schedule_wake_times: ["15 1 * * *","*/15 * * * *"]` (count 2),
    `schedule_next_wake_at` at the next `*/15` UTC boundary
    (`2026-12-17T01:45:00Z`, then `02:00:00Z` as the minute rolled), and
    `replicas: {desired: 0, scale_to_zero: true}`.
  - Staging status returned `[]`, count 0, `schedule_next_wake_at: null`, and
    CLI printed `scheduled wakes: none`.
  - CLI `env-status wake-next-observe` printed
    `scheduled wakes: 2 (15 1 * * *, */15 * * * *) — next
    2026-12-17T01:45:00Z`; `--json` matched the API.
  - MCP `tools/call get_environment_status` returned count 2, both cron
    expressions, and `schedule_next_wake_at: "2026-12-17T02:00:00Z"`.
  - Dashboard `/environments/wake-next-observe` Inertia props carried
    `schedule_wake_times: ["15 1 * * *","*/15 * * * *"]` and
    `schedule_next_wake_at: "2026-12-17T02:00:00Z"`.
  - Cleanup: DELETE app 204 (CR gone), 6 pods, 0 Jobs, health/API/staging
    HTTP/HTTPS 200, Zot catalog `[siren, stratus/php, stratus/rust]`, host disk
    ~4.6 GiB free.

Tests: domain **62** (+1 next occurrence/format), control plane **348** (+1
spec next-wake computation), CLI **6** (formatter test updated), client 5
(updated typed status fixture); fmt and clippy (`-D warnings`) clean. Control
plane and CLI release binaries rebuilt via watchdog (84s/25s) and restarted
detached; frontend types/build clean.

## Laravel PHP runtime — Reverb fixture injection and WebSocket routing (loop 794)

- `apps/control-plane/src/services/reverb.rs::reverb_command(runtime, spec,
  application)` now builds the managed Reverb server command per runtime:
  `php-laravel` runs `["php","artisan","reverb:start"]`, while Laravel Rust
  keeps `["<binary>","reverb:start"]`. `attach` takes the application runtime
  and `attach_for` loads the owning application; application import passes
  the imported application runtime. Detach/status/clone behavior is unchanged.
- `deploy/images/php/fixtures/laravel-app/artisan` gained a fixture
  `reverb:start` server bound to `REVERB_SERVER_HOST`/`REVERB_SERVER_PORT`
  that upgrades WebSocket handshakes on the Pusher path and sends
  `pusher:connection_established`; `public/index.php` `/env` now reports
  `reverb_aliases` (all 17 `BROADCAST_CONNECTION`, `REVERB_*`, `VITE_REVERB_*`,
  `PUSHER_*` names), `reverb_configured`, `reverb_host`, `reverb_scheme`, and
  `pusher_host` from the rendered `.env`. `php-laravel.yaml` documents the
  Reverb command and env list; `scripts/test-php-image.py` snapshots the new
  fixture/spec assertions.
- Verified live on kind with throwaway app `php-reverb-probe` (`php-laravel`)
  and env `php-reverb-env` (`php-reverb-probe.siren.local`, prebuilt fixture
  image `host.docker.internal:5050/stratus/php-fixture:reverb` built from the
  Zot PHP base, `deployCommand: php artisan optimize`):
  - deploy 261 succeeded (`succeeded`), `/up` 200, `/env` before attach had
    `reverb_configured: false` and all `reverb_aliases` false.
  - `POST /api/environments/php-reverb-env/reverb` (allowed origins
    `127.0.0.1,php-reverb-probe.siren.local`) returned 200 with host
    `ws.php-reverb-env.siren.local`; the `Reverb` CR and Deployment command
    were `["php","artisan","reverb:start"]`, pod `1/1 Running`, log
    `fixture reverb:start listening host=0.0.0.0 port=8080`, API status
    `enabled: true, ready_replicas: 1`.
  - The app rolled to a new pod whose `/workspace/.env` had all 17
    `BROADCAST_CONNECTION`/`REVERB_*`/`VITE_REVERB_*`/`PUSHER_*` keys; gateway
    `/env` reported `reverb_configured: true`, all aliases true,
    `reverb_host` and `pusher_host`
    `stratus-gateway.default.svc.cluster.local`, scheme `http`.
  - WebSocket probe through gateway `127.0.0.1:18084` with host
    `ws.php-reverb-env.siren.local` path `/app/<key>?protocol=7` and allowed
    origin: `HTTP/1.1 101 Switching Protocols`, valid accept header, text frame
    `pusher:connection_established` with `socket_id: fixture.NgiU`.
  - `DELETE /api/environments/php-reverb-env/reverb` returned 200 `enabled:
    false`, removed the Reverb CR/Deployment and all managed env keys; deleting
    the app returned 204 (env/CR/pods gone), leaving 6 pods, 0 Jobs, Zot
    catalog `[siren, stratus/php, stratus/rust]` (fixture manifest deleted),
    node/Docker fixture images and temp context removed.

Tests: control plane **349** (+1 PHP/Rust Reverb command); fixture snapshot
test extended; fmt clean. Control plane release binary rebuilt via watchdog
(77s) and restarted detached.

## Laravel PHP runtime — Reverb fixture publish and gateway fan-out (loop 795)

- `deploy/images/php/fixtures/laravel-app/artisan` `reverb:start` is now a
  non-blocking `stream_select` server handling WebSocket clients and HTTP
  requests concurrently. WebSocket frames: `pusher:subscribe` /
  `pusher:unsubscribe` track channel membership and answer
  `pusher_internal:subscription_succeeded`; `pusher:ping` answers
  `pusher:pong`; close/ping frames are handled. HTTP: `POST
  /apps/<id>/events` (single `channel` or `channels` array) and
  `/batch_events` (`batch` list) JSON `{name, channel(s), data}` broadcast
  `{event, channel, data}` frames to subscribed sockets for each channel and
  return `{"published": n, "recipients": n}`; `/health`, `/up`, and `/` return
  JSON status. Logs emit `fixture reverb:start websocket connected`,
  `subscribed channel=...`, and `published event=... channel=...
  recipients=...`.
- `scripts/test-php-image.py` snapshots the new subscription, publish/fan-out,
  and ping/pong markers.
- Verified live on kind with throwaway app `php-reverb-fanout`
  (`php-laravel`) and env `php-reverb-fanout-env` (prebuilt fixture image
  `host.docker.internal:5050/stratus/php-fixture:fanout` built from the Zot
  PHP base, `deployCommand: php artisan optimize`):
  - deploy 262 succeeded; `/up` 200; `POST
    /api/environments/php-reverb-fanout-env/reverb` with `replicas: 2`,
    `allowed_origins: "127.0.0.1"` returned 200, host
    `ws.php-reverb-fanout-env.siren.local`, two Reverb pods Ready
    (`10.244.0.41`, `10.244.0.43`).
  - Raw WS probe through gateway `127.0.0.1:18084` with host
    `ws.php-reverb-fanout-env.siren.local`, path `/app/<key>?protocol=7`,
    origin `http://127.0.0.1`: `101 Switching Protocols`,
    `pusher:connection_established` (`socket_id: fixture.ILPM`), subscribed to
    `orders` (`pusher_internal:subscription_succeeded`), ping -> pong, then
    `POST /apps/10001/events` `{"name":"order.created","channel":"orders",
    "data":"{\"message\":\"hello-fanout\",\"seq\":1}"}` through the gateway
    returned `200 {"published":1,"recipients":1}` and the subscribed socket
    received `{"event":"order.created","channel":"orders","data":...}`.
  - Gateway log confirmed `fanned out reverb event
    host=ws.php-reverb-fanout-env.siren.local endpoints=2`; subscriber pod
    logged `websocket connected`, `subscribed channel=orders`, `published ...
    recipients=1`, while the other pod logged `published ... recipients=0`.
  - Cleanup: `DELETE .../reverb` 200 `enabled: false`, app delete 204 (Reverb
    CR/Deployment, env Deployments/pods gone), Zot fixture manifest deleted
    (catalog `[siren, stratus/php, stratus/rust]`), node/Docker fixture images
    and temp files removed; 6 pods, 0 Jobs, health/API/staging HTTP+HTTPS 200,
    disk ~4.4 GiB free.

Tests: fixture snapshot script extended (no Rust code changed; control plane
349, no rebuild needed).

## Laravel PHP runtime — monorepo root-directory fixture (loop 796)

- `crates/domain/src/build.rs`: `BuildSpec.root_directory` plus
  `normalize_root_directory` (relative safe path components; rejects absolute
  paths, `..`, backslashes, and unsupported characters). The generated PHP
  and Rust Dockerfiles copy the configured subdirectory
  (`COPY --chown=1000:1000 apps/shop /workspace`) while build commands and
  the entrypoint continue to work in `/workspace`.
- `apps/control-plane/src/services/build.rs`: `plan_for_runtime_with_root`
  normalizes the app's `root_directory`, sets it on `BuildSpec`, and exposes
  it on `BuildPlan` (added to OpenAPI and the generated Rust client). The
  build-plan endpoint and deploy job pass the application field; invalid
  values return 422. `services/github.rs::contents_paths` shares root-aware
  repository paths between runtime detection (`?root_directory=`) and doctor
  repository facts; set-repository-web uses the app's configured root.
- Added committed monorepo fixture
  `deploy/images/php/fixtures/monorepo/apps/shop` (no root `composer.json`),
  checked by `scripts/test-php-image.py`.

Verified live on kind with the fixture served by a local git daemon
(`git://host.docker.internal:9418/monorepo.git`, commit `b9e0190`), throwaway
app `php-monorepo` (`php-laravel`, `root_directory=apps/shop`) and env
`php-monorepo-env` (external `stratus-postgres` database `monorepo_php`,
`FIXTURE_RELEASE=monorepo-e2e`):

```
GET /api/applications/php-monorepo/build-plan -> 200
  root_directory="apps/shop"
  WORKDIR /workspace
  COPY --chown=1000:1000 apps/shop /workspace
app with root_directory="../escape":
  build-plan -> 422 "root directory `../escape` must not contain `..`"
  deploy -> 422 same message
POST /api/environments/php-monorepo-env/deploy -> 200 deployment_id 264
  status succeeded; in-cluster build Job used moby/buildkit:rootless loaded
  into the kind node, build log showed the apps/shop COPY + composer install
  image host.docker.internal:5050/php-monorepo:manual-264
  default migrate row: 1|monorepo-e2e
GET host php-monorepo-env.siren.local /up -> 200
GET /env -> release=monorepo-e2e app_env=production db_ok=true db_rows=1
  DB_HOST/DB_PORT/DB_DATABASE/DB_USERNAME/DB_PASSWORD true
GET / -> {"service":"php-fixture","release":"monorepo-e2e"}
pod logs: rendered 10 environment values; fixture optimize ok; php-fpm ready
cleanup: apps 204, database dropped, Zot manifest deleted (catalog
  [siren, stratus/php, stratus/rust]), node php-monorepo/buildkit images
  removed, git daemon stopped, temp dirs removed; 6 pods, 0 Jobs,
  health/staging HTTP+HTTPS 200, disk ~4.4 GiB free
```

Tests: domain **64** (+2), control plane **351** (+2), client 5 (updated
BuildPlan model), php-image 1 extended; fmt/clippy clean. Control plane
release rebuilt via watchdog (76s) and restarted detached.

## Laravel PHP private npm authentication live proof (loop 799)

Shipped `docs/37` §7 item 7 (npm half) and fixed a build-command failure-masking
bug found by the live probe:

- `crates/domain/src/build.rs`: the `npm_token` snippet now writes
  `/tmp/stratus-npmrc` for the repository's effective npm registry
  (`npm config get registry`, honoring a committed `.npmrc`; fallback
  `registry.npmjs.org`) instead of hardcoding the public registry. Generated
  PHP build commands end with `|| exit 1`; previously `set -e` did not exit on
  a failed non-last command in the `&&` chain, so a failed `npm ci`/Composer
  install was masked by the following `rm`/`mkdir` cleanup and produced a
  broken image as a succeeded deploy. Snapshot fixtures updated; assertions
  cover the dynamic registry and failure guard.
- Added committed fixture `deploy/images/php/fixtures/private-npm`:
  `.npmrc` points npm at `http://host.docker.internal:8766/`,
  `package.json`/`package-lock.json` install `@acme/private-ui@1.0.0` from a
  token-protected tarball, and `npm run build` prints `fixture npm build ok`;
  snapshot checks added to `scripts/test-php-image.py`.

Verified live on kind with a local git daemon serving the fixture, a
token-checking npm registry stub (logs `auth=missing`/`auth=ok`, serves the
tarball only with `Bearer`), `moby/buildkit:rootless` imported into the node,
and throwaway app `php-private-npm` + env `php-private-npm-env`:

```
deploy 270 (pre-fix control plane, masked failure reproduced)
  -> showed why failed npm ci still produced a "succeeded" image
deploy 271 without auth -> build_failed, npm E401 401 Unauthorized GET
  /@acme/private-ui/-/private-ui-1.0.0.tgz; stub logged auth=missing 401
PATCH /api/environments/php-private-npm-env stages NPM_TOKEN ->
  deploy 272 -> authenticated build: stub logged tarball auth=ok 200,
  log: added 1 package in 105ms, fixture npm build ok
  deploy 273 -> succeeded (image host.docker.internal:5050/php-private-npm:manual-273)
pod: node -e require('/workspace/node_modules/@acme/private-ui').message
  -> private-npm-ok; index.js/package.json present; /tmp/stratus-npmrc cleaned
GET host php-private-npm-env.siren.local /up HTTP 200 / HTTPS 200
deployment logs API: 272=15,128 bytes, 273=14,526 bytes, token_hits=0 each;
  DB deployments.logs position('npm_private_tok' in logs) = 0 (all deployments)
Zot image scan manual-273 (49 layers, 311,953,979 bytes + config blob):
  token_hits=0; config Env has no NPM_TOKEN; private package files present
cleanup: app delete 204 (env/CR/deployment/pods gone); private_npm DB
  dropped; Zot php-private-npm manifests + directory removed (catalog
  [siren, stratus/php, stratus/rust]); node php-private-npm digest refs +
  moby/buildkit removed; stub/git daemon stopped; temp dirs removed; 6 pods,
  0 Jobs, apps [siren], staging HTTP/HTTPS 200, API 200, disk ~4.8 GiB free
```

Tests: domain **64** unchanged (updated Dockerfile snapshots/assertions),
control plane **358** pass; php-image 1 extended; fmt clean. Control plane
release rebuilt via watchdog (87s) and restarted detached.

## Laravel PHP private Composer authentication live proof (loop 798)

Shipped `docs/37` §7 item 7:

- `services/build.rs::build_secret_values` maps declared BuildKit secret ids to
  environment variables (`composer_auth` <- `COMPOSER_AUTH`, `npm_token` <-
  `NPM_TOKEN`) using the effective environment view (`config_staging::
  effective_env`, applied CR env plus staged pending env so a staged secret
  reaches the release that applies it). Values never enter `BuildPlan`,
  Dockerfile, or the temporary build `.env`.
- `services/build_job.rs`: the in-cluster build Job writes active secrets to a
  short-lived `<job>-secrets` Kubernetes Secret, mounts it read-only at
  `/run/stratus-secrets` (mode 0440), passes
  `--secret id=<id>,src=/run/stratus-secrets/<id>` to `buildctl`, deletes the
  Secret with the Job (child names stay <=63 chars), and redacts both raw
  secret values and JSON leaf strings from build logs/failure reasons.
- Added committed fixture `deploy/images/php/fixtures/private-composer`
  requiring `acme/private-lib` from `http://host.docker.internal:8765` with
  snapshot checks in `scripts/test-php-image.py`.

Verified live on kind with a local git daemon serving the fixture, a
token-checking Composer repository stub (`401` without the bearer token, zip
dist with it), `moby/buildkit:rootless` imported into the node, and throwaway
app `php-private` + env `php-private-env`:

```
deploy 265/266 without auth -> build_failed, Composer: packages.json HTTP 401
  (stub logged auth=missing)
PATCH /api/environments/php-private-env stages COMPOSER_AUTH ->
  deploy 269 -> succeeded (duration 26s)
  image host.docker.internal:5050/php-private:manual-269
  stub logged: GET /packages.json auth=ok 200
               GET /dist/acme-private-lib-1.0.0.zip auth=ok 200
pod: php -r autoload Acme\PrivateLib\Hello::message() -> private-lib-ok
  vendor/acme/private-lib + composer.lock present in /workspace
GET host php-private-env.siren.local /up HTTP 200 / HTTPS 200
deployment logs API 14,647 bytes: token absent
DB deployments.logs position('composer_private_tok' in logs) = 0 (268 and 269)
Zot image scan (49 layers, config blob + gunzipped tar members):
  token_hits=0; config Env has no COMPOSER_AUTH; private package files present
cleanup: app delete 204 (env/CR/deployment/pods gone); Zot php-private
  manifests + directory removed (catalog [siren, stratus/php, stratus/rust]);
  node php-private + moby/buildkit images removed; stub/git daemon stopped;
  temp dirs removed; 6 pods, 0 Jobs, apps [siren], staging HTTP/HTTPS 200,
  disk ~4.9 GiB free
```

Tests: control plane **358** (+5: build secret mapping, Job secret
mount/secret flags, log redaction, child-name limit, effective env); php-image
1 extended; fmt/clippy clean. Control plane release rebuilt via watchdog (73s)
and restarted detached.

## Laravel PHP negative/doctor fixtures (loop 797)

Shipped `docs/37` §7 item 8:

- Added committed negative fixtures under
  `deploy/images/php/fixtures/negative/`:
  `unsupported-app` (`php ^8.2`, `ext-imagick` beside base `ext-mbstring`,
  no `composer.lock`) and `incomplete-app` (`php ^8.5`, no `composer.lock`,
  `package.json` without a lockfile, no Octane/Reverb packages).
- `services/doctor.rs` messages now name the concrete fix for the shared and
  PHP blockers/warnings (`APP_DEBUG=false`, `php artisan key:generate --show`,
  `composer update --lock`, commit a package lockfile); the existing severity
  model is unchanged. Two control-plane tests load the committed negative
  manifests from disk and assert the expected check IDs, severities, and fix
  wording.
- Extended `scripts/test-php-image.py` to snapshot-check the negative
  manifests (legacy PHP, missing extension, no locks, build dependency).

Verified live on kind after rebuilding the control plane release via the
watchdog and restarting detached:

```
throwaway app doctor-negative (php-laravel) + env doctor-negative
  (replicas 2, APP_ENV=production, APP_DEBUG=true, PHP_VERSION=8.2,
   PHP_RUNTIME=swoole, OCTANE_WORKERS=0, DB_CONNECTION=sqlite,
   CACHE_STORE=file, SESSION_DRIVER=file, QUEUE_CONNECTION=database,
   FILESYSTEM_DISK=local, BROADCAST_CONNECTION=log, no APP_KEY):
GET /api/environments/doctor-negative/doctor -> status blockers
  blockers=6 warnings=5 info=3
  blockers: app_debug, missing_app_key, unsupported_php_version,
    unsupported_php_runtime, invalid_octane_workers, sqlite_production
  warnings: file_cache_replicas, file_session_replicas,
    database_queue_replicas, local_filesystem, prebuilt_deploy_command
  messages include fixes (Set APP_DEBUG=false, php artisan key:generate,
    use 8.5 or 8.6, use fpm or octane, Postgres or MySQL, Use Redis,
    S3-compatible bucket)
stratus doctor doctor-negative -> prints the same checks and exits 1
MCP environment_doctor doctor-negative -> status blockers (6/5)
repository facts via a local GitHub stub (STRATUS_GITHUB_API_URL) on
  throwaway apps acme/unsupported + acme/incomplete:
  unsupported fixture -> blockers unsupported_php_requirement + 
    missing_php_extension (imagick only), warning missing_composer_lock
  incomplete fixture -> warnings missing_composer_lock, missing_package_lock,
    octane_package_missing; no PHP/extension blockers
  CLI and MCP returned the same repository checks
cleanup: apps deleted 204 (cascade CR/deployments), GitHub disconnected,
  stub/CP restored to the normal launcher; 6 pods, 0 Jobs,
  staging /up + /api/version 200, API health 200, disk ~4.3 GiB free
```

Tests: control plane **353** (+2), php-image 1 extended; fmt clean.

## Laravel PHP runtime — stock Laravel 13 fixture (loop 800)

Shipped `docs/37` §7 item 1 and fixed an operator scheduler bug found live:

- Added committed `deploy/images/php/fixtures/stock-laravel`: the real
  `laravel/laravel` 13.48 skeleton (PHP constraint `^8.3`, Composer
  `composer.lock`, `package-lock.json`, Vite build) with the upstream
  migrations plus `fixture_events`, a `/fixture` JSON route, a queued
  `RecordFixtureEvent` job (`fixture:queue`), and a scheduled
  `fixture:event scheduler` task (`* * * * *`, shown by real
  `php artisan schedule:list`). `scripts/test-php-image.py` snapshot-checks
  the manifests and excludes committed `.env`/vendor/build artefacts.
- `services/operator/src/resources.rs` adds `scheduler_active` (scheduler
  enabled and `spec.image` non-empty); the reconciler only applies the
  scheduler CronJob once an image has been deployed and removes it otherwise.
  Before this fix, creating a scheduler environment before its first deploy
  scheduled a Job with the placeholder `stratus/<app>:<branch>` image; the Job
  stuck in ImagePullBackOff and `concurrencyPolicy: Forbid` blocked every
  later scheduler run. Unit test `scheduler_waits_for_a_deployed_image`.

Verified live on kind with the fixture served by a local git daemon
(`git://host.docker.internal:9418/stock-laravel.git`, commit `b48ebff`),
external Postgres `php-stock-db` (`stock_php` on `stratus-postgres`), and
throwaway app `php-stock` + env `php-stock-env` (`scheduler: true`,
`FIXTURE_RELEASE=v1`, `APP_KEY` secret, 512Mi):

```
build-plan: FROM host.docker.internal:5050/stratus/php:8.5-fpm-bookworm
  composer install --no-dev ... && npm ci && npm run build || exit 1
deploy 274 succeeded in 31s (in-cluster BuildKit Job)
  audit deployment.commands: php artisan migrate --force ran 4 real Laravel
  migrations (users, cache, jobs, fixture_events)
GET host php-stock.siren.local /up HTTP 200 / HTTPS 200
GET / -> 200 35,777 bytes (Vite-built Laravel welcome view)
GET /fixture -> {"framework":"laravel","laravel":"13.48.0","php":"8.5.13",
  "release":"v1","app_env":"production","app_debug":false,
  "config_cached":true,"db_ok":true,"migrations":4,"events":[],
  "storage_writable":true}
CR php-stock-env: scheduleWakeTimes ["* * * * *"], scheduler
  ["php","artisan","schedule:run"], image manual-274, ready 1/1
POST /api/environments/php-stock-env/scheduler/run -> job Complete
POST command "php artisan fixture:queue --name queue-job" -> job Complete
POST /api/applications/php-stock/queues (php-stock-q default 1/1) ->
  Deployment command ["php","artisan","queue:work","--queue=default"];
  worker log RecordFixtureEvent 8.92ms DONE
GET /fixture events -> ["scheduler","queue-job"]
operator fix live: throwaway scheduler env without image had no CronJob;
  after reconcile the scheduler CronJob image was manual-274 and the next
  per-minute Job completed ("Running ['artisan' fixture:event scheduler]
  68.14ms DONE")
deploy 275 (commit d966e42, FIXTURE_RELEASE=v2): 77/77 /up samples 200
  (zero downtime); /fixture release=v2, config_cached=true, db_ok=true
rollback 276 -> manual-274, /fixture release=v1, /up HTTP+HTTPS 200
pod storage/logs/laravel.log writable (0600 .env, 15 env values rendered,
  php artisan optimize, php-fpm pm.max_children=17 at 512MB)
cleanup: app 204 (pods/CR/Deployments/CronJob/Job/queue gone), stock_php
  dropped, Zot php-stock manifests deleted (catalog [siren, stratus/php,
  stratus/rust]), node images removed, git daemon stopped, temp dirs and
  Docker composer:2/node:22-bookworm-slim removed; 6 pods, 0 Jobs, apps
  [siren], API 200, staging HTTP/HTTPS 200, disk ~3.8 GiB free
```

Tests: operator **34** (+1), php-image 1 extended; fmt clean; operator
release rebuilt via watchdog (12s) and restarted detached.

## Laravel PHP runtime — Octane fixture on stock Laravel (loop 801)

Shipped `docs/37` §7 item 2:

- Extended `deploy/images/php/fixtures/stock-laravel` with
  `laravel/octane` `^2.28` (`composer.lock` pins v2.28.0), the published
  `config/octane.php`, and `public/frankenphp-worker.php`; snapshot checks
  added to `scripts/test-php-image.py`. The same fixture still works under
  FPM.
- Verified live on kind with the fixture served by a local git daemon
  (`git://host.docker.internal:9418/stock-octane.git`, commit `b48004f`),
  external Postgres `php-octane-db` (`octane_php` on `stratus-postgres`),
  and throwaway app `php-octane` + env `php-octane-env`
  (`php-octane.siren.local`, 512Mi, `PHP_RUNTIME=octane`,
  `PHP_VERSION=8.5`, `FIXTURE_RELEASE=v1`, `APP_KEY` secret). The control
  plane was restarted temporarily with
  `STRATUS_BUILD_BASE_IMAGE_PHP=host.docker.internal:5050/stratus/php:8.5-octane-bookworm`
  for the in-cluster build, then restored to the FPM override.
- deploy 277 succeeded (49s) via the in-cluster BuildKit Job; pod log
  `php-entrypoint: octane workers=5 (memory 512MB)` and
  `INFO Server running…`; `/up` HTTP+HTTPS 200, `/` 200 (35,777 bytes),
  `/fixture` reported `laravel=13.48.0 php=8.5.13 release=v1
  app_env=production app_debug=false config_cached=true db_ok=true
  migrations=4 storage_writable=true`; doctor runtime reported
  `server=octane octane_workers=5 (memory-derived)`.
- Worker override and zero-downtime: deploy 279 with `OCTANE_WORKERS=7`
  logged `octane workers=7 (override)`, doctor reported `octane_workers=7`
  (`override`), and 250/250 `/up` samples stayed 200 across the rollout
  (old pod served until the new one was ready).
- Scale-to-zero wake: patched `scaleToZero: true`, `replicas: 0`,
  `sleepTimeoutSeconds: 5`; with 0 pods and an idle window past the sleep
  timeout, the first `/up` through the gateway woke the environment in
  **12.12s** (0 pods -> 1 pod Ready, HTTP+HTTPS 200, replicas 1).
- Gotchas observed: `PATCH /environments/{env}` with an `env` map replaces
  the full applied env (keys omitted from the PATCH are staged as removals;
  the CLI `env-update --env` help says "merge" but behaves this way), so an
  Octane update must include `PHP_RUNTIME`/`PHP_VERSION`; without
  `PHP_RUNTIME=octane` the generated Dockerfile sets `PHP_RUNTIME=fpm` and
  an Octane base image crashes looking for the FPM pool template (deploy
  278 cancelled; rolled back to manual-277). The gateway only wakes a host
  when its idle time is at least `sleepTimeoutSeconds`, so a manual
  `replicas: 0` wake probe needs a short timeout and an idle wait.
- Cleanup: app deleted 204 (env/db CR/secrets/pods/CronJob gone), `octane_php`
  dropped, Zot `php-octane` manifests deleted (catalog `[siren, stratus/php,
  stratus/rust]`), node `php-octane` images removed, git daemon stopped,
  temp dirs removed, control plane restarted with the original
  `/tmp/start-cp-keyfile.sh`; 6 pods, 0 Jobs, apps `[siren]`, API 200,
  staging HTTP/HTTPS 200, disk **~3.9 GiB free** on `/`.

Tests: php-image 1 extended (no Rust changes); fmt clean.

## Laravel PHP runtime — stock fixture preview acceptance (loop 802)

Shipped `docs/37` §7 item 5 and fixed preview secret inheritance found live:

- `services/operator/src/reconciler.rs::sync_preview_secrets` copies the base
  environment's `<base>-secrets` into the derived preview's
  `<preview>-secrets` (annotation `stratus.dev/preview-inherited-keys`, owner
  reference to the Preview). Base rotation/removal propagates on the 30s
  reconcile, preview-specific keys win, and deleting the Preview GCs the
  secret. `resources.rs::merge_preview_secrets` is pure and covered by two
  unit tests. Stock Laravel previews with `APP_KEY` in the base environment
  secret previously failed because derived environments referenced a
  non-existent `<preview>-secrets`.
- Verified live on kind: stock-laravel served by a local git daemon (`main`
  `1c3b49b`, `preview-branch` `88c81ee` with a `/fixture` branch marker),
  external Postgres `stock_preview_php`, app `stock-preview` + env
  `stock-preview-main` (`resources: [stock-preview-db]`, 512Mi,
  `FIXTURE_RELEASE=main-v1`, `APP_KEY` env secret):

```
deploy 280 succeeded -> host.docker.internal:5050/stock-preview:manual-280
GET /up HTTP+HTTPS 200; /fixture laravel 13.48.0/php 8.5.13/
  release=main-v1/app_env=production/app_debug=false/config_cached=true/
  db_ok=true/migrations=4/storage_writable=true
pod .env 0600 1000:1000 (18 values)
POST previews PR 1 (branch preview-branch, database_branch=true,
  host pr-1.stock-preview.siren.local, FIXTURE_RELEASE=preview-pr-1)
  branch Job copied stock_preview_php -> stock_preview_php_pr_1
  derived env inherited base env/resources, branch DATABASE_URL/DB_* aliases,
  hosts/scale-to-zero; org secret APP_KEY injected
deploy 281 succeeded from preview-branch commit 88c81ee (isolated build)
  -> host.docker.internal:5050/stock-preview:manual-281
GET pr-1 host /up HTTP+HTTPS 200, / 200; /fixture
  release=preview-pr-1, branch_marker=preview-branch, events=[main-seed],
  db_ok=true, migrations=4
pod .env mode 0600 DB_DATABASE=stock_preview_php_pr_1
kubectl exec fixture:event preview-only -> branch has [main-seed, preview-only],
  main DB stays [main-seed] (branch isolation)
POST /api/previews/84/database/refresh -> 200
  new branch stock_preview_php_pr_1_1797512624683 copied main-seed/main-seed-2,
  old branch dropped, Preview/derived env updated, pod rolled to new branch;
  /fixture events=[main-seed, main-seed-2]
DELETE /api/previews/84 -> 204: branch DB dropped, Preview/derived env/pod
  gone, preview host -> 404, previews []
secret inheritance live: base env secret APP_KEY (org secret removed)
  -> derived secret stock-preview-pr-2-secrets inherited APP_KEY
  (annotation stratus.dev/preview-inherited-keys=["APP_KEY"], ownerRef
  stock-preview-pr-2); deploy 282 succeeded (manual-282) and /fixture worked
  with the inherited key; rotating base APP_KEY updated preview secret in 33s;
  deleting PR 2 GC'd the secret and dropped its branch DB
cleanup: app 204, stock_preview_php dropped, branch/drop Jobs deleted, Zot
  stock-preview manifests/dir removed (catalog [siren, stratus/php,
  stratus/rust]), node stock-preview images removed, git daemon stopped, temp
  dirs and org APP_KEY removed; 6 pods, 0 Jobs, apps [siren], API health 200,
  staging HTTP/HTTPS 200, disk ~3.3 GiB free
```

Tests: operator **36** (+2 preview secret merge); fmt and clippy clean;
operator release rebuilt via watchdog (11.7s) and restarted detached.

## Laravel PHP runtime — Horizon fixture against external Valkey (loop 803)

Shipped `docs/37` §7 item 3:

- Extended `deploy/images/php/fixtures/stock-laravel` with `laravel/horizon`
  `^5.47` (`composer.lock` pins v5.52.0), the published `config/horizon.php`
  (`redis` connection, one process per worker pod by default via
  `HORIZON_MAX_PROCESSES`, `minProcesses: 1`), a `FailFixtureEvent` job that
  fails once and succeeds on retry, `fixture:queue --count/--sleep` for
  backlog tests, and `/fixture` `queue_connection`/`failed_jobs`/`horizon`
  fields. `scripts/test-php-image.py` snapshots the new package/config/jobs.
- Fixed control-plane queue resource resolution found live:
  `environments::env_from_sources`/`environment_variable` follow pod `envFrom`
  order (organization, attached `<resource>-env`, `<env>-secrets`, explicit
  `spec.env` wins), used by failed jobs (`DATABASE_URL`/`REDIS_URL`),
  queue purge, depth, autoscale, alerts, and history. Queue keys now cover
  Laravel PHP's prefixed `queues:name` (and `queues:{name}` for clustered/Rust
  apps): depth sums candidates, purge clears all, failed-job retry selects the
  runtime's key convention (`failed_jobs::queue_key` unit tests).

Verified live on kind with the fixture served by a local git daemon
(`git://host.docker.internal:9418/horizon-fixture.git`, commit `020679a`),
external Postgres `horizon_php` on `stratus-postgres`, external Valkey
`horizon-cache` (`redis://stratus-valkey:6379/0`), app `horizon-fixture`
(`php-laravel`) + env `horizon-main` (`horizon.siren.local`, 512Mi,
`QUEUE_CONNECTION=redis`, `APP_NAME=HorizonFixture`,
`HORIZON_MAX_PROCESSES=1`, `FIXTURE_RELEASE=horizon-v1`, `APP_KEY` secret,
resources `[horizon-db,horizon-cache]`):

```
deploy 283 succeeded (in-cluster BuildKit Job) -> host.docker.internal:5050/
  horizon-fixture:manual-283
GET /up HTTP+HTTPS 200; /fixture laravel 13.48.0/php 8.5.13/db_ok/migrations 4/
  queue_connection=redis/horizon=true/config_cached=true
POST /api/applications/horizon-fixture/queues (horizon-workers default 1..3,
  command ["php","artisan","horizon"]) -> Deployment command matches,
  3 pods -> Horizon log "Horizon started successfully."
POST command "php artisan fixture:queue --name horizon-job" -> Job Complete;
  Horizon processed it: /fixture events [horizon-job]
POST command "php artisan fixture:fail --name horizon-fail" -> Horizon logged
  FailFixtureEvent FAIL; /fixture failed_jobs=1; GET /api/environments/
  horizon-main/failed-jobs -> available true total 1 (RuntimeException,
  connection redis, queue default); CLI failed-jobs printed the same row
POST .../failed-jobs/1/retry -> 200 {"retried":1,"queue":"default"}
  (found live: PHP redirects Redis queue keys to <prefix>queues:name, so
  retry/failed-job fix pushed to horizonfixture-database-queues:default;
  re-verified with #3 -> event horizon-retry2-retried, failed_jobs 0)
POST /api/queues/autoscale empty: dry+real 3->1 worker, Deployment replicas 1
POST command "php artisan fixture:queue --name slow --count=60 --sleep=1":
  queued 60; depth endpoint 58 (resource-secret REDIS_URL + prefix key);
  dry+real autoscale 1->3 (depth 58, desired 3); Deployment replicas 3 with
  3/3 pods Ready; drained to depth 0 in 16s; real autoscale 3->1,
  Deployment replicas 1; /fixture events 66 incl slow-1..slow-60
cleanup: app 204 (CR/Deployment/queue/pods/secrets gone), horizon_php
  dropped, leftover pod deleted, Valkey db0 keys 0, Zot
  horizon-fixture manifests/dir removed (catalog [siren, stratus/php,
  stratus/rust]), node manual-283 image removed, git daemon stopped, temp
  files removed; 6 pods, 0 Jobs, apps [siren], API health 200, staging
  HTTP/HTTPS 200, disk ~3.3 GiB free
```

Tests: control plane **360** (+2 net: env precedence/queue-key tests and
failed-job queue-key test; preview test moved to shared helper), php-image 1
extended; fmt clean; control-plane release rebuilt via watchdog (87s) and
restarted detached.

## Environment variable merge semantics (loop 804)

Fixed the drift between the documented merge contract and the staged
configuration path:

- `PUT /api/environments/{environment}/variables` (and
  `POST .../variables/import`) now stage only the supplied keys through
  `merge_variable_changes`, so existing applied variables are preserved.
  Previously the staging refactor inserted explicit `null` removals for every
  applied key omitted from the request, turning `env-set` and MCP
  `set_env_var` into replacements.
- CLI `env-update --env` now sends variables through that merge endpoint
  instead of PATCH `env`. PATCH `env` keeps its intentional deletion-aware
  replace semantics for API/Terraform callers and the OpenAPI schema says so;
  PATCH `secrets` keeps merging into the environment Secret.

Verified live on kind with throwaway app `varmerge-probe` and env
`varmerge-env` seeded with `KEEP_ONE=one`, `KEEP_TWO=two`:

```
stratus env-update varmerge-env --env NEW=three --secret SECRET_ONE=alpha
  -> effective {KEEP_ONE, KEEP_TWO, NEW}, pending {env: {NEW: three}},
     CR spec.env still {KEEP_ONE, KEEP_TWO}; keys [SECRET_ONE]
stratus env-update varmerge-env --secret SECRET_TWO=beta
  -> keys [SECRET_ONE, SECRET_TWO], secret data alpha/beta
stratus env-set varmerge-env SET_ONE=1
  -> effective {KEEP_ONE, KEEP_TWO, NEW, SET_ONE},
     pending {env: {NEW: three, SET_ONE: 1}}
cleanup: DELETE /api/applications/varmerge-probe -> 204 (env CR/Secret gone),
  6 pods, 0 Jobs, apps [siren], API health 200, staging HTTP/HTTPS 200,
  disk ~3.5 GiB free
```

Tests: control plane **361** (+1 `merges_variables_without_staging_removals`);
fmt and clippy `-D warnings` clean; control-plane and CLI releases rebuilt via
watchdog (75s/25s) and restarted detached.

## Laravel PHP runtime — Horizon against bundled managed Cache (loop 805)

Repeated the Horizon acceptance (docs/37 §7 item 3 follow-up) against a
bundled operator-managed `Cache` instead of external Valkey:

- `POST /api/applications/horizon-managed/caches` created the managed Cache
  `horizon-managed-cache` (`256 MB`, `allkeys-lru`); the operator created its
  Deployment, Service, PVC, and `<cache>-env` Secret. The Secret carried
  `REDIS_URL=redis://horizon-managed-cache.default.svc.cluster.local:6379`
  plus `REDIS_HOST`/`REDIS_PORT`/`REDIS_DB`/`REDIS_CACHE_DB`; the environment
  pod and Horizon worker pod both received all aliases through `envFrom`.
- Throwaway app `horizon-managed` (`php-laravel`) and env
  `horizon-managed-main` (external Postgres database `horizon-managed-db`,
  attached `[horizon-managed-db, horizon-managed-cache]`, 512Mi) git-built
  the committed stock Laravel fixture (`8c838d8`) with BuildKit as deployment
  **284** (`host.docker.internal:5050/horizon-managed:manual-284`).
- Verified `/up` HTTP+HTTPS **200** and `/fixture` reporting
  `release=managed-v1`, `db_ok=true`, `migrations=4`, `config_cached=true`,
  `queue_connection=redis`, `horizon=true`. The queue
  `horizon-managed-workers` ran `["php","artisan","horizon"]`, logged
  `Horizon started successfully.`, and processed `managed-job`.
- `fixture:fail --name managed-fail` produced `failed_jobs=1` and
  `GET /api/environments/horizon-managed-main/failed-jobs` returned the
  `RuntimeException` row. Found and fixed a managed-resource bug live:
  `services/failed_jobs.rs` matched pods by the full URL host, so managed
  FQDNs (`<name>.<ns>.svc.cluster.local`) never matched `<name>-...` pods and
  `POST .../failed-jobs/1/retry` fell through to a direct host Redis connect
  that timed out (503 `timed out`, 5.2 s). Added `pod_host` to strip the
  service domain before pod matching (used by DB `pod_for` and Redis
  `push_redis`; unit test `strips_service_domain_from_pod_hosts`); retry then
  returned `200 {"retried":1,"queue":"default"}` in **0.24 s**, processed
  `managed-fail-retried`, and `failed_jobs` dropped to 0.
- With the host dev `STRATUS_QUEUE_REDIS_URL` temporarily pointed at a
  port-forward of the managed cache (`56380`, restored to `56379` and the
  control plane restarted after), a 60-job backlog
  (`fixture:queue --name slow --count=60 --sleep=1`) showed
  `GET /api/queues/horizon-managed-workers/depth` **58** matching the managed
  cache `valkey-cli LLEN` **58**; dry and real `POST /api/queues/autoscale`
  both reported depth 58 and desired 3, scaling 1->3 with 3 Ready pods. After
  drain to depth 0 (managed cache LLEN 0), real autoscale scaled 3->1; all 60
  slow jobs plus earlier jobs appeared in `/fixture` (93 events) and cache
  stats read `1.83M` memory / 111 keys.

Cleanup: `DELETE /api/applications/horizon-managed` returned 204 and removed
the env/queue/db/cache CRs, Deployments, Pods, PVC, Service, and
`horizon-managed-cache-env`; `horizon_managed_php` dropped; Zot
`horizon-managed:manual-284` manifest deleted (catalog `[siren, stratus/php,
stratus/rust]`); node `manual-284` image removed; git daemon and port-forward
stopped; temp dirs/files removed; 6 pods, 0 Jobs, apps `[siren]`, API health
200, staging HTTP/HTTPS 200, disk **~3.4 GiB free** on `/`.

Tests: control plane **362** (+1 unit test); targeted test run 4 passed; fmt
clean; control-plane release rebuilt via watchdog (78s) and restarted
detached.

## Managed-cache queue depth/purge/autoscale through the cache pod (loop 806)

Closed the loop-805 follow-up: queue operations now use the environment's
effective `REDIS_URL` (explicit env, then attached resource/env secrets)
before the process-level `STRATUS_QUEUE_REDIS_URL` fallback, and execute
`redis-cli` in the matching running pod (service FQDN stripped with
`pod_host`) instead of requiring a host port-forward. Commands against truly
external Redis still connect directly.

Verified live on kind with throwaway `queue-probe` / `queue-probe-cache`
(managed Valkey, 128 MB) / `queue-probe-main` (attached cache,
`APP_NAME=QueueProbe`) / `queue-probe-workers` while the host control plane
still had `STRATUS_QUEUE_REDIS_URL=redis://127.0.0.1:56379`:

- 45 jobs pushed into the managed cache pod's
  `queueprobe-database-queues:default` returned
  `GET /api/queues/queue-probe-workers/depth` **45** in 88ms while
  `stratus-valkey` held 0 for the same key, proving the attached cache's
  `REDIS_URL` won and the command ran in the managed cache pod.
- Dry and real `POST /api/queues/autoscale` both reported depth 45 and scaled
  `desiredWorkers` 4->3; `POST /api/queues/queue-probe-workers/purge`
  returned `{"purged":45}` with managed `LLEN` 0; real autoscale then scaled
  3->1.

Cleanup: `DELETE /api/applications/queue-probe` returned 204 and removed the
env/queue/cache CRs, pods, PVC, and `<cache>-env`; 0 Jobs, only `siren` app,
API health 200, staging HTTP/HTTPS 200, 6 default pods, disk **~3.6 GiB
free** on `/`.

Tests: control plane **365** (+3 unit tests for URL precedence and counter
parsing); fmt/clippy clean; control-plane release rebuilt via watchdog (85s)
and restarted detached.

## Rust client regeneration and `make ci` parity (loop 807)

Closed the loop-806 follow-up so the committed Rust client matches its
generator and the local CI mirror passes end to end again.

- Regenerated `packages/api-client/rust/src/lib.rs` with
  `python3 packages/api-client/generate-rust.py` and `cargo fmt`; the only
  content change was removing the stale `#[serde(default)]` on
  `BuildPlan.root_directory` (362 generated methods / 243 models, 5 client
  tests pass).
- `make ci` surfaced formatting drift left by loops 800/802/806 in
  `apps/control-plane/src/http/handlers/queues.rs`,
  `apps/control-plane/src/services/queue_redis.rs`,
  `services/operator/src/reconciler.rs`, and
  `services/operator/src/resources.rs`; normalized with `cargo fmt` (no
  behavior change).
- Verified: `STRATUS_CI_SKIP_DISK_CHECK=1
  STRATUS_CI_TARGET=/Volumes/PortableSSD/stratus-ci-target make ci` reached
  **All CI checks passed** (domain 64, client 5, gateway 48, secrets 10,
  control plane 365, operator 36, Terraform provider, SBOM/secret scan, docs
  site, shell/YAML checks). Runs no longer require rebuilding the live
  control-plane/operator binaries because only client generation and source
  formatting changed.
- Live re-check: API health 200 with token, staging HTTP/HTTPS 200, 6 default
  pods, 0 Jobs, only `siren` app, disk **~3.0 GiB free** on `/` after the CI
  run; no throwaway resources were created.

## PHP 8.6 stock Laravel fixture and default promotion (loop 808)

Completed the loop-8 candidate after the 3h ralph pass stopped on an OrbStack
outage. PHP 8.6 base images were already built/pushed to Zot by the aborted
iteration; this loop finished verification, fixed a retry bug, and promoted
8.6 to the default.

- **Base images:** official `php:8.6` dropped PEAR/PECL and omits `mbstring`.
  `deploy/images/php/Dockerfile` and `Dockerfile.octane` now install
  `libonig-dev`, compile `mbstring` when missing, and build `phpredis`
  6.4.0RC3 from source when `pecl` is absent. Zot serves
  `stratus/php:{8.6-fpm-bookworm,8.6-octane-bookworm}` alongside the 8.5 tags
  (tags list verified via `/v2/stratus/php/tags/list`).
- **Default promotion:** `php-laravel.yaml`, control-plane
  `DEFAULT_PHP_VERSION`/`resolve_php_version`, domain `BuildSpec::for_runtime`,
  `deploy/images/php` Dockerfile defaults, and
  `fixtures/expected-images.json` moved to **8.6**; `PHP_VERSION=8.5` remains
  supported and unit-tested. READMEs, `docs/17`, `docs/30`, `docs/37` updated.
- **Live verification (kind, throwaway `php86-stock` / `php86-env`, external
  Postgres `php86_stock`):** deployment **352 succeeded** with
  `host.docker.internal:5050/php86-stock:manual-352`; pod PHP
  `8.6.0 (cli) (built: Nov 24 2026) (ZTS)` with `mbstring` and `redis`
  extensions; `/workspace/.env` mode 0600; `/up` HTTP+HTTPS **200**;
  `/fixture` reported `laravel 13.48.0`, `php 8.6.0`,
  `release php86-default`, `db_ok true`, `migrations 4`, `config_cached true`,
  `storage_writable true`, scheduler events recorded; scheduler CronJob Jobs
  completed. Build plan rendered `FROM host.docker.internal:5050/stratus/php:8.6-fpm-bookworm`
  (dev override) and unit tests assert the default `ghcr.io/stratus/php:8.6-fpm-bookworm`
  plus the 8.6 Octane base.
- **Retry fix:** deployment 351 succeeded at rollout but was recorded
  `health_failed` (`rollout deadline exceeded`) because `wait_ready` read a
  stale `ProgressDeadlineExceeded` condition left by the earlier failed
  rollout. `services/deployment.rs::rollout_failed` now ignores Progressing
  failure conditions updated before the current wait started; new unit test
  covers stale vs fresh conditions. Control plane rebuilt via watchdog
  (176s) on the SSD target and restarted detached.
- **Recovery/cleanup:** OrbStack restarted, port-forwards (55432/56379/
  18084/18443) and operator restarted detached; leftover `php86-env` pod/Job
  and failed deployment 285/318 artifacts removed. Final cleanup: app delete
  **204**, `php86_stock` dropped, Zot `php86-stock` manifests + dir removed,
  node images `manual-318/351/352` removed, git daemon stopped, leftover build
  secret/configmaps deleted. Final state: 6 default pods, 0 Jobs, apps
  `[siren]`, API health 200, staging HTTP/HTTPS 200, Zot catalog
  `[siren, stratus/php, stratus/rust]`, disk **~4.4 GiB free** on `/`.
- **Tests:** control plane **366** (+1), domain 64, `scripts/test-php-image.py`
  passes (4 tags, 19 extensions, stock fixture snapshot); full
  `STRATUS_CI_SKIP_DISK_CHECK=1 STRATUS_CI_TARGET=/Volumes/PortableSSD/stratus-ci-target make ci`
  passed end to end.

## Laravel PHP runtime — Octane fixture on PHP 8.6 default (loop 809)

Verified the loop-801 Octane/FrankenPHP fixture on the loop-808 default PHP
8.6 Octane base image.

- Fixture served from a local git daemon (`stock-laravel` commit `9bfde5f`);
  throwaway app `php86-octane`, env `php86-octane-env` (host
  `php86-octane.siren.local`, 512Mi, `PHP_RUNTIME=octane`, default
  `PHP_VERSION`, `FIXTURE_RELEASE=octane-86`, `APP_KEY` secret), external
  Postgres `php86-octane-db` (`php86_octane_stock`). The dev control plane was
  temporarily restarted with
  `STRATUS_BUILD_BASE_IMAGE_PHP=host.docker.internal:5050/stratus/php:8.6-octane-bookworm`
  for the in-cluster build, then restored to the FPM override.
- Deployment **353 succeeded** (47s); build pulled
  `stratus/php:8.6-octane-bookworm@sha256:ec9ee370...` and pushed
  `host.docker.internal:5050/php86-octane:manual-353`
  (`sha256:abb6b17163c7268ea7309327a5d2c1de9dcf113225553679723084e63c7c0a38`).
  Pod PHP `8.6.0 (cli) (built: Nov 24 2026 04:20:24) (ZTS)` with `mbstring`
  and `redis`, log `php-entrypoint: octane workers=5 (memory 512MB)` and
  `INFO Server running…`; `/up` HTTP+HTTPS **200**, `/` 200 (35,791 bytes),
  `/fixture` `laravel 13.48.0` / `php 8.6.0` / `release octane-86` /
  `db_ok true` / `migrations 4` / `config_cached true` /
  `storage_writable true` / `horizon true`. Doctor reported 0 blockers,
  2 warnings (`local_filesystem`, `prebuilt_deploy_command`) and 4 info
  checks including `php_octane_runtime`.
- Scale-to-zero: patched `scaleToZero: true`, `replicas: 0`,
  `sleepTimeoutSeconds: 30`, waited 32s idle, then the first `/up` through
  the gateway returned **200 in 12s** (pod 1/1 Running), followed by
  post-wake HTTP+HTTPS **200** and `/fixture` still `php 8.6.0` /
  `octane-86`.
- Observations: the first container start exited 1 with `No space left on
  device` writing Octane's server state file while the in-cluster build had
  temporarily consumed node disk; the kubelet restart succeeded (container
  Restart Count 1). A first wake probe with `sleepTimeoutSeconds: 5` failed
  503 after 60s (`timed out waiting for the deployment`): the running dev
  `gateway:linux` image predates the loop-786 `waking`-set fix, so its idle
  watcher scaled the environment back to 0 before the 10s readiness initial
  delay / 5s minReadySeconds completed. The source fix is already tested
  (gateway 48 tests); rebuild/import the dev gateway image before relying on
  short-timeout wake.
- Cleanup: app deleted **204** (env/DB CRs, pods, secrets gone),
  `php86_octane_stock` dropped, Zot `php86-octane` manifest deleted (202) and
  registry dir removed, node `manual-353` image removed, git daemon stopped,
  temp dir removed, control plane restarted with the original
  `/tmp/start-cp-keyfile.sh`. Final state: 6 default pods, 0 Jobs, apps
  `[siren]`, API health 200, staging HTTP/HTTPS 200, Zot catalog
  `[siren, stratus/php, stratus/rust]`, disk **~3.8 GiB free** on `/`.

Tests: no Rust changes; `scripts/test-php-image.py` passes (4 tags,
19 extensions, stock fixture snapshot including Octane files).

## Gateway wake image rebuild and short-timeout wake proof (loop 810)

Closed the loop-809 follow-up: rebuilt the dev `gateway:linux` image from
current source (including the loop-786 `waking`-set fix) and proved
`sleepTimeoutSeconds: 5` scale-to-zero wake on both PHP 8.6 stock fixtures.

- **Build/rollout:** compiled `stratus-gateway` release in Docker from the Zot
  `127.0.0.1:5050/stratus/rust:1.100-bookworm` builder (37s), layered the
  binary onto the existing `gateway:linux` image (binary sha256
  `972a4f0c…`), imported into kind (`sha256:d56b3377…`, replacing
  `sha256:56d4c745…`), ran `kubectl rollout restart deploy/stratus-gateway`,
  and restarted the 18084/18443 port-forwards detached.
- **Fixture:** committed `deploy/images/php/fixtures/stock-laravel` served by a
  local git daemon (`stock-wake.git`, commit `78b415c`), throwaway app
  `php86-wake` with external Postgres `php86-wake-db`
  (`postgres://postgres:postgres@stratus-postgres:5432/php86_wake_stock`).
  - **Octane:** env `php86-wake-env` (`PHP_RUNTIME=octane`, default
    `PHP_VERSION` 8.6, `FIXTURE_RELEASE=wake-86`, `APP_KEY` secret, 512Mi), dev
    control plane temporarily restarted with the
    `host.docker.internal:5050/stratus/php:8.6-octane-bookworm` base override.
    Deployment **355 succeeded** (via in-cluster BuildKit Job and local git
    daemon); pod log `php-entrypoint: octane workers=5 (memory 512MB)` and
    `Server running`; `/up` HTTP+HTTPS **200**; `/fixture` `laravel 13.48.0`
    / `php 8.6.0` / `release wake-86` / `db_ok true` / `migrations 4` /
    `config_cached true` / `horizon true` / `storage_writable true`.
    `PATCH /api/environments/php86-wake-env` with `scale_to_zero: true`,
    `sleep_timeout_seconds: 5`, `replicas: 0` -> CR `spec.replicas 0`, 0 pods;
    after 7s idle the first gateway `/up` returned **200 in 12.17s** (pod
    `1/1 Running`, CR replicas 1), followed by post-wake HTTP+HTTPS 200 and
    `/fixture` still `wake-86`.
  - **FPM:** restored the control plane to the original FPM override and
    created `php86-wake-fpm-env` (`PHP_RUNTIME=fpm`, `FIXTURE_RELEASE=wake-86-fpm`).
    Deployment **356 succeeded**; `/up` 200 and `/fixture` `wake-86-fpm`; the
    same 5s scale-to-zero cycle woke on the first gateway `/up` with **200 in
    13.17s** (pod `1/1 Running`) and `/fixture` still `wake-86-fpm`.
- **Tests:** no Rust source changes; `cargo test --manifest-path
  services/gateway/Cargo.toml` passes **48** tests (33 lib + 15 bin),
  including `idle_scale_down_skips_a_waking_host_and_starts_after_wake`.
- **Cleanup:** `DELETE /api/applications/php86-wake` **204** removed both
  environments, DB resource/secret, pods, cronjobs and secrets;
  `php86_wake_stock` dropped; Zot `php86-wake` manifests deleted (202) and
  registry dir removed (catalog `[siren, stratus/php, stratus/rust]`); node
  `manual-355`/`manual-356` images removed; git daemon stopped; temp fixture,
  build context, gateway binary and host Docker build images/builder cache
  pruned; control plane restored/restarted detached with the FPM
  `/tmp/start-cp-keyfile.sh`. Final state: 6 default pods, 0 Jobs, apps
  `[siren]`, API health 200, staging HTTP/HTTPS 200, disk **~3.3 GiB free**
  on `/`.

## Doctor image provenance for git-built environments (loop 811)

Reconciled the doctor `prebuilt_deploy_command` warning and runtime summary
for git-built environments, which also carry `spec.image` after rollout.

- **Control plane:** `services/doctor.rs::image_is_prebuilt` classifies an
  image from the newest matching deployment digest (`prebuilt` vs build digest;
  no matching deployment means the image was set directly and is prebuilt).
  `http/handlers/environments.rs::spec_image_is_prebuilt` queries the
  environment's deployments for that exact image and passes the flag to both
  `EnvironmentFacts` (`prebuilt_image`) and `runtime_summary(... prebuilt_image)`.
  `prebuilt_deploy_command` now fires only for prebuilt images without an
  explicit `deployCommand`; git-built images with the implicit runtime default
  no longer warn, and `runtime.deploy_command` shows the effective default
  (`php artisan migrate --force` / `/usr/local/bin/<app> migrate --force`).
- **Tests:** `image_provenance_distinguishes_built_and_prebuilt_images` plus the
  doctor prebuilt/git-built cases; runtime summary prebuilt and git-built PHP
  and Rust cases. Targeted runs: doctor **16**, runtime_commands **5** pass;
  control plane **367**.
- **Live on kind:** throwaway app `doctor-probe` (`php-laravel`, git-served
  `stock-laravel`, external Postgres `doctor_probe`, env `doctor-probe-main`)
  built in the in-cluster Job as deployment **358** (`manual-358`, digest
  `sha256:13c3718a...`); `/up` HTTP+HTTPS **200**. `GET
  /api/environments/doctor-probe-main/doctor` returned only `local_filesystem`
  warning (no `prebuilt_deploy_command`) and runtime `deploy_command: php
  artisan migrate --force`; CLI doctor matched. A second env
  `doctor-probe-prebuilt` with a direct image still returned
  `prebuilt_deploy_command` and runtime `deploy_command: null`. Note: the first
  attempt with minimal `fixtures/laravel-app` exposed that the PHP Dockerfile
  runs `npm ci && npm run build` even without Node manifests (listed as the next
  candidate).
- **Cleanup:** app delete **204**, `doctor_probe` dropped, Zot `doctor-probe`
  manifest **202** (catalog `[siren, stratus/php, stratus/rust]`), node
  `manual-358` image removed, git daemon stopped, temp dirs/files removed.
  Final: 6 pods, 0 Jobs, apps `[siren]`, API health 200, staging HTTP/HTTPS
  200, disk **~3.1 GiB free** on `/`. Control-plane release rebuilt via
  watchdog (129s, SSD target) and restarted detached.

## Composer-only PHP build plan — conditional Node steps (loop 812)

Shipped `docs/37` Phase 2 follow-up (exposed at loop 811):

- `BuildSpec::laravel_php_with` default `build_commands` now runs the Node
  steps as `if [ -f package.json ]; then npm ci && npm run build; fi` after
  `composer install --no-dev ...`; `render_php_dockerfile` already joins
  commands with `&&` and appends `|| exit 1`, so the gate preserves build
  failure propagation and cleanup. Updated the PHP Dockerfile snapshots
  (`php-dockerfile.txt`, `php-dockerfile-octane.txt`,
  `php-dockerfile-build-env.txt`), `packages/runtime-specs/php-laravel.yaml`,
  and `docs/37`; added `php_plan_gates_npm_steps_on_package_json` in the
  control-plane build service and snapshot checks in
  `scripts/test-php-image.py`.
- **Live on kind (minimal fixture):** served the committed
  `deploy/images/php/fixtures/laravel-app` (no `package.json`/lockfile) from a
  local git daemon as `git://host.docker.internal:9418/minimal.git` (commit
  `7bc32c9`), attached external Postgres `fixture_minimal` on
  `stratus-postgres` as `minimal-fixture-db`, and created throwaway app
  `fixture-minimal` (`php-laravel`) with env `fixture-minimal-env`
  (`FIXTURE_RELEASE=minimal-v1`, `APP_KEY` secret, `memory_limit: 512Mi`).
  Build-plan showed the gated command on
  `stratus/php:8.6-fpm-bookworm`; deployment **359** succeeded in **28s**,
  pod 1/1 Running. `/up` HTTP+HTTPS **200**, `/` returned
  `{"service":"php-fixture","release":"minimal-v1"}`, `/env` reported
  `db_ok=true`, `db_rows=1` (default `php artisan migrate --force` ran),
  `config_cached=true`, `env_file_mode=600`, `env_file_owner=1000`,
  `php_runtime=fpm`, and all `DB_*`/`DATABASE_URL` aliases true.
- **Live regression (Node path):** served the committed `stock-laravel`
  fixture from the git daemon, external Postgres `stock_gate_php`, app
  `stock-gate` + env `stock-gate-main` (`FIXTURE_RELEASE=gate-v1`, 512Mi):
  deployment **360** succeeded in **29s**. Build logs showed `added 99
  packages`, `vite v8.4.4`, `built in 358ms`; `/up` HTTP+HTTPS **200**,
  `/fixture` reported Laravel 13.48.0 / PHP 8.6.0 / release `gate-v1` /
  `db_ok=true` / migrations 4 / `config_cached=true`.
- **Tests:** control plane **368** (+1), domain **64** (snapshots updated),
  `scripts/test-php-image.py` passes, `cargo fmt --check` clean. Control-plane
  release rebuilt via watchdog on the SSD target (74s) and restarted detached.
- **Cleanup:** apps deleted **204**, `fixture_minimal` and `stock_gate_php`
  dropped, Zot `fixture-minimal`/`stock-gate` manifests removed (catalog
  `[siren, stratus/php, stratus/rust]`), node images `manual-359`/`manual-360`
  removed, git daemons stopped, temp repos/files removed. Final: 6 pods, 0
  Jobs, apps `[siren]`, API health 200, staging HTTP/HTTPS 200 with
  `Host: staging.siren.local`, disk **~3.3 GiB free** on `/`.

## Script/lockfile-aware PHP Node steps (loop 813)

Shipped the loop-812 follow-up in `crates/domain/src/build.rs`:

- The default PHP `build_commands` now gates each Node step independently:
  `if [ -f package.json ]; then if [ -f package-lock.json ]; then npm ci; fi;
  if node -e "const s=require('./package.json').scripts||{}; process.exit(s.build
  ? 0 : 1)"; then npm run build; fi; fi`. A Composer-only app skips both, a
  lockfile-less app with `scripts.build` skips `npm ci` but runs
  `npm run build`, and a stock Laravel app with `package-lock.json` +
  `scripts.build` runs both. Updated Dockerfile snapshots
  (`php-dockerfile*.txt`), `php-laravel.yaml`, control-plane/domain gate
  assertions, and `scripts/test-php-image.py`; added committed
  `deploy/images/php/fixtures/node-no-lock` (`package.json` with a build
  script, no lockfile) plus snapshot checks.
- **Live on kind:** served three fixture repos from a local git daemon
  (`composer` = `fixtures/laravel-app`, `nolock` = `fixtures/node-no-lock`,
  `stock` = `fixtures/stock-laravel`) with external Postgres resources on
  `stratus-postgres` and 512Mi PHP environments; the build-plan response
  showed the new gate on `stratus/php:8.6-fpm-bookworm`.
  - **Composer-only:** deployment **361** `live`; build log ran only
    Composer (no Node step); `/up` HTTP+HTTPS **200**, `/` release
    `composer-813`, `/env` `db_ok=true`, `db_rows=1`, `config_cached=true`,
    `php_runtime=fpm`.
  - **Lockfile-less Node:** deployment **362** `live`; build log printed
    `> node -e "console.log('fixture no-lock build ok')"` and
    `fixture no-lock build ok` with no `npm ci`; `/up` HTTP+HTTPS **200**,
    `/` release `nolock-813`, `/env` `db_ok=true`, `db_rows=1`,
    `config_cached=true`.
  - **Stock Node/Vite regression:** deployment **363** `live`; build log
    showed `added 99 packages`, `vite v8.4.4`, `built in 348ms`; `/up`
    HTTP+HTTPS **200**, `/fixture` Laravel 13.48.0 / PHP 8.6.0 / release
    `stock-813` / `db_ok=true` / migrations 4 / `config_cached=true`.
- **Tests:** control plane **368** (gate assertion updated), domain **64**
  (command/snapshots updated), `scripts/test-php-image.py` passes with the
  new fixture checks, `cargo fmt --check` clean. Control-plane release rebuilt
  via watchdog on the SSD target (77s) and restarted detached.
- **Cleanup:** apps deleted **204**, `loop813_{composer,nolock,stock}`
  dropped, Zot `loop813-*` repo dirs removed (catalog
  `[siren, stratus/php, stratus/rust]`), node images `manual-361/362/363`
  removed, git daemon stopped, temp repos/files removed. Final: 6 pods, 0
  Jobs, apps `[siren]`, API health 200, staging HTTP/HTTPS 200, disk
  **~2.6 GiB free** on `/`.
- **Next candidate:** PHP deploy preflight guard for missing `APP_KEY`
  (reject `php-laravel` deploys without an `APP_KEY` env or secret with a
  clear fix, matching the PHP doctor, and verify live with throwaway envs).

## PHP missing-APP_KEY deploy preflight (loop 814)

- Added a shared `PHP_MISSING_APP_KEY_MESSAGE` and `resolve_php_app_key` in
  `services/build.rs` mirroring the PHP doctor's `missing_app_key` blocker;
  doctor now reuses the constant. `handlers/deploy.rs` reads the environment
  `<slug>-secrets` keys for `php-laravel` and returns a **422** with the doctor
  fix message before enqueueing when `APP_KEY` is absent from applied env and
  the environment Secret. Laravel Rust is unchanged.
- Unit test covers the Laravel Rust bypass, missing-key fix wording, blank
  env values, `env.APP_KEY`, and Secret key detection.
- **Live on kind** with throwaway app `appkey-probe`:
  - `appkey-probe-main` without `APP_KEY`: `GET /doctor` blockers included
    `missing_app_key`; `POST /deploy {}` returned **422** with
    `APP_KEY is not set; sessions, encryption, and cookies fail at boot. Set
    APP_KEY (\`php artisan key:generate --show\`) as an environment secret.`
    and `GET /deployments` was `[]` (nothing enqueued).
  - `PUT /variables {"APP_KEY": ...}` staged `pending.secrets.APP_KEY` and
    wrote the Secret (`GET /secrets` keys `["APP_KEY"]`); doctor dropped the
    blocker; `POST /deploy {"commit":"HEAD"}` returned the commit-validation
    **422** (`commit must be a 7-40 character hex SHA`), proving the APP_KEY
    preflight passed. `DELETE /secrets/APP_KEY` restored the **422**
    missing-APP_KEY response.
  - `appkey-probe-inline` created with `env.APP_KEY` also passed the preflight
    (commit-validation **422**).
- **Tests:** control plane **369** (+1), `cargo fmt --check` and clippy
  (`-D warnings`) clean, `scripts/test-php-image.py` passes. Control-plane
  release rebuilt via watchdog on the SSD target (70s) and restarted detached.
- **Cleanup:** `DELETE /api/applications/appkey-probe` **204**; no probe CR,
  Secret, Deployment, or pod remained, 0 Jobs, 6 pods, apps `[siren]`, API
  health 200, staging HTTP/HTTPS 200, disk **~2.8 GiB free** on `/`.
- **Next candidate:** extend the PHP `APP_KEY` doctor/deploy check to honor
  `APP_KEY` from organization and attached-resource `envFrom` secrets (and
  pending staged env changes) so shared secrets are not falsely rejected.

## PHP APP_KEY from envFrom secrets and pending changes (loop 815)

- Added `env_from_secret_names` / `env_from_secret_keys` in
  `services/environments.rs` covering the exact operator `envFrom` order
  (`org-<slug>-secrets`, attached `<resource>-env` secrets, then
  `<environment>-secrets`); `env_from_sources` now reuses the same name list.
- Added `build::php_app_key_available` shared by the PHP doctor and deploy
  preflight. `handlers/deploy.rs` and both doctor paths (API and dashboard)
  now evaluate `config_staging::effective_env` with pending staged env edits
  and inspect keys across all injected Secrets.
- Unit tests cover the operator-order secret names and doctor acceptance from
  pending env `APP_KEY` plus an injected secret.
- **Live on kind** with throwaway PHP apps/environments:
  - Organization secret `APP_KEY`: doctor dropped `missing_app_key`; deploy
    `{"commit":"HEAD"}` reached commit-validation **422** (preflight passed);
    deleting the org secret restored doctor blocking and the **422**
    `APP_KEY is not set` response.
  - Attached-resource secret (`kubectl create secret generic probe-res-env`
    with `APP_KEY=...`, env `resources: ["probe-res"]`): same pass-with-secret
    and block-after-delete cycle.
  - Pending staged env (`PATCH .../environments/{slug}` `{"env":{"APP_KEY":
    ...}}`): doctor and deploy preflight accepted the pending add; `DELETE
    .../pending` restored the blocker; pending removal (`PATCH {"env":{}}`) of
    an applied inline `APP_KEY` made doctor and deploy report it missing.
- **Tests:** control plane **371** (+2), `cargo fmt --check` and clippy
  (`-D warnings`) clean. Control-plane release rebuilt via watchdog on the SSD
  target (70s) and restarted detached.
- **Cleanup:** all four probe apps deleted **204**, org secret and
  `probe-res-env` removed, environment CRs only `production`, `siren-pr-7`,
  `smoke`, `staging`; 6 pods, 0 Jobs, apps `[siren]`, API health 200, staging
  HTTP/HTTPS 200, disk **~2.8 GiB free** on `/`.
- **Next candidate:** refresh PHP runtime docs surfaces (docs/30 support
  matrix, docs/31 roadmap, docs/18 release notes, docs/37 phase table) for
  loops 808-815.

## PHP runtime docs surfaces refresh (loop 816)

- Docs-only loop. Refreshed `docs/30-support-matrix.md`,
  `docs/31-roadmap.md`, `docs/18-release-notes.md`, and
  `docs/37-laravel-php-runtime-plan.md` for loops 808-815: PHP 8.6 default,
  stock Laravel 13 and Octane fixtures live on kind, gateway `waking` 5s
  scale-to-zero wake proof, doctor image-provenance prebuilt warning fix,
  Composer-only/lockfile-aware Node build steps, and missing-`APP_KEY`
  deploy preflight honoring `envFrom` secrets and pending staged env changes.
  Updated agent interface counts to 363 operations, 243 models / 362 methods,
  307 CLI commands, 291 MCP tools, 14 resources, 11 prompts.
- **Verification:** `make docs-check` -> 5 docs-site tests OK, `docs site
  check: 53 pages, 54 links verified, 683245 archive bytes, deterministic`.
  Live re-check: API health **200** with token, staging HTTP/HTTPS **200**,
  6 default pods, 0 Jobs, apps `[siren]`, disk **~2.8 GiB free** on `/`.
  No Rust rebuild or service restart needed.
- **Next candidate:** verify PHP 8.5 still builds/deploys the stock Laravel
  fixture after the 8.6 default promotion; secondary: regenerate
  `docs/16-interface-reference.md` (missing `GET /deployments`, still shows
  362 operations).

## PHP 8.5 stock fixture regression after the 8.6 default promotion (loop 817)

- Live verification only; no source changes. Temporarily switched the dev
  control plane's `STRATUS_BUILD_BASE_IMAGE_PHP` override from the 8.6 FPM tag
  to `host.docker.internal:5050/stratus/php:8.5-fpm-bookworm` (restored the
  `/tmp/start-cp-keyfile.sh` original and restarted detached afterwards).
- Served the committed `stock-laravel` fixture from a local git daemon
  (`git://host.docker.internal:9418/stock-laravel.git`, commit
  `4c16f52386519dd9ba6c09d531b3350bbec12346`), attached external Postgres DB
  `loop817_php85` on `stratus-postgres`, and created throwaway app
  `loop817-php85` (`php-laravel`) with env `loop817-php85-main`
  (`PHP_VERSION=8.5`, `FIXTURE_RELEASE=php85-817`, `APP_KEY` secret, 512Mi).
- Build plan showed `FROM host.docker.internal:5050/stratus/php:8.5-fpm-bookworm`
  and deploy command `php artisan migrate --force`. Deployment **364**
  succeeded (`host.docker.internal:5050/loop817-php85:manual-364`, digest
  `sha256:44a4ac4ef002107a55bd580927b85506a36cffacb9a7880e608e61926b02a824`);
  build logs showed Composer (`laravel/framework v13.48.0`) and Node/Vite
  (`added 99 packages`, `vite v8.4.4`, `built in 332ms`). Pod ran PHP
  **8.5.13** (cli, NTS), `/workspace/.env` mode `600` uid `1000`; `/up` HTTP
  and HTTPS **200**; `/fixture` reported `laravel=13.48.0`, `php=8.5.13`,
  `release=php85-817`, `app_env=production`, `config_cached=true`,
  `db_ok=true`, `migrations=4`, `storage_writable=true`; status returned
  `ready=true` and captured `schedule_wake_times=["* * * * *"]`.
- **Cleanup:** app delete **204** removed env/DB resources/pods/secrets; DB
  `loop817_php85` dropped; Zot `loop817-php85` manifest deleted (`202`) and
  directory removed (catalog `[siren, stratus/php, stratus/rust]`); node
  `manual-364` and dangling images removed; git daemon stopped and temp repo
  removed; control plane restored/restarted on 8.6 FPM override. Final: 6
  default pods, 0 Jobs, apps `[siren]`, API health **200**, staging HTTP/HTTPS
  **200**, disk **~4.0 GiB free** on `/`.
- **Next candidate:** regenerate `docs/16-interface-reference.md` (missing
  `GET /deployments`, still shows 362 operations instead of 363).

## Interface reference regeneration (loop 818)

- Docs-only loop. Regenerated `docs/16-interface-reference.md` from
  `packages/api/openapi.yaml`, the live MCP server (`/mcp` catalogs), and
  `stratus --help`: corrected counts to **363 REST operations** (added the
  missing `GET /deployments` row), **291 MCP tools**, **11 prompts**,
  **14 static + 14 templated resources**, **264 OpenAPI component definitions**
  (256 schemas; added `RuntimeSummary`), and **307 CLI commands**; refreshed
  resource descriptions and documented the dynamic per-application,
  per-environment, per-organization, and per-approval URI templates; corrected
  the `docs/17-environment-variables.md` total from 215 to 217; aligned the
  interface counts in `docs/30-support-matrix.md` and
  `docs/18-release-notes.md`.
- **Verification:** live `GET /api/deployments?limit=2` -> **200** (newest row
  deployment 250), `GET /docs/openapi.yaml` -> **200** (363 operations,
  `GET /deployments` present), live MCP `tools/list` **291** and `prompts/list`
  **11** match the doc tables, and `make docs-check` passes (5 docs-site tests,
  53 pages, 54 links verified, deterministic archive). No Rust rebuild or
  service restart needed.
- **Cleanup/final:** 6 default pods, 0 Jobs, apps `[siren]`, API health
  **200**, staging HTTP/HTTPS **200**, disk **~4.0 GiB free** on `/`.
- **Next candidate:** live-verify the PHP 8.5 Octane stock fixture
  (`stratus/php:8.5-octane-bookworm`) after the 8.6 default promotion
  (completing the 8.5/8.6 FPM/Octane matrix after loops 809/817); secondary:
  refresh `docs/19-verification-index.md` (missing loops 813-818).

## PHP 8.5 Octane stock fixture regression after the 8.6 default promotion (loop 819)

- Live verification only; no source changes. Temporarily switched the dev
  control plane's `STRATUS_BUILD_BASE_IMAGE_PHP` override from the 8.6 FPM tag
  to `host.docker.internal:5050/stratus/php:8.5-octane-bookworm`, then
  restored the original script and restarted detached afterwards.
- Served the committed `stock-laravel` fixture from a local git daemon
  (`git://host.docker.internal:9418/stock-laravel.git`, temp repo commit
  `be70232`), attached external Postgres `loop819_php85_octane` on
  `stratus-postgres:5432`, and created throwaway app `loop819-php85-octane`
  (`php-laravel`) with env `loop819-php85-octane-main`
  (`loop819-php85-octane.siren.local`, 512Mi, `PHP_VERSION=8.5`,
  `PHP_RUNTIME=octane`, `FIXTURE_RELEASE=php85-octane-819`, `APP_KEY` secret).
- Build plan showed
  `FROM host.docker.internal:5050/stratus/php:8.5-octane-bookworm` and deploy
  command `php artisan migrate --force`. Deployment **365** succeeded in 36s
  (`host.docker.internal:5050/loop819-php85-octane:manual-365`, digest
  `sha256:72cc40c6c9d0954d793819307419a226b5a8d54148ffd102a0fd7618484d2f43`);
  build logs pulled `stratus/php:8.5-octane-bookworm@sha256:cc47c3de...`,
  ran Composer (`laravel/framework v13.48.0`) and Node/Vite (`added 99
  packages`, `vite v8.4.4`, `built in 313ms`).
- Pod ran PHP **8.5.13** `(cli) ... (ZTS)` with `mbstring` and `redis`,
  `/workspace/.env` mode `600` uid `1000`; entrypoint log
  `octane workers=5 (memory 512MB)` and `Server running`; `/up` HTTP/HTTPS
  **200**, `/` **200** (35,847 bytes), `/fixture` reported
  `laravel=13.48.0`, `php=8.5.13`, `release=php85-octane-819`,
  `app_env=production`, `config_cached=true`, `db_ok=true`, `migrations=4`,
  `horizon=true`, `storage_writable=true`; status returned `ready=true` with
  `schedule_wake_times=["* * * * *"]` and computed next wake; doctor runtime
  reported `php_version=8.5`, `server=octane`, `octane_workers=5`
  (`memory-derived`), `deploy_command=php artisan migrate --force`.
- This completes the PHP 8.5/8.6 × FPM/Octane stock-fixture matrix after
  loops 809/817. The Octane base image is ZTS (FrankenPHP), so `php -v`
  reports ZTS where the FPM image is NTS.
- **Cleanup:** app delete **204** removed env/DB CRs, pods, secrets; DB
  `loop819_php85_octane` dropped; Zot `loop819-php85-octane` manifest deleted
  (`202`) and directory removed (catalog `[siren, stratus/php, stratus/rust]`);
  node `manual-365` tag and digest image removed; git daemon stopped and temp
  repo/logs removed; control plane restored/restarted on the 8.6 FPM override.
  Final: 6 default pods, 0 Jobs, apps `[siren]`, API health **200**, staging
  HTTP/HTTPS **200**, disk **~3.4 GiB free** on `/` (node overlay **~3.1
  GiB**).
- **Next candidate:** live-verify the PHP doctor repository-fact checks for a
  missing `laravel/reverb` package via the local GitHub stub (left unit-tested
  only in loop 797), closing the last doctor rule without live evidence.

## PHP doctor repository-fact live proof — missing laravel/reverb (loop 820)

Live verification only; no source changes. Closes the loop-797 unit-tested
`laravel/reverb` package rule.

- Temporarily restarted the dev control plane with
  `STRATUS_GITHUB_API_URL=http://127.0.0.1:9099` backed by a local GitHub API
  stub (`GET /user` -> `octocat`; repo root listings and raw `composer.json`
  for `acme/reverbless` without `laravel/reverb` and `acme/reverbful` with
  `laravel/reverb: ^1.0`).
- Connected the organization token via `PUT /api/organizations/local/github`
  (`{"connected":true,"login":"octocat"}`), created throwaway `php-laravel`
  apps `loop820-reverbless` and `loop820-reverbful`, and created envs
  `loop820-reverbless-main` / `loop820-reverbful-main` with prebuilt
  `nginx:1.27-alpine`, `APP_KEY` in the environment Secret, `APP_ENV=production`,
  `APP_DEBUG=false`, `FILESYSTEM_DISK=s3`, and
  `deploy_command=php artisan migrate --force`.
- Attached managed Reverb to both envs with unique hosts via
  `POST /api/environments/{env}/reverb` (each returned 200 and created its
  Reverb CR); the stub log recorded
  `GET /repos/acme/{reverbless,reverbful}/contents/` and
  `GET /repos/acme/{reverbless,reverbful}/contents/composer.json`.
- Live results:
  - `GET /api/environments/loop820-reverbless-main/doctor` -> `status:
    warnings`, `blockers: 0`, `warnings: 2`, `info: 3`, including
    `reverb_package_missing`: "Managed Reverb is attached but composer.json
    does not require laravel/reverb; the app cannot broadcast over Reverb."
    (plus `secret_in_spec` for the injected Reverb variables).
  - `GET /api/environments/loop820-reverbful-main/doctor` -> `status:
    warnings`, `blockers: 0`, `warnings: 1`, `info: 3`; no
    `reverb_package_missing`.
  - CLI `stratus doctor loop820-reverbless-main` printed the warning and
    `loop820-reverbful-main` did not; MCP stdio `environment_doctor` for
    `loop820-reverbless-main` returned the same `reverb_package_missing` check.
- **Cleanup:** both apps deleted **204** (no loop820 Environment/Reverb/
  Deployment/pod/Secret objects left), GitHub disconnected
  (`connected:false`, `api_url` back to `https://api.github.com`), stub stopped
  and temp files removed, control plane restored to the normal 8.6 FPM launcher
  and restarted detached. Final: 6 default pods, 0 Jobs, apps `[siren]`, API
  health **200** (auth 401/200), staging HTTP/HTTPS **200**, disk **~3.2 GiB
  free** on `/`.
- Tests unchanged: control plane **371**, domain **64**, client **5**.

## PHP fixture custom domain with local-CA TLS and HTTPS routing (loop 821)

Live verification on kind plus two custom-domain TLS cleanup fixes surfaced by
the probe.

- Served the committed `stock-laravel` fixture from a local git daemon
  (`git://host.docker.internal:9418/stock-laravel.git`, temp commit
  `afdcc21b80d9ccb958bd7f6f58787df8f71561f9`), attached external Postgres
  `loop821_php_domain` on `stratus-postgres:5432`, and created throwaway app
  `loop821-php-domain` (`php-laravel`) with env `loop821-php-domain-main`
  (`loop821-php-domain.siren.local`, 512Mi, `FIXTURE_RELEASE=php-domain-821`,
  `APP_KEY` secret). Attached custom domain `loop821.php.test` before the
  deploy (`POST /environments/{env}/domains` staged `pending.hosts`); the
  first deployment applied the CR hosts
  (`["loop821-php-domain.siren.local","loop821.php.test"]`) and cleared the
  pending host edit.
- Deployment **366** succeeded (`host.docker.internal:5050/loop821-php-domain:manual-366`).
  HTTP `Host: loop821.php.test` `/up` **200** and `/fixture` reported
  `laravel=13.48.0`, `php=8.6.0`, `release=php-domain-821`,
  `db_ok=true`, `migrations=4`, `config_cached=true`, `storage_writable=true`.
- `POST /domains/loop821.php.test/certificate` issued via cert-manager
  ClusterIssuer `stratus-ca` in 2.2s: certificate CR
  `stratus-cert-loop821-php-test` Ready, target secret
  `stratus-cert-loop821.php.test`, gateway leaf keys written to
  `stratus-gateway-certificates`, gateway rolled; response issuer
  `cert-manager:stratus-ca`, expiry `2027-03-17T19:18:32Z`. Live TLS
  handshake showed leaf SAN `DNS:loop821.php.test`, issuer
  `CN=Stratus Local CA`, `Verify return code: 0 (ok)`; `curl --cacert ca.crt`
  HTTPS `/up` **200** and `/fixture` healthy; without `--cacert` curl failed
  (exit 60). `GET /api/routes` and CLI `stratus routes` showed
  `loop821.php.test` `tls.state: ok`, issuer `stratus-ca`, 89 days remaining;
  `GET /domains/loop821.php.test/certificate` returned 200. Default-host
  `loop821-php-domain.siren.local` showed `tls.state: missing` as expected.
- **Cleanup fix 1 (`services/certificates.rs`):** deleting a domain removed
  the cert-manager Certificate and gateway secret keys but left the
  cert-manager target Secret (`stratus-cert-<hostname>`, including the leaf
  key) behind. `certificates::remove` now deletes that Secret too.
- **Cleanup fix 2 (`services/applications.rs`):** deleting an application
  directly (without deleting its custom domains first) removed the
  Environment CR but orphaned domain Certificate CRs, target Secrets, and
  gateway leaf keys. `delete_cascade` now calls `certificates::remove` for
  each environment's `Domain` rows before deleting the environment.
- Live proof after rebuilding/restarting the control plane detached (watchdog
  on the SSD release target): throwaway `loop821-cert-cleanup` with
  `loop821-cleanup.php.test` issued a cert (CR Ready, target Secret present,
  gateway keys present), then `DELETE /domains/loop821-cleanup.php.test`
  **204** left 0 Certificate CR, 0 target Secret, and no gateway keys;
  throwaway `loop821-cascade` with `loop821-cascade.php.test` issued a cert,
  then `DELETE /applications/loop821-cascade` **204** (no domain delete)
  removed the Environment/Deployment/pod/Secret, Certificate CR, target
  Secret, and gateway keys.
- Tests: control plane **372** (+1 for cert-manager certificate/target-secret
  naming; certificates module 5/5 pass), domain 64, client 5. `cargo fmt
  --check` clean for the control-plane manifest.
- **Cleanup:** apps deleted **204** (no loop821 objects left), DB
  `loop821_php_domain` dropped, Zot manifest `202` and repo directory removed
  (catalog `[siren, stratus/php, stratus/rust]`), node image `manual-366`
  removed, git daemon stopped, temp repo/files removed, gateway port-forwards
  restarted after the final rollout. Final: 6 default pods, 0 Jobs, apps
  `[siren]`, 4 certificates, gateway certificate secret at baseline keys, API
  health **200** (no-auth **401**), staging HTTP/HTTPS **200**, disk **~2.5 GiB
  free** on `/`.
- **Next candidate:** live-verify environment `forceHttps` redirect on a
  custom domain through the gateway (HTTP 301/308 to HTTPS, HTTPS 200 with
  the local-CA certificate).

## PHP fixture `forceHttps` redirect on a custom domain (loop 822)

Live verification on kind of per-environment HTTPS redirection through the
gateway for a custom domain with local-CA TLS (no source changes).

- Served the committed `stock-laravel` fixture from a local git daemon
  (`git://host.docker.internal:9418/stock-laravel.git`, temp commit
  `d66d46d05da4e78920f89db1c4a82a7603b94b17`), attached external Postgres
  `loop822_php_https` on `stratus-postgres:5432` (resource
  `loop822-https-db`), and created throwaway app `loop822-https`
  (`php-laravel`) with env `loop822-https-main`
  (`loop822-https.siren.local`, 512Mi, `FIXTURE_RELEASE=force-https-822`,
  `APP_KEY` secret). Added custom domain `loop822.php.test` before the deploy
  (staged `pending.hosts`); deployment **367** succeeded
  (`host.docker.internal:5050/loop822-https:manual-367`, digest
  `sha256:d98628ea02b6556b36b83a875486d556d0ac7196eec231f9f79916b9a6339769`),
  applied CR hosts `["loop822-https.siren.local","loop822.php.test"]`, and
  `/fixture` reported `laravel=13.48.0`, `php=8.6.0`,
  `release=force-https-822`, `db_ok=true`, `migrations=4`,
  `config_cached=true`, `storage_writable=true`, `horizon=true`.
- `POST /api/domains/loop822.php.test/certificate` returned **200**
  (`issuer: cert-manager:stratus-ca`, expiry `2027-03-17T19:43:43Z`);
  Certificate CR `stratus-cert-loop822-php-test` Ready, target Secret
  `stratus-cert-loop822.php.test` present, gateway secret keys
  `loop822.php.test.{crt,key,expires,issuer}` written, and the gateway rolled
  (`loaded per-domain TLS certificates certificates=4`). Live handshake SAN
  `DNS:loop822.php.test`, issuer `CN=Stratus Local CA`, CA verification OK
  with `--cacert`; baseline HTTP `Host: loop822.php.test` `/up` **200** and
  HTTPS `/up` **200** + `/fixture` healthy.
- `PATCH /api/environments/loop822-https-main {"force_https":true}` **200**
  set CR `spec.forceHttps=true`. After the gateway route refresh:
  - plain HTTP `Host: loop822.php.test` `/up?probe=1` returned **308** with
    `Location: https://loop822.php.test/up?probe=1`; `/fixture` returned
    **308** with `Location: https://loop822.php.test/fixture`;
  - HTTP with `X-Forwarded-Proto: https` returned **200**;
  - HTTPS with the local CA returned **200** and `/fixture` kept the same
    `force-https-822`/`db_ok`/migrations 4 payload; `curl -sL` followed one
    redirect to final **200** `https://loop822.php.test/up?probe=1`.
- `PATCH /api/environments/loop822-https-main {"force_https":false}` **200**
  set CR `spec.forceHttps=false`; HTTP `/up` and HTTPS `/up` returned **200**
  again after the route refresh.
- **Cleanup:** app deleted **204** (no loop822 CRs, Deployments, pods,
  Secrets, Certificate CRs, target Secret, or gateway keys left), DB
  `loop822_php_https` dropped, Zot manifest `202` and registry directory
  removed (catalog `[siren, stratus/php, stratus/rust]`), node image
  `manual-367` removed, git daemon stopped, temp repo/files removed, gateway
  port-forwards restarted after the final rollout. Final: 6 default pods, 0
  Jobs, apps `[siren]`, 4 certificates, gateway certificate secret at
  baseline keys, API health **200** (no-auth **401**), staging HTTP/HTTPS
  **200**, disk **~2.5 GiB free** on `/`.
- No Rust source changes: tests unchanged (control plane **372**, domain
  **64**, client **5**).
- **Next candidate:** live-verify and fix the `www.`→apex plus `forceHttps`
  redirect interaction on a custom domain so plain HTTP `www.<host>` goes
  straight to `https://<apex>` instead of chaining HTTP redirects.

## Custom-domain `www.`→apex plus `forceHttps` single-hop redirect (loop 823)

Fixed and live-verified the interaction between the gateway `www.`→apex
canonical redirect and per-environment `forceHttps`.

- **Source:** `services/gateway/src/main.rs::www_redirect` now takes the
  gateway-wide `force_https` flag and checks the apex route's `force_https`.
  Plain HTTP to `www.<apex>` gets one **308** straight to
  `https://<apex><path>` when either forces HTTPS (port is preserved when the
  Host header carries one). New unit test
  `www_redirect_promotes_http_straight_to_https_when_apex_forces_https`;
  gateway tests **49** (33 lib + 16 bin) pass.
- **Build/rollout:** compiled the Linux `stratus-gateway` release inside Docker
  from Zot `127.0.0.1:5050/stratus/rust:1.100-bookworm` (offline cargo registry
  bind mount, target on the SSD, 1m45s), layered the binary onto the existing
  `gateway:linux` image, imported into kind, rolled the deployment
  (`gateway:linux` image manifest `sha256:32e3de03e9453a005d12c0498b8f30bea653326455d67353bd5eea0e2b6153d5`),
  and restarted the 18084/18443 port-forwards detached. (Container host disk
  was tight during the first build attempt: a failed in-cluster build left
  disk pressure until host Docker images and dangling kind images were
  pruned.)
- **Fixture:** served the committed `stock-laravel` fixture from a local git
  daemon (`git://host.docker.internal:9418/stock-laravel.git`, commit
  `a64444455f9232a0846f0d4736d06c0cba4b3f6e`), created external Postgres
  `loop823_php_www` on `stratus-postgres:5432` (resource `loop823-www-db`),
  throwaway app `loop823-www` (`php-laravel`) with env `loop823-www-env`
  (`FIXTURE_RELEASE=www-823`, `APP_KEY` secret, 512Mi), and added custom domain
  `loop823.php.test` before deploying. Deployment **369** succeeded
  (`host.docker.internal:5050/loop823-www:manual-369`); CR hosts
  `["loop823-www.siren.local","loop823.php.test"]`. `POST
  /api/domains/loop823.php.test/certificate` returned **200** (`stratus-ca`
  cert-manager, Ready, SAN `DNS:loop823.php.test`), and the gateway rolled and
  loaded the per-domain cert.
- **Baseline (`force_https=false`):** HTTP apex `/up` **200**; HTTPS apex `/up`
  **200** and `/fixture` healthy (`laravel=13.48.0`, `php=8.6.0`,
  `release=www-823`, `db_ok=true`, `migrations=4`, `config_cached=true`);
  plain HTTP `www.loop823.php.test` `/up?probe=1` **308** `Location:
  http://loop823.php.test/up?probe=1`.
- **Forced HTTPS (`PATCH /api/environments/loop823-www-env
  {"force_https":true}`, CR `spec.forceHttps=true`):** HTTP apex `/up?probe=1`
  **308** `https://loop823.php.test/up?probe=1`; HTTP `www.<apex>` `/up?probe=1`
  **308** `Location: https://loop823.php.test/up?probe=1` (no intermediate HTTP
  hop); `/fixture` **308** `https://loop823.php.test/fixture`; HTTP with
  `X-Forwarded-Proto: https` **200**; HTTPS apex `/up` **200** and `/fixture`
  healthy; `curl -sL` from `http://www.loop823.php.test/up?probe=1` ended
  **200** at `https://loop823.php.test/up?probe=1` with `num_redirects=1`.
  Disabling (`force_https=false`) restored HTTP apex **200** and www **308**
  `http://loop823.php.test/up`.
- **Cleanup:** app deleted **204** (no loop823 CRs, Deployments, pods, Secrets,
  Domains, Certificate CRs, target Secret, or gateway keys left), DB
  `loop823_php_www` dropped, Zot manifest `202` and registry directory removed
  (catalog `[siren, stratus/php, stratus/rust]`), node image `manual-369`
  removed, git daemon/temp files removed, gateway certificate secret back to
  its 13 baseline keys, gateway rolled by cert removal and port-forwards
  restarted. Final: 6 default pods, 0 Jobs, apps `[siren]`, 4 certificates,
  API health **200** (no-auth **401**), staging HTTP/HTTPS **200**, disk
  **~3.9 GiB free** on `/` (Docker VM **3.5 GiB**).
- **Next candidate:** cover HTTPS `www.<apex>` custom-domain certificates
  (the secondary from loop 823; the CI-parity check shipped in loop 824).

## Full `make ci` parity after the gateway change (loop 824)

- Ran the full local CI gate with the SSD target and the disk guard skipped
  because host `/` had ~3.9 GiB free:
  `STRATUS_CI_SKIP_DISK_CHECK=1
  STRATUS_CI_TARGET=/Volumes/PortableSSD/stratus-ci-target make ci` ->
  **All CI checks passed** (exit 0, 968 log lines), no source drift and no
  fixes required after loop 823's gateway change.
- Covered: domain **64** (fmt/clippy/test), YAML syntax + `helm template`
  for app/gateway charts, shell syntax checks plus the Python script tests
  (backup control plane, fleet rehearsal 2, capacity plan, secret-scan/release
  artifacts 6, docs-site 5 + 53 pages/54 links, php-image 1); CLI/MCP/gateway
  checks + fmt clean and gateway **49** tests (33 lib + 16 bin); generated
  Rust client **5** tests + `generate-rust.py` produced no diff; Terraform
  provider `gofmt`/`go vet`/unit tests + release packaging; CycloneDX SBOM
  check and secret scan; secrets **10** (fmt/clippy/test); control plane
  clippy/fmt clean + **372** lib tests; operator clippy/fmt clean + **36**
  tests.
- No code changes, so no control-plane/operator/gateway rebuild or service
  restart was needed. Live check after CI: kind `stratus` 6 default pods,
  0 Jobs, apps `[siren]`, 4 certificates (all Ready), Zot catalog
  `[siren, stratus/php, stratus/rust]`, API health **401** without token /
  **200** with token, staging HTTP **200** (`Host: staging.siren.local`) and
  HTTPS **200** with local CA, disk **~3.9 GiB free** on `/`.
- **Next candidate:** cover HTTPS `www.<apex>` custom-domain certificates.

## HTTPS `www.<apex>` custom-domain certificates (loop 825)

Covered HTTPS for the canonical `www.<apex>` alias of a custom domain: the
issued certificate now carries the `www.<apex>` SAN and the gateway serves the
apex certificate for a `www.<apex>` SNI before falling back to its default.

- **Source:** `apps/control-plane/src/services/certificates.rs::dns_names`
  adds `www.<apex>` for apex hostnames (not `www.*`, single-label, or IP
  literals) to both the local-CA and cert-manager issuance paths; unit test
  `apex_domains_also_cover_the_www_alias`. `services/gateway/src/tls.rs`
  resolves SNI exact → wildcard → `www.<apex>` apex certificate before the
  default certificate; unit test `resolves_exact_wildcard_and_www_apex_certificates`.
  Tests control plane **373** (+1), gateway **50** (33 lib + 17 bin).
- **Build/rollout:** control plane release rebuilt on the SSD warm target with
  the watchdog (78.8s), copied to `/tmp` and restarted detached with
  `/tmp/start-cp-keyfile.sh`. Gateway Linux binary compiled inside Docker from
  the Zot `stratus/rust:1.100-bookworm` builder (offline cargo registry mount,
  1m44s, target on the SSD); the current `gateway:linux` image was exported
  from kind to host Docker as the base, the new binary layered on
  (`sha256:808c8479…`), imported into kind (manifest
  `sha256:d35d32926f2766dc6601a46482504498751466385db986027b8f3e94ea144cfc`),
  the deployment rolled, and the 18084/18443 port-forwards restarted detached.
- **Live:** throwaway `laravel-rust` app `loop825-www` / env
  `loop825-www-main` deployed prebuilt `host.docker.internal:5050/siren:manual-250`
  as deployment **370** (succeeded); custom domain `loop825.php.test` added
  before deploy, applied CR hosts `["loop825-www.siren.local","loop825.php.test"]`.
  `POST /api/domains/loop825.php.test/certificate` returned **200**
  (`cert-manager:stratus-ca`); Certificate CR `spec.dnsNames`
  `["loop825.php.test","www.loop825.php.test"]` Ready, target Secret SAN
  `DNS:loop825.php.test, DNS:www.loop825.php.test`. `openssl s_client` with
  SNI `www.loop825.php.test` and the local CA verified the same SAN. HTTPS
  apex `/up` **200**; HTTPS `www.loop825.php.test` `/up?probe=1` **308**
  `Location: https://loop825.php.test:18443/up?probe=1` with
  `ssl_verify_result=0`, and `curl -L` ended **200** at the apex with
  `num_redirects=1`. Plain HTTP apex `/up` **200**, HTTP www **308**
  `http://loop825.php.test/up?probe=1`. Staging HTTP/HTTPS stayed **200**.
- **Cleanup:** app deleted **204**; no loop825 Environment/Deployment/pod/
  Secret/Domain/Certificate CR/target Secret remained; gateway certificate
  secret back to its 13 baseline keys and the final gateway pod loaded **3**
  per-domain certs; host Docker gateway/rust-builder images and temp files
  removed; port-forwards restarted detached. Final: 6 default pods, 0 Jobs,
  apps `[siren]`, 4 certificates, API health **401** (no token) / **200**
  (token), staging HTTP/HTTPS **200**, disk **~3.7 GiB free** on `/`
  (Docker VM **3.4 GiB**), Zot catalog `[siren, stratus/php, stratus/rust]`.
- **Next candidate:** none known unblocked; the remaining work is
  blocked/decision-bound (registry/publishing decision, fresh-host acceptance,
  keyless cosign, multi-node HA, Actions billing, DNS-01 credentials).

## Public repo, GitHub Actions, and GHCR image publishing (loop 826)

Made the repository public under Apache-2.0 and resolved the registry
decision in favor of GHCR:

- **Repository public:** `gh repo view flakolefluk/stratus` reports
  `visibility: PUBLIC`, `isPrivate: false`, Apache-2.0. GitHub Actions now
  runs on the free public tier.
- **Namespace decision:** ADR-0008 amended and `docs/33` open decision closed:
  official images publish to `ghcr.io/flakolefluk/stratus/*`; operators can
  still override `*.repository` for mirrors. Runtime specs, domain/control-plane
  build defaults, chart defaults/README/Chart metadata, k3s installer
  (including always passing `STRATUS_IMAGE_TAG`), chart publish/sign scripts,
  base-image/PHP fixtures, tests, and active docs were updated to the new
  namespace. `scripts/chart-publish.sh` / `chart-sign.sh` default to
  `ghcr.io/flakolefluk/stratus/charts`.
- **Images workflow:** `.github/workflows/images.yml` now logs in with
  `GITHUB_TOKEN` (`packages: write`), builds `linux/amd64,linux/arm64`, and
  pushes `control-plane`, `operator`, `gateway`, and `wake-proxy` tagged with
  the chart version, `main`, and `sha-<short>`, plus
  `rust:1.100-bookworm` and the four
  `php:{8.5,8.6}-{fpm,octane}-bookworm` base images, with SBOM and
  secret-scan artifacts. Duplicate PHP SBOM artifact names were fixed to use
  the matrix tag.
- **Dockerfile fixes from the first real runs:** `apps/control-plane/Dockerfile`
  copies `crates/secrets` and `packages/api/openapi.yaml` (the embedded OpenAPI
  document); `services/operator/Dockerfile` copies `crates/secrets`;
  `services/gateway/Dockerfile` drops shared cargo cache mounts that raced
  between platforms; `services/wake-proxy/Dockerfile` builds a static musl
  binary in an Alpine multi-stage builder from the repo root (instead of
  copying a prebuilt binary into `FROM scratch`).
- **Only changed images rebuild:** a `changes` job diffs `before..head`
  (ignoring markdown) and selects affected images (`control-plane`: app +
  `crates/domain` + `crates/secrets` + `packages/api/openapi.yaml` + Cargo
  files; `operator`: service + `crates/domain` + `crates/secrets` + Cargo
  files; `gateway`: service + `crates/domain` + Cargo files; `wake-proxy`:
  service; `rust-base`: `deploy/images/rust/Dockerfile`; `php-base`: only the
  FPM or Octane matrix entries whose Dockerfile/config/entrypoint inputs
  changed). `workflow_dispatch` force-builds everything; markdown-only changes
  do not trigger Images. Verified with a workflow-only push: `Images` run
  **50217802546** passed in **8s** with all build jobs skipped; local
  change-selection checks selected only `control-plane` for `5a0a7a2..9346012`
  and all four first-party images for `1eaf685..5a0a7a2`.
- **CI and publishing verification:** local `make ci` passed end to end
  (domain 64, control-plane 373, operator 36, gateway 50, client 5, secrets 10,
  provider, SBOM/secret scan, docs site, shell/YAML, chart). GitHub Actions
  `CI` runs **50216156111** on `9346012` (5m16s) and **50217802539** on
  `7c5e25b` (7m22s) passed all jobs. `Images` run **50216156320** on
  `9346012` passed all 9 jobs and published multi-arch OCI indexes for
  `ghcr.io/flakolefluk/stratus/{control-plane,operator,gateway,wake-proxy}`
  (tags `0.1.0`, `main`, `sha-9346012`; wake-proxy also `sha-5a0a7a2`),
  `rust:1.100-bookworm`, and
  `php:{8.5-fpm,8.6-fpm,8.5-octane,8.6-octane}-bookworm`. Anonymous GHCR
  pull tokens listed the tags for all six repositories, confirming public
  visibility.
- **Next candidate:** keyless cosign signing/verification in the Images
  workflow plus chart OCI publishing to `ghcr.io/flakolefluk/stratus/charts`
  (GitHub OIDC is now available), and an install rehearsal from the published
  GHCR image defaults with pinned digests. Remaining host/HA/DNS-01 blockers
  stay decision-bound.

## Keyless cosign signing and chart OCI publishing (loop 827)

Enabled keyless supply-chain signing and automated chart publishing from the
public repository:

- **Images workflow:** `.github/workflows/images.yml` now requests
  `id-token: write`, installs `sigstore/cosign-installer@v3` (cosign v2.4.3) in
  all four publishing jobs, records each buildx manifest digest via
  `--metadata-file`, and signs/verifies it keyless by digest
  (`scripts/cosign-release.sh`) against the exact workflow identity
  `https://github.com/flakolefluk/stratus/.github/workflows/images.yml@refs/heads/main`
  and issuer `https://token.actions.githubusercontent.com`. The changes job
  exposes `chart` and the workflow paths include `deploy/helm/**` and the
  chart/release scripts.
- **Chart OCI publishing:** new `chart` job logs in with `GITHUB_TOKEN`, runs
  `scripts/chart-publish.sh` (which now captures `helm push`'s digest into
  `dist/chart-digest.txt`), signs and verifies
  `ghcr.io/flakolefluk/stratus/charts/stratus@<digest>` keyless, and uploads
  the chart, docs site, SBOM, secret scan, manifest, checksums, release bundle,
  and digest as the `release-chart` artifact.
- **Scripts:** `scripts/cosign-release.sh` signs/verifies any published image or
  chart with keyless mode by default and optional local key mode
  (`STRATUS_COSIGN_KEY`); `scripts/chart-sign.sh` gained
  `STRATUS_COSIGN_KEYLESS=1` and fixed cosign v2.4 flags (`--insecure-ignore-tlog=true`
  for offline key verification instead of the removed `--use-signing-config`).
- **Tests:** `scripts/test-release-publishing.py` checks workflow wiring, path
  triggers, chart digest capture, and exercises keyless/key/local-registry
  argument shapes with stub binaries; wired into `ci-local.sh` and `ci.yml`.
- **Local verification:** `python3 scripts/test-release-publishing.py` passed;
  `actionlint` on both workflows passed; `scripts/chart-publish.sh` pushed
  chart `0.1.0` to local Zot (`127.0.0.1:5050/stratus`), wrote digest
  `sha256:d045ca33…`, and read it back; real cosign v2.4.3 signed and verified
  `127.0.0.1:5050/stratus/stratus@sha256:d045ca33…` through both
  `scripts/cosign-release.sh` and `scripts/chart-sign.sh`. Local Zot chart and
  signature manifests were deleted (catalog back to
  `[siren, stratus/php, stratus/rust]`), temp keys removed.
- **Live GitHub Actions:** the first push's chart job published the chart but
  keyless signature upload failed because cosign lacked GHCR Docker auth; the
  chart job now runs `docker/login-action@v3` before Helm login (commit
  `9fa66d7`). `workflow_dispatch` run **50289338178** published and keyless
  signed the chart (`Chart OCI publish (keyless signed)` success) and Rust base
  image (`rust-base` success); local cosign v2.4.3 verified both
  `ghcr.io/flakolefluk/stratus/charts/stratus:0.1.0` and
  `ghcr.io/flakolefluk/stratus/rust:1.100-bookworm` keyless through
  `scripts/cosign-release.sh verify` with the workflow identity regexp and
  GitHub OIDC issuer. `CI` run **50289264798** on `9fa66d7` passed. The
  remaining eight multi-arch image jobs in run 50289338178 were still in their
  build/push step when this loop closed (same workflow jobs and signing steps;
  check the run for completion).
- **Live stack checks:** `/up` **200**, API with token **200** (no token
  **401**), staging HTTP/HTTPS **200**, 6 default pods, 0 Jobs, apps `[siren]`,
  staging deployment `host.docker.internal:5050/siren:manual-250`, disk
  **~3.2 GiB free** on `/`; port-forwards restarted detached.

## GitHub Actions Node 24 upgrade (loop 827 follow-up)

Removed the GitHub Actions Node.js 20 deprecation annotations by upgrading
every workflow action to a release whose `action.yml` declares `node24`:

- `actions/checkout@v4` -> `@v7` (13 uses)
- `actions/upload-artifact@v4` -> `@v7` (6 uses)
- `actions/setup-go@v5` -> `@v7` (2 uses)
- `azure/setup-helm@v4` -> `@v5` (2 uses)
- `docker/setup-qemu-action@v3` -> `@v4` (3 uses)
- `docker/setup-buildx-action@v3` -> `@v4` (3 uses)
- `docker/login-action@v3` -> `@v4` (4 uses)
- `sigstore/cosign-installer@v3` -> `@v4.1.4` (4 uses; latest release, no `v4`
  major tag; composite action)
- `dtolnay/rust-toolchain@1.100` unchanged (composite action, no Node runtime).

Updated `scripts/test-release-publishing.py` workflow snapshot assertions to
the new action versions. Verified latest release tags via GitHub API and
`runs.using` in each action's `action.yml`; `actionlint` passes; local
`scripts/test-release-publishing.py` and `scripts/test-php-image.py` pass.
Audit of active build/runtime versions: Rust 1.100, PHP 8.5/8.6 (8.4/8.3
legacy tags not published), Node 22/24, Debian bookworm; no other deprecated
runtime versions found in the active workflow/base-image paths.

## Published GHCR install rehearsal (loop 828)

Rehearsed installing the published GHCR release on kind and added a repeatable
rehearsal script:

- **Script:** `scripts/rehearse-ghcr-install.sh` (`make ghcr-rehearsal`) resolves
  the published chart and four first-party image manifest digests from GHCR
  (overrides via `STRATUS_IMAGE_DIGEST`, `STRATUS_OPERATOR_IMAGE_DIGEST`,
  `STRATUS_GATEWAY_IMAGE_DIGEST`, `STRATUS_WAKE_PROXY_IMAGE_DIGEST`), verifies
  the chart keyless with cosign (and each image digest when
  `STRATUS_REHEARSAL_VERIFY_IMAGES=1`, the default), installs the signed OCI
  chart pinned by digest (`oci://ghcr.io/flakolefluk/stratus/charts/stratus@sha256:...`)
  with all four images pinned by digest into a throwaway namespace, verifies
  every running pod image is `@sha256:`, smoke-runs the published operator and
  wake-proxy images, checks console `/up`, `/api/health`, and the gateway, then
  removes the release, namespace, and database. The operator Deployment stays
  disabled in a co-located cluster to avoid a second cluster-wide operator.
- **Tests:** `scripts/test-ghcr-rehearsal.py` stubs kubectl/helm/docker/curl/
  cosign and covers digest resolution/overrides, raw-digest validation,
  keyless verification calls, digest-pinned Helm flags, smoke pods, cleanup,
  and the skip-image-verification warning; wired into `ci-local.sh` and
  `ci.yml`.
- **Live verification:** `STRATUS_COSIGN=/tmp/cosign
  STRATUS_REHEARSAL_VERIFY_IMAGES=0 ./scripts/rehearse-ghcr-install.sh`
  verified the signed chart `sha256:3877117f9eea4bab9758267bffda8f3f4a94d2d8a0eb3d3d5237f1bade562a76`
  keyless and installed it in namespace `ghcr-probe` with digests
  control-plane `sha256:91a44ccc76d8f89ab8f09c001f95b53788530aab16211446e34258bd1009bd71`,
  operator `sha256:c0bedb2d9a09024f8fb4a0a4de76cacdc6180e652b1697bbf6ab7bd8ec553e7d`,
  gateway `sha256:eeaaf343b5130f23c250e940aa063175e961b8a049c624de1d32dd3b7ab6953e`,
  wake-proxy `sha256:d11cecac45c2a32dcdea7c6799710b80087b28425c0c48332a3a25ccdb4e07f5`,
  external Postgres `stratus_ghcr` + dev Valkey. All pods ran digest-pinned
  images; the published operator and wake-proxy pods logged their start lines;
  console `/up` and `/api/health` returned **200**
  (`{"status":"ok","database":true,"organizations":0,"version":"0.1.0"}`), and
  the gateway answered **404** for an unknown host. Cleanup removed the
  release, namespace, database, and the four pulled GHCR images from the kind
  node. Local cosign keyless also verified `rust:1.100-bookworm`
  (`sha256:3e08dbcf7dd2e9d97c7add2a64effca791ce312a326a35e682816817dbb49ec9`),
  `wake-proxy:0.1.0` (`sha256:d11cecac...`), and `php:8.5-fpm-bookworm`
  (`sha256:153bc44b18c0012b00d44dc2d070093391961470aee18ea718ee53f4eb87343c`).
  `Images` run **50289338178** was still building the multi-arch gateway,
  operator, and control-plane jobs, so their previous `0.1.0` digests remain
  unsigned until that run completes and re-tags `0.1.0`.
- **Note:** the chart derives trusted hosts from `APP_URL`, which defaults to
  `https://<ingress.host>` even when `ingress.enabled=false`; the rehearsal
  sets `ingress.host=console.<domain>` so requests are not rejected with 400.
- **Live stack:** 6 default pods, 0 Jobs, apps `[siren]`, staging deployment
  250, `/api/health` **401/200**, staging HTTP/HTTPS **200**, disk **~2.9 GiB
  free** on `/` and **~2.7 GiB** in the kind node.

## SBOM attestations for published images and charts (loop 829)

Extended keyless supply-chain signing with CycloneDX SBOM attestations:

- **Script:** `scripts/cosign-release.sh` now accepts
  `attest-sbom <registry/name@sha256:digest> <sbom.cdx.json>` and
  `verify-sbom <registry/name@sha256:digest>` alongside `sign`/`verify`.
  Keyless attestations use GitHub Actions OIDC → Fulcio/Rekor and the same
  pinning identity regexp/issuer; `STRATUS_COSIGN_KEY` keeps local-key
  attestation offline with `--tlog-upload=false`. Verification requires a
  cosign attestation of type `cyclonedx` and decodes the in-toto statement to
  reject outputs whose predicate is not a CycloneDX SBOM.
- **Workflow:** every `Images` publishing job (multi-arch first-party images,
  Rust base, PHP base images, and the OCI chart) now runs `attest-sbom` with
  its per-job `dist/sbom.cdx.json` immediately after `sign`/`verify` and
  verifies it with `verify-sbom`.
- **Tests:** `scripts/test-release-publishing.py` asserts the four attest and
  verify steps, covers keyless and local-key argument shapes for both new
  actions, validates the usage error for a missing predicate, and feeds a
  non-CycloneDX attestation through a stub to prove `verify-sbom` fails.
  `bash -n scripts/cosign-release.sh`, `py_compile`, and all three offline
  script tests (`test-release-publishing.py`, `test-ghcr-rehearsal.py`,
  `test-php-image.py`) passed.
- **Live verification on local Zot (`127.0.0.1:5050`):** pushed throwaway
  `probe-attest` OCI image and `probe-chart/stratus:0.1.0` Helm chart, generated
  the repository SBOM with `scripts/sbom.py --check --output` (789 components:
  698 from 10 `Cargo.lock` files, 91 Go modules), and with a throwaway local
  cosign key pair ran `attest-sbom` + `verify-sbom` on both references. Both
  verified; decoding the verified predicate reported
  `predicateType: https://cyclonedx.org/bom`, `bomFormat: CycloneDX`,
  `specVersion: 1.5`, `components: 789`. Negative checks: a different public
  key failed verification (`rc=1`, `no matching attestations`), and an image
  without an attestation (`stratus/rust@sha256:35acc30a…`) failed
  (`rc=1`, `no matching attestations`). Keyless verification of the published
  GHCR chart `sha256:3877117f9eea4bab9758267bffda8f3f4a94d2d8a0eb3d3d5237f1bade562a76`
  still passed with `/tmp/cosign` after the script change.
- **Cleanup:** deleted the four Zot probe manifests (`202`), removed the
  `probe-attest` / `probe-chart` SSD directories and temp key/SBOM files;
  catalog restored to `[siren, stratus/php, stratus/rust]`. No kind stack
  services were restarted or rebuilt.

## Published GHCR SBOM attestation and signed image verification (loop 830)

Verified the loop-829 keyless attestation and loop-827 keyless signing against
the **published** GHCR artifacts (no source changes):

- **Milestone push:** pushed the loop-828/829 commits (`88130e4..ef908e9`) to
  `main`; `CI` run **50296267864** completed success and `Images` run
  **50296267692** completed success (chart job only, since only
  `scripts/cosign-release.sh` and workflow/test scripts changed).
- **Published chart SBOM attestation:** `scripts/chart-publish.sh` republished
  chart `0.1.0` as `ghcr.io/flakolefluk/stratus/charts/stratus@sha256:9d661011cf6385fa6e1bfc6441cc264a51968b1e1c136e1fa2b6b76932faa48c`
  and the `Images` chart job ran `attest-sbom` + `verify-sbom` keyless.
  `STRATUS_COSIGN=/tmp/cosign bash scripts/cosign-release.sh verify-sbom
  ghcr.io/flakolefluk/stratus/charts/stratus@sha256:9d661011…` exited 0 and
  decoded a CycloneDX 1.5 predicate with 789 components (verified Fulcio
  certificate identity
  `https://github.com/flakolefluk/stratus/.github/workflows/images.yml@refs/heads/main`,
  issuer `https://token.actions.githubusercontent.com`, workflow SHA
  `ef908e93269c570499e677ccc0fa9ed241d2a0e9`); `verify` on the same digest
  also verified keyless.
- **Published first-party image signatures (`Images` run 50289338178):**
  gateway finished at 12:35Z and joined operator and wake-proxy as signed
  `0.1.0` digests, all verified keyless with `/tmp/cosign` through
  `scripts/cosign-release.sh verify`:
  - operator `sha256:339749062ea4bb374ab172c46302bf402526a028bca6189715cb37a517d3ea72`
  - gateway `sha256:0260e33da84fc82634f250d98338640e5c564c9c02c6c798fd89ce47a8d30246`
  - wake-proxy `sha256:d11cecac45c2a32dcdea7c6799710b80087b28425c0c48332a3a25ccdb4e07f5`
  The control-plane multi-arch job was still building after 52 minutes
  (loop-826's cold control-plane multi-arch job took 2h45m), so `0.1.0` still
  resolves to the pre-signing control-plane digest `sha256:91a44ccc…` and the
  full digest-pinned install rehearsal with default image verification cannot
  run until that job finishes. Negative check: `verify-sbom` for
  `gateway@sha256:0260e33d…` and `wake-proxy@sha256:d11cecac…` reported
  `no matching attestations` (the multi-arch jobs in run 50289338178 were
  dispatched before the loop-829 attestation workflow change; the next push
  that builds images will attest them).
- **Offline checks:** `python3 scripts/test-release-publishing.py`,
  `scripts/test-ghcr-rehearsal.py`, and `scripts/test-php-image.py` pass.
- **Live stack:** 6 default pods, 0 Jobs, apps `[siren]`, Zot catalog
  `[siren, stratus/php, stratus/rust]`, `/api/health` **401/200**, staging
  HTTP/HTTPS **200**, disk **~2.9 GiB free** on `/` and **~2.7 GiB** in the
  kind node. No service rebuild or restart.

## Pre-release sha tags and unique dev chart versions (loop 831)

Changed main-branch publishing so no release-looking mutable tag is produced
before a release exists:

- First-party runtime images now publish only:
  - `main` (moving development alias)
  - `sha-<full 40-hex commit SHA>` (immutable per commit)
- Removed the chart-version tag (`0.1.0`) from the runtime image build step;
  semantic version tags are reserved for future tagged releases.
- The `chart` job now resolves its packaged version as
  `<Chart.yaml version>-dev.g<full commit SHA>` (for example
  `0.1.0-dev.g<40 hex>`) and passes it via `STRATUS_CHART_VERSION` to
  `scripts/chart-publish.sh`, which honors the override with
  `helm package --version "$VERSION"`. Versioned chart `0.1.0` is reserved for
  a future release tag.
- `scripts/rehearse-ghcr-install.sh` accepts `STRATUS_CHART_VERSION` and
  `STRATUS_IMAGE_TAG` so the GHCR install rehearsal can run against dev
  chart/image pairs (or digest overrides). `scripts/test-ghcr-rehearsal.py`
  covers custom chart/tag resolution; `scripts/test-release-publishing.py`
  asserts runtime images publish `main` + full-SHA tags (not mutable version
  tags) and the chart uses the SHA-suffixed dev version.
- Verified: `scripts/test-release-publishing.py`, `scripts/test-ghcr-rehearsal.py`,
  and `scripts/test-php-image.py` pass; `helm package --version` produces
  `stratus-0.1.0-dev.gtest.tgz`; `scripts/chart-publish.sh` and
  `scripts/rehearse-ghcr-install.sh` syntax-check clean.
- Legacy GHCR tags created before this change (`0.1.0`, `main`, short `sha-*`,
  and `charts/stratus:0.1.0`) remain in the registry until explicitly deleted;
  they are not release artifacts.

## Publishing and release procedure documentation (loop 832)

- **Docs-only loop.** Added `docs/38-releasing-and-publishing.md` covering
  pre-release GHCR publishing (`main` + immutable `sha-<full SHA>` tags,
  unique `<chart-version>-dev.g<full SHA>` chart prereleases, changed-image
  detection, per-image concurrency, keyless signing/SBOM attestations),
  artifact verification and digest pinning, legacy tag cleanup, the planned
  tag-triggered release workflow (explicitly not implemented and no releases
  yet), manual recovery, and the release checklist.
- Linked the new doc from `README.md` and docs 08/12/18/23/28; updated
  `docs/18-release-notes.md` publishing tags to the pre-release scheme.
- Verified: no source or service changes; live stack unchanged. Next
  candidate: tag-triggered release workflow (`release.yml`, validation,
  assembly, offline tests).

## Tag-triggered release workflow (loop 833)

Implemented the tag-triggered release workflow described in `docs/38`:

- **`.github/workflows/release.yml`** runs on `v*` tags with `contents: write`,
  `packages: write`, and `id-token: write`. Jobs: `validate` checks the tag
  against `deploy/helm/stratus/Chart.yaml`; `images` builds and pushes all
  four runtime images for linux/amd64+arm64 with immutable `X.Y.Z` and
  `sha-<full SHA>` tags (never `main`), signs/verifies each image, and
  attests/verifies its CycloneDX SBOM keyless under the
  `release.yml@refs/tags/vX.Y.Z` identity; `chart` publishes the `X.Y.Z` chart
  with `STRATUS_CHART_VERSION`, docs, SBOM, secret scan, manifest, checksums,
  and bundle, then signs/attests it with the tag identity; `publish` waits for
  all three, downloads the build metadata, verifies all four images, the chart,
  and the five pinned base images (`rust:1.100-bookworm` and
  `php:{8.5,8.6}-{fpm,octane}-bookworm` verified against the main
  `images.yml@refs/heads/main` identity), assembles the digest-pinned manifest
  with `scripts/assemble-release.sh`, uploads the bundle, and creates the
  GitHub Release with `gh release create "$GITHUB_REF_NAME" dist/release/*
  --generate-notes --verify-tag`.
- **Concurrency:** `images.yml` and `release.yml` share ref-independent
  per-image/chart groups (`image-<name>-publish`, `image-rust-base-publish`,
  `image-php-<tag>-publish`, `chart-publish`) so main and tag publishes
  serialize for the same artifact.
- **Scripts:** `scripts/verify-release-tag.py` enforces `vX.Y.Z` and matches
  `Chart.yaml` `version`; `scripts/assemble-release.sh` verifies signatures and
  SBOM attestations for release/base artifacts and calls
  `scripts/release-artifacts.py` with `--tag`, `--commit`, `--chart`, `--image`,
  and `--base-image` to write `release-manifest.json` with pinned digests,
  commit SHA, fresh SBOM/secret scan, `SHA256SUMS`, and the release bundle.
- **Offline verification:** `python3 scripts/test-release-publishing.py` passed
  (workflow wiring, tag accept/mismatch/non-semver, and a stubbed end-to-end
  `assemble-release.sh` run that verified 20 cosign calls: 10 with the release
  identity and 10 with the main identity, and checked the manifest digests);
  `python3 scripts/test-secret-scan.py` passed **7** tests including release
  metadata validation; `python3 scripts/test-ghcr-rehearsal.py`,
  `python3 scripts/test-php-image.py`, `python3 scripts/test-docs-site.py`
  (5 tests), and `python3 scripts/docs-site.py --check` (54 pages, 55 links,
  deterministic) passed; `bash -n` and Ruby YAML parse of both workflows clean.
- **Limits / not run:** no `v*` tag has been pushed and no release exists yet;
  publishing multi-arch release images and the GitHub Release still need the
  first real tagged run. Legacy `0.1.0` tags remain in GHCR until cleaned up.
- **Live stack:** 6 default pods, 0 Jobs, apps `[siren]`, API health **401/200**
  (`{"status":"ok","database":true,"organizations":1,"version":"0.1.0"}`),
  staging HTTP/HTTPS **200**, Zot catalog `[siren, stratus/php, stratus/rust]`,
  disk **~2.9 GiB free** on `/` and **~2.7 GiB** in the kind node. No service
  rebuilds or restarts.

## Local release dry run (loop 834)

Added `make release-dry-run` (`scripts/release-dry-run.sh`) with helper
`scripts/stub-oci-image.py` and offline test `scripts/test-release-dry-run.py`.
The drill exercises the full tagged-release path against a real local registry
without pushing a git tag or creating a GitHub Release:

- **Tag validation:** reads the chart version, derives `vX.Y.Z` (or takes
  `STRATUS_RELEASE_DRY_RUN_TAG`), and runs `scripts/verify-release-tag.py`
  against `deploy/helm/stratus/Chart.yaml`.
- **Local signing key:** generates a throwaway cosign key pair in a temp
  directory; no key material is committed or left behind.
- **Chart:** runs `scripts/chart-publish.sh` with an explicit
  `STRATUS_CHART_VERSION=X.Y.Z` into the throwaway repository
  `$REGISTRY/release-dry-run/charts` (`STRATUS_CHART_OUTPUT` keeps artifacts in
  the temp directory), signs the pushed chart digest, and attests the
  generated CycloneDX SBOM.
- **Stub images:** `scripts/stub-oci-image.py push` uploads minimal OCI
  manifests for the four runtime images and five base images
  (`rust:1.100-bookworm`, `php:{8.5,8.6}-{fpm,octane}-bookworm`) into the
  throwaway repository, writes `build-<name>.json` metadata with the real
  registry digests, and signs/attests every digest with the local key.
- **Assembly:** runs `scripts/assemble-release.sh` with
  `STRATUS_GHCR_REGISTRY` pointing at the throwaway local repository, local-key
  `STRATUS_COSIGN_KEY` verification, and the captured chart/runtime metadata;
  then validates `release-manifest.json`, tag/commit/refs, every `SHA256SUMS`
  entry, the release bundle contents, clean secret scan, and a non-empty SBOM.
- **Cleanup:** deletes every manifest (including cosign signature and
  attestation artifacts) under the throwaway prefix through the registry API,
  removes the temp directory, and optionally removes the physical Zot
  repository directory when `STRATUS_ZOT_STORAGE` is set.
- **Wiring:** `chart-publish.sh` gained `STRATUS_CHART_OUTPUT`;
  `scripts/test-release-dry-run.py` stubs helm/docker/cosign against an
  in-process fake registry and is wired into `scripts/ci-local.sh` and
  `.github/workflows/ci.yml` (`bash -n` + `py_compile` + test).

Live verification on the local Zot (`127.0.0.1:5050`, `/tmp/cosign`, local
store `/Volumes/PortableSSD/stratus-zot/registry`):
`STRATUS_COSIGN=/tmp/cosign STRATUS_ZOT_STORAGE=/Volumes/PortableSSD/stratus-zot/registry ./scripts/release-dry-run.sh`
passed (exit 0) for tag `v0.1.0` / commit `8fac21d7915d8afdf0c03b4b6be256bc34c4f459`:

- chart `sha256:2400ddeeaa53c41f52284da42bfb1b84b0274a35b8539f1a172fe9faa09e1453`
  pushed, read back, signed, attested, and verified;
- runtime stubs verified: control-plane `sha256:29b737fc…`, operator
  `sha256:151e73b1…`, gateway `sha256:83b0a184…`, wake-proxy
  `sha256:080027f9…`;
- base stubs verified: `php-8.5-fpm` `sha256:d7dfeb43…`, `php-8.5-octane`
  `sha256:5d194b14…`, `php-8.6-fpm` `sha256:cd839ed5…`, `php-8.6-octane`
  `sha256:42bc4b4f…`, `rust` `sha256:e662aa17…`;
- `assemble-release.sh` made 20 local-key verifications (10 signatures + 10
  SBOM attestations), wrote the manifest (789 SBOM components, 737 files
  secret-scanned clean), validated `SHA256SUMS` and the bundle, and cleaned
  the throwaway repository; Zot catalog returned to
  `[siren, stratus/php, stratus/rust]` with no `release-dry-run` directory.
- **Offline test:** `python3 scripts/test-release-dry-run.py` passed (fake
  registry, stubbed helm/docker/cosign; verified 10 sign + 10 attest + 10
  verify + 10 verify-sbom calls, explicit chart version push, 5 base resolves,
  manifest validation, cleanup, and mismatched-tag rejection).
- **Live stack:** unchanged; no service rebuild or restart. Final checks:
  6 default pods, 0 Jobs, apps `[siren]`, API health **401/200**, staging
  HTTP/HTTPS **200**, Zot catalog `[siren, stratus/php, stratus/rust]`, disk
  **~2.9 GiB free** on `/`.

## Full local CI parity (loop 835)

Ran the complete local CI gate against the warm SSD target after the loop 834
release dry run:

```sh
STRATUS_CI_SKIP_DISK_CHECK=1 \
STRATUS_CI_TARGET=/Volumes/PortableSSD/stratus-ci-target \
make ci
```

Result: exit 0, `==> All CI checks passed`. Every step passed in sequence:
domain fmt/clippy/test **64**; YAML syntax and helm templates; shell syntax
plus backup-control-plane tests; Python checks for fleet rehearsal (**2**),
capacity plan (**7**), secret scan/release artifacts (**7**), docs site
(**5**, 54 pages / 55 links / 734695 archive bytes / deterministic), PHP
image matrix, release publishing, GHCR rehearsal, and the new release
dry-run test; CLI/MCP/gateway fmt+check/tests (gateway **50** = 33 lib + 17
bin); generated Rust client fmt/test (**5**) and deterministic regeneration
(no `git diff`); Terraform provider gofmt/vet/tests and release package;
SBOM check and secret scan; secrets **10**; control plane clippy/fmt/tests
**373**; operator clippy/fmt/tests **36**.

- **Live stack:** unchanged; no service rebuild or restart. Final checks:
  6 default pods, 0 Jobs, 0 CronJobs, apps `[siren]`, API health **401/200**
  (`{"status":"ok","database":true,"organizations":1,"version":"0.1.0"}`),
  staging HTTP/HTTPS **200**, Zot catalog `[siren, stratus/php, stratus/rust]`,
  disk **~2.9 GiB free** on `/` (~1.5 TiB free on the SSD).

## Offline release-artifact verifier (loop 836)

Added `scripts/verify-release.py` to validate a downloaded release bundle or
extracted release directory offline (no registry or network access):

- Checks `release-manifest.json` schema/tool/version, tag-to-version match,
  40-hex commit, required runtime images (`control-plane`, `operator`,
  `gateway`, `wake-proxy`), chart (`charts/stratus`), and base images
  (`rust` + four PHP toolchain tags) are digest-pinned with matching
  references; validates artifact sizes/SHA-256, CycloneDX SBOM spec/components,
  and clean secret-scan metadata.
- Validates `SHA256SUMS` has exactly the expected file set (manifest, SBOM,
  scan, chart, docs) with matching hashes, and that the release tarball has
  exactly those members (plus `SHA256SUMS`) with matching bytes while rejecting
  extra/missing/duplicate members, symlinks, absolute paths, and path
  traversal. Stray files in a release directory are rejected.
- Supports `--expect-version`, `--expect-tag`, and `--expect-commit`.
- `scripts/release-dry-run.sh` now validates its assembled output through
  `verify-release.py` instead of an inline Python block, and
  `scripts/test-verify-release.py` (9 tests) is wired into `scripts/ci-local.sh`
  and `.github/workflows/ci.yml`.
- **Offline tests:** `python3 scripts/test-verify-release.py` passed (9 tests:
  valid directory/bundle/extracted-directory acceptance, expect mismatches,
  tampered artifact/checksums, bad directory contents, 19 manifest semantic
  cases, SBOM/scan tamper, bundle traversal/symlink/extra/missing/renamed/corrupt
  cases, stale directory bundle, and a compatibility run built by
  `scripts/release-artifacts.py`). `test-release-publishing.py` and
  `test-release-dry-run.py` also passed.
- **Live verification:** ran the release dry run against local Zot
  (`STRATUS_COSIGN=/tmp/cosign
  STRATUS_ZOT_STORAGE=/Volumes/PortableSSD/stratus-zot/registry
  ./scripts/release-dry-run.sh`): exit 0, verifier reported
  `verified release v0.1.0: manifest, SHA256SUMS, and bundle validated` for
  commit `4f31f3c9…` with 6 bundle files, 4 artifacts, 789 SBOM components,
  secret scan clean over 740 files, chart `sha256:56ddefcd…`, runtime stubs
  `29b737fc…`/`151e73b1…`/`83b0a184…`/`080027f9…`, and base stubs
  `e662aa17…`/`d7dfeb43…`/`5d194b14…`/`cd839ed5…`/`42bc4b4f…`; throwaway
  repository removed, Zot catalog restored to `[siren, stratus/php,
  stratus/rust]`.
- **Live stack:** unchanged; no service rebuild or restart. Final checks:
  6 default pods, 0 Jobs, apps `[siren]`, API health **401/200**, staging
  HTTP/HTTPS **200**, disk **~2.9 GiB free** on `/` (~1.5 TiB free on the SSD).
- **Next candidate:** wire `scripts/verify-release.py` into the `release.yml`
  publish job so the assembled bundle is verified before `gh release create`,
  cover that assertion in `scripts/test-release-publishing.py`, and run full
  SSD `make ci`.

## Release publish verification gate (loop 837)

Wired `scripts/verify-release.py` into the `release.yml` publish job as a
"Verify the assembled release bundle" step between `assemble-release.sh` and
the artifact upload / `gh release create`, invoked as:

```sh
python3 scripts/verify-release.py dist/release \
  --expect-version "$RELEASE_VERSION" \
  --expect-tag "$RELEASE_TAG" \
  --expect-commit "$GITHUB_SHA"
```

- `scripts/test-release-publishing.py` now asserts the publish job runs
  `verify-release.py` with the expected version/tag/commit before
  `gh release create`, and runs `verify-release.py` against the stubbed
  end-to-end assembly output (both the release directory and the tarball) with
  matching `--expect-*` flags.
- **Offline tests:** `python3 scripts/test-release-publishing.py` passed
  (`release publishing checks passed`); YAML parse clean.
- **Live stack:** unchanged; no service rebuild or restart.
- **Next candidate:** refresh `docs/19-verification-index.md` so loops
  831-837 are indexed with accurate `docs/07` line offsets.

## Pinned GitHub Actions commit SHAs (loop 839)

Pinned every remote `uses:` reference across `.github/workflows/ci.yml`,
`images.yml`, `provider-release.yml`, and `release.yml` to its full 40-char
commit SHA with a trailing version comment (58 references, 10 actions):

- `actions/checkout@3d3c42e5... # v7`
- `actions/upload-artifact@cf430e03... # v7`
- `actions/download-artifact@9000827c... # v8`
- `actions/setup-go@d8cbb804... # v7`
- `azure/setup-helm@2f5e7bc6... # v5` (peeled commit of annotated tag `v5`)
- `docker/setup-qemu-action@99012661... # v4`
- `docker/setup-buildx-action@f87e5991... # v4`
- `docker/login-action@8aa5831f... # v4`
- `sigstore/cosign-installer@881c63bd... # v4.1.4`
- `dtolnay/rust-toolchain@be52e43a... # 1.100` (branch head pinned to commit)

Added `scripts/check-action-pins.py` (offline) to require full lowercase
commit SHAs, version comments, and consistent pins across workflows,
exempting local `./` actions. It runs in `scripts/ci-local.sh` and the CI
`shell` job; `scripts/test-release-publishing.py` holds the workflow pin
snapshot and tests unpinned/short/uncommented/inconsistent fixtures. Documented
the pin list and update procedure (peel annotated tags with
`git ls-remote ... 'refs/tags/<tag>^{}'`, update snapshot assertions, run the
checker, `actionlint` if installed, and CI/`make ci`) in docs 38/23/20.

- **Offline verification:** `ruby` YAML parse of all 4 workflows ok;
  `bash -n scripts/ci-local.sh`; `py_compile` clean;
  `python3 scripts/check-action-pins.py` -> `action pins ok: 58 references
  (10 actions) in 5 files`; `python3 scripts/test-release-publishing.py` ->
  `release publishing checks passed`; `python3 scripts/test-secret-scan.py`
  -> 7 tests OK; `make docs-check` -> 5 tests OK and docs-site 54 pages,
  55 links, deterministic.
- **Live stack:** unchanged; no service rebuild or restart. Final checks:
  6 default pods, 0 Jobs, apps `[siren]`, API health **401/200**
  (`{"status":"ok","database":true,"organizations":1,"version":"0.1.0"}`),
  staging HTTP/HTTPS **200** on `staging.siren.local`, Zot catalog `[siren,
  stratus/php, stratus/rust]`, disk **~2.9 GiB free** on `/`.
- **Next candidate:** dependency/image vulnerability scanning gate (CVE/SCA
  check with an explicit severity policy wired into CI/Images/Release and
  documented in docs 20/23/38).

## Dependency and image vulnerability scanning gate (loop 840)

Added an explicit vulnerability policy and offline gate for Trivy JSON
reports, and wired Trivy scanning into CI, Images, and Release:

- `scripts/vulnerability-policy.json` — `stratus-default` policy: fail on
  `CRITICAL` and `HIGH` when a fixed version exists, always fail on unfixed
  `CRITICAL`, report `MEDIUM`/`LOW`/`UNKNOWN` and unfixed `HIGH`, require each
  exception to name `id`, `package`, `justification`, and an `expires` date no
  more than 90 days out.
- `scripts/vuln-gate.py` — dependency-free gate: `--check-policy` validates
  the policy, `--report` parses Trivy JSON (failing closed on malformed
  reports, invalid severities, or non-vulnerability `Secrets`/
  `Misconfigurations` findings), applies active exceptions, writes a JSON
  summary (`--output`), prints pass/fail counts plus blocking findings, and
  exits non-zero on blockers.
- Workflows: `.github/workflows/ci.yml` adds a `vulnerability` job scanning
  repository dependencies with `aquasecurity/trivy-action@ed142fd0… # v0.36.0`
  (`scan-type: fs`) and gating the report; `images.yml` scans the pushed image
  digest for every runtime/base-image job; `release.yml` scans each published
  runtime image digest before the publish job can run. All Trivy steps use
  `scanners: vuln`, `format: json`, `exit-code: "0"`, `ignore-unfixed: false`
  so the policy gate decides.
- `scripts/test-vuln-gate.py` — offline tests covering the default policy,
  clean/low-severity passes, fixable HIGH and unfixed CRITICAL blockers,
  unfixed HIGH allowance, valid/version-mismatched/package-mismatched
  exceptions, expired/overlong/unjustified/duplicate/inconsistent policies,
  malformed/non-vuln reports, output summaries, and workflow/action-pin
  assertions. Wired into `scripts/ci-local.sh` and the CI `shell` job;
  `scripts/test-release-publishing.py` adds the Trivy action pin snapshot
  counts. Docs 20/23/38 updated.
- **Offline verification:** `python3 scripts/vuln-gate.py --check-policy` ->
  `vulnerability policy ok: stratus-default (fail CRITICAL,HIGH; unfixed
  CRITICAL; exceptions 0; max_exception_days 90)`;
  `python3 scripts/test-vuln-gate.py` -> `vulnerability gate checks passed`;
  `python3 scripts/check-action-pins.py` -> `action pins ok: 64 references
  (11 actions) in 5 files`; `python3 scripts/test-release-publishing.py` ->
  `release publishing checks passed`; `bash -n scripts/ci-local.sh`; Ruby
  YAML parse of all four workflows ok.
- **Full CI parity:** `STRATUS_CI_SKIP_DISK_CHECK=1
  STRATUS_CI_TARGET=/Volumes/PortableSSD/stratus-ci-target make ci` exited 0
  through `==> All CI checks passed` (domain 64, gateway 50, control plane
  373, operator 36, release publishing, vulnerability policy/gate, action
  pins, docs site 54 pages/55 links deterministic, secret scan clean 743
  files, SBOM 789 components).
- **Live stack:** unchanged; no service rebuild or restart. Final checks:
  6 default pods, 0 Jobs, 0 CronJobs, apps `[siren]`, API health **401/200**
  (`{"status":"ok","database":true,"organizations":1,"version":"0.1.0"}`),
  staging HTTP/HTTPS **200**, Zot catalog `[siren, stratus/php, stratus/rust]`,
  disk **~2.9 GiB free** on `/`.
- **Next candidate:** legacy GHCR tag cleanup tooling (reviewed dry-run-first
  script + workflow_dispatch job; actual deletion remains an owner decision).

## Legacy GHCR tag cleanup tooling (loop 841)

Added plan-first legacy GHCR tag/version cleanup and a confirmation-guarded
manual workflow:

- `scripts/ghcr-legacy-cleanup.py` lists versions of the four runtime
  packages and `stratus/charts/stratus` through the GitHub Packages API and
  classifies tags. Removable legacy tags are short lowercase
  `sha-<1..39 hex>` tags and `0.1.0` unless a `v0.1.0` git tag exists. Base
  image packages (`stratus/rust`, `stratus/php`) are never queried; `main`,
  full 40-char `sha-*` tags, untagged versions, unknown tags, and any version
  that also carries a protected tag are kept. `plan` is the read-only default;
  `apply` refuses without `--confirm-delete-legacy`, deletes only versions
  whose tags are all legacy, and aborts on the first API error.
- `.github/workflows/ghcr-cleanup.yml` is a `workflow_dispatch` job with
  pinned checkout (`fetch-depth: 0` so release tags are visible),
  `contents: read` + `packages: write`, `apply` defaulting to `false`, and a
  typed `confirm=delete-legacy-ghcr-tags` guard before the apply command.
- `scripts/test-ghcr-cleanup.py` runs the script against an in-process fake
  GitHub Packages API (paginated): default plan (6 legacy versions, 8 kept),
  base-image exclusion, release-tag protection (`0.1.0` kept when `v0.1.0`
  exists), missing/wrong-token failures without leaking the token, refused
  unconfirmed apply, guarded apply deleting only the 6 legacy versions across
  5 packages, delete API failure abort, workflow/CI wiring assertions, and
  action-pin check. Wired into `scripts/ci-local.sh` and the CI `shell` job;
  docs 20/23/38 updated.
- **Offline verification:** `python3 scripts/test-ghcr-cleanup.py` ->
  `legacy GHCR cleanup checks passed`; `python3 scripts/check-action-pins.py`
  -> `action pins ok: 65 references (11 actions) in 6 files`;
  `python3 scripts/test-release-publishing.py` ->
  `release publishing checks passed`; `python3 scripts/test-vuln-gate.py` ->
  `vulnerability gate checks passed`; `python3 scripts/test-secret-scan.py`
  -> 7 tests OK; `python3 scripts/test-docs-site.py` -> 5 tests OK;
  `python3 scripts/docs-site.py --check` -> 54 pages, 55 links verified,
  deterministic; Ruby YAML parse of all 5 workflows ok; `bash -n
  scripts/ci-local.sh` ok.
- **Live stack:** unchanged; no deletion executed against GHCR and no service
  rebuild or restart. Final checks: 6 default pods, 0 Jobs, 0 CronJobs, apps
  `[siren]`, API health **401/200** (`{"status":"ok","database":true,
  "organizations":1,"version":"0.1.0"}`), staging HTTP/HTTPS **200** on
  `staging.siren.local`, Zot catalog `[siren, stratus/php, stratus/rust]`,
  disk **~2.9 GiB free** on `/`.
- **Next candidate:** publishing workflow ergonomics/speed (optional
  `workflow_dispatch` image selection/force-all inputs and/or arm64/build
  caching); actual legacy GHCR `0.1.0` deletion still needs owner go-ahead.

## Publishing workflow dispatch inputs (loop 842)

Made manual `Images` workflow dispatch targeted instead of forcing every
multi-arch image to rebuild:

- `.github/workflows/images.yml` `workflow_dispatch` now declares two inputs:
  `images` (comma/space-separated targets: `all`, `control-plane`, `operator`,
  `gateway`, `wake-proxy`, `rust-base`, `php-base`, `php:8.5-fpm`,
  `php:8.5-octane`, `php:8.6-fpm`, `php:8.6-octane`, `chart`) and
  `force_all` (boolean, default `false`). The `changes` job receives both via
  `INPUT_IMAGES`/`INPUT_FORCE_ALL` env.
- Explicit `images` selection bypasses git diffing and builds exactly the
  selected targets; unknown selectors exit non-zero in the `changes` job before
  any build starts. `force_all=true` with empty `images` selects everything
  (the previous dispatch behavior).
- With both inputs empty, `workflow_dispatch` diffs `HEAD^..HEAD` (ignoring
  Markdown) like a push, so a default dispatch only rebuilds the commit's
  changed targets; a root commit with no parent falls back to all targets. Push
  event diffing is unchanged.
- `scripts/test-release-publishing.py` extracts and executes the workflow's
  inline selection script against temporary git repositories: explicit
  selection (`gateway, php:8.6-octane, chart`), `all`, `php-base,rust-base`,
  `force_all`, invalid selector failure with valid-list error, default dispatch
  HEAD-commit detection, push diff parity, Octane-only PHP tag selection, and
  root-commit fallback. Docs 38 (workflow/inputs, changed-image detection,
  manual recovery, checklist), 20 (committed gates), 23 (launch checklist), and
  18 (release notes) updated.
- **Offline verification:** `python3 scripts/test-release-publishing.py` ->
  `release publishing checks passed`; `python3 scripts/test-vuln-gate.py` ->
  `vulnerability gate checks passed`; `python3 scripts/check-action-pins.py` ->
  `action pins ok: 65 references (11 actions) in 6 files`;
  `python3 scripts/test-ghcr-cleanup.py` -> `legacy GHCR cleanup checks
  passed`; `python3 scripts/test-secret-scan.py` -> 7 tests OK; Ruby YAML
  parse of all 5 workflows ok; `bash -n scripts/ci-local.sh` ok.
- **Live stack:** unchanged; no service rebuild or restart and no workflow
  dispatched (publishing still owner-bound). Final checks: 6 default pods
  (18 pods total across namespaces), 0 Jobs, 0 CronJobs, apps `[siren]`, API
  health **401/200** (`{"status":"ok","database":true,"organizations":1,
  "version":"0.1.0"}`), staging HTTP/HTTPS **200** on `staging.siren.local`,
  Zot catalog `[siren, stratus/php, stratus/rust]`, 4 certs, disk **~2.9 GiB
  free** on `/` (~1.5 TiB free on the SSD).
- **Next candidate:** base-image digest pinning in runtime specs (optional,
  using release-manifest base-image digests when ready); the first `v0.1.0`
  tag push/legacy GHCR cleanup remain owner decisions.

## Base-image digest pinning from the release manifest (loop 843)

Added optional digest pinning for build base images sourced from a release
manifest:

- `packages/runtime-specs/laravel-rust.yaml` and `php-laravel.yaml` declare
  `base_image_manifest_key` (`rust` and `php-{php_version}-{server}`) and
  document `STRATUS_BASE_IMAGE_MANIFEST`; explicit
  `STRATUS_BUILD_BASE_IMAGE` / `STRATUS_BUILD_BASE_IMAGE_PHP` overrides still
  win for local/private registries.
- `apps/control-plane/src/services/build.rs` parses
  `release.base_images` from a schema-1 `scripts/release-artifacts.py`
  manifest (`parse_base_image_manifest` / `load_base_image_manifest` /
  `pinned_base_image_for`). It requires exactly the five base-image keys
  (`rust`, `php-8.5-fpm`, `php-8.5-octane`, `php-8.6-fpm`,
  `php-8.6-octane`), `sha256:<64 lowercase hex>` digests matching the
  reference digest, and references ending in the expected toolchain tag. A
  malformed/unreadable manifest fails closed; a blank manifest path is
  ignored. When set and no explicit base-image override is present, build
  plans render `FROM <manifest reference>` and expose the resolved reference
  as `base_image` in the build-plan API. `deploy.rs` validates the manifest in
  preflight (when no override is set) so a bad manifest returns 422 before a
  deployment is enqueued; `build_plans.rs` returns 422 through the plan.
- Build-plan OpenAPI schema and generated Rust client now include the
  `base_image` field. `docs/17`, `docs/18`, `docs/20`, `docs/23`, and
  `docs/38` document the pinning contract. `scripts/test-php-image.py` checks
  the runtime-spec keys (and its Images workflow matrix assertions were
  updated to the loop-842 JSON matrix entries); `scripts/test-release-publishing.py`
  checks the runtime-spec keys.
- **Offline verification:** `python3 scripts/test-php-image.py` -> `ok: php
  base image matrix ...`; `python3 scripts/test-release-publishing.py` ->
  `release publishing checks passed`; control-plane unit tests cover manifest
  parsing, fail-closed validation, Rust/PHP/custom-registry pins, override
  precedence, deploy validation, and runtime-spec keys. Full SSD `make ci`
  (`STRATUS_CI_SKIP_DISK_CHECK=1
  STRATUS_CI_TARGET=/Volumes/PortableSSD/stratus-ci-target make ci`) passed
  through `==> All CI checks passed` (domain 64, control plane **378** (+5),
  operator 36, gateway 50, client 5, secrets 10, docs site 54 pages/55 links
  deterministic, secret scan/SBOM clean).
- **Live verification:** rebuilt the control plane release on the SSD target
  (`STRATUS_TARGET_DIR=/Volumes/PortableSSD/stratus-release-target`, watchdog
  `elapsed=140.9s`) and copied it to `/tmp/stratus-control-plane` on a new
  inode. Temporarily launched it with a local-Zot `release-manifest.json`
  (`STRATUS_BASE_IMAGE_MANIFEST=/tmp/stratus-release-manifest-loop843.json`)
  and no base overrides: `GET /api/applications/siren/build-plan` returned
  `base_image: host.docker.internal:5050/stratus/rust:1.100-bookworm@sha256:35acc30ae2883a72913f6f69607876cc7d63eb29b23da92be8ec2d6413035d45`
  with the matching `FROM` line; a throwaway PHP app `loop843-pin` returned
  `host.docker.internal:5050/stratus/php:8.6-fpm-bookworm@sha256:c7931801ea9b2b2cd5f4de08aeed3ef7599f940fc0d45ccc0e9f13211e321aac`,
  then was deleted (204, apps `[siren]`). With
  `STRATUS_BASE_IMAGE_MANIFEST=/tmp/stratus-release-manifest-bad.json`
  (`{"schema":2}`), `GET .../build-plan` and
  `POST /api/environments/staging/deploy` both returned **422**
  `base image manifest ... must have schema 1`, and staging's latest
  deployment remained 250 `succeeded` (no row enqueued). Restored
  `nohup /tmp/start-cp-keyfile.sh` (explicit overrides): siren build-plan shows
  the override tag `host.docker.internal:5050/stratus/rust:1.100-bookworm`.
  Final checks: API health **401/200**
  (`{"status":"ok","database":true,"organizations":1,"version":"0.1.0"}`),
  staging HTTP/HTTPS **200**, 6 default pods, 0 Jobs, 0 CronJobs, 4 certs,
  apps `[siren]`, Zot catalog `[siren, stratus/php, stratus/rust]`, disk
  **~2.9 GiB free** on `/`.
- **Next candidate:** none unblocked — remaining items are owner/environment
  decisions (first `v0.1.0` tag push/legacy GHCR cleanup, real-host install,
  multi-node HA, public ACME/DNS, Zot/BuildKit install path, shared Reverb
  presence); a fresh loop should exit with `NO_UNBLOCKED_CANDIDATES` unless a
  decision unlocks one.

## Legacy GHCR cleanup execution (owner-approved)

Owner approved executing the loop-841 legacy GHCR cleanup on 2026-12-18.

- **Plan:** `gh workflow run ghcr-cleanup.yml --ref main -f apply=false` →
  run **50319525485** (7s, success); `plan: 6 versions to delete, 55 kept`.
  Removable: `control-plane`/`operator`/`gateway`/`wake-proxy`
  short-`sha-9346012`, `wake-proxy` `sha-5a0a7a2`, and
  `charts/stratus:0.1.0`.
- **Apply:** `gh workflow run ghcr-cleanup.yml --ref main -f apply=true -f
  confirm=delete-legacy-ghcr-tags` → run **50319640187** (12s, success):
  deleted 6 versions across 5 packages (`control-plane`,
  `operator`, `gateway`, `wake-proxy` ×2, `charts/stratus`), 55 versions
  kept. No base-image (`rust`/`php`), signature/attestation, or `main`/
  full-SHA versions were touched.
- **Remaining caveat:** runtime `0.1.0` tags are still attached to package
  versions that also carry the protected `main` tag (the current main
  manifest), so they were intentionally kept. Once the next Images rebuild
  moves `main` to a newer manifest for each runtime image, rerun the
  ghcr-cleanup plan/apply to delete the remaining legacy `0.1.0`/short-`sha`
  versions before the first release. Chart `0.1.0` is already removed.

## External application-registry hardening (loop 844)

- **Shipped:** control-plane external registry hardening (ADR-0012):
  `registry.rs` scheme-aware API URL/credentials/insecure/CA + generated
  `dockerconfigjson` pull secret (`stratus-registry-pull`); `build_job.rs`
  mounts per-Job push `config.json` (`DOCKER_CONFIG=/run/stratus-registry`),
  optional CA ConfigMap, and buildkitd HTTP/CA config for both push and
  base-image registry hosts; `deployment.rs` attaches/applies the generated
  pull secret on rollout/rollback and command/schedule Jobs;
  `build_plans.rs` uses configured `STRATUS_REGISTRY`; chart
  `registry.credentials.*`/`apiUrl`/`insecure`/`caCert` wiring; k3s installer
  `STRATUS_REGISTRY_MODE=external`/`STRATUS_BUILDKIT_*` flags; new
  `scripts/test-k3s-installer.sh` + `chart-check.sh` external assertions; docs
  12/23/33/38 updated. Tests control plane **381** (+3), domain 64.
- **Live kind probe:** authenticated throwaway Zot on host `127.0.0.1:5051`
  (`robot`/`s3cret`; anonymous 401, auth 200). Control plane restarted with
  `STRATUS_REGISTRY=host.docker.internal:5051` + username/password/insecure and
  throwaway app `loop844-ext` / env `loop844-ext-main` / external DB
  `loop844-ext-db`. `GET .../build-plan` exposed
  `host.docker.internal:5051/loop844-ext:HEAD`. Build Job
  `loop844-ext-build-manual-373` had
  `DOCKER_CONFIG=/run/stratus-registry`, `registry-auth` volume, and Secret
  `loop844-ext-build-manual-373-registry-auth` (`config.json` with
  `host.docker.internal:5051` + base64 `robot:s3cret`). Base-image HTTP 5050
  and push registry 5051 resolved in buildkitd config after the base-host fix.
- **Not completed:** full authenticated push/pull deploy. Kind node `/var`
  hit 100% during image extraction (host reached ~300 MiB free and OrbStack
  stopped); recovery pruned unused node images, restarted the node, recreated
  the missing containerd snapshot dir `6271`, reloaded
  `moby/buildkit:rootless`, restored `/tmp/start-cp-keyfile.sh`, operator, and
  port-forwards. Verified `chart-check: all renders passed`, `k3s installer
  checks passed`, control-plane `cargo test --lib` 381 passed. Cleanup: app
  `loop844-ext` deleted 204, `loop844_ext` dropped, Zot auth container/temp
  dir/git daemon removed; 0 Jobs, 6 default pods, apps `[siren]`, API health
  ok, staging HTTP 200, disk ~3.1 GiB free on `/`.
- **Next candidate:** finish the live authenticated external-registry
  build/push/pull deploy proof.

## Authenticated external-registry push/pull deploy (loop 845)

- **Fixed two wiring bugs found by the live proof:**
  `services/registry.rs::ensure_pull_secret` wrote base64-encoded JSON into
  `Secret.data`; kube-rs base64-encodes `ByteString` again on the wire, so the
  API server rejected `stratus-registry-pull` (`data[.dockerconfigjson]`
  invalid character `e`). It now uses `string_data` with the plain
  `docker_config_json`, with a unit test asserting the type/config and no
  pre-encoded `data`. `services/deployment.rs` wrote
  `LocalObjectReference` objects into the Environment CR's
  `spec.imagePullSecrets`, whose CRD is `[]string` (422 invalid); pull-secret
  names are now kept for CR spec patches and converted to
  `LocalObjectReference` only for pod/Job specs, with the mapping test updated.
- **Live environment:** authenticated throwaway Zot on `127.0.0.1:5051`
  (`robot`/`s3cret`, anonymous/bad auth **401**, authenticated **200**, fresh
  SSD registry tree). Control plane restarted with
  `STRATUS_REGISTRY=host.docker.internal:5051`,
  `STRATUS_REGISTRY_URL=http://127.0.0.1:5051`,
  `STRATUS_REGISTRY_USERNAME`/`PASSWORD`, `STRATUS_REGISTRY_INSECURE=true`
  (base images still on `host.docker.internal:5050`). Committed
  `stock-laravel` fixture served from a local git daemon
  (`git://host.docker.internal:9418/stock-laravel.git`, commit `3fea667a9d2f`);
  throwaway app `loop845-ext` (`php-laravel`), external Postgres
  `loop845_ext` resource `loop845-ext-db`, env `loop845-ext-main` with host
  `loop845-ext.siren.local`, `APP_KEY` secret, and
  `FIXTURE_RELEASE=ext-registry-845`.
- **Kind runtime repair:** after loop 844's disk exhaustion/node restart,
  containerd's overlay snapshot dirs `6268`, `6269`, `6270`, and the manually
  recreated empty `6271` were missing/empty (BuildKit image layers 1–4), so
  build pods hit `CreateContainerError` / `failed to mount`; a first restore
  without xattrs also dropped `newuidmap` capabilities (`Could not set caps`).
  Restored the layer tars from the content store with
  `tar --xattrs --xattrs-include='*' --numeric-owner` (verified
  `newuidmap cap_setuid=ep`, `newgidmap cap_setgid=ep`) and re-imported
  `moby/buildkit:rootless`.
- **Verified end to end:** deployment **413** built at commit `3fea667a…`
  and pushed `host.docker.internal:5051/loop845-ext:manual-413` (authenticated
  Zot `PUT` blob/manifest **201** as `robot`; digest
  `sha256:06957148ca91c1fd11c8a787c4ec927986cf0236c0a84964dd026bccd79a46fe`;
  Zot tags `manual-411`/`412`/`413`). `stratus-registry-pull`
  (`kubernetes.io/dockerconfigjson`) decoded to `auths.host.docker.internal:5051`
  with `robot`/`s3cret`; Environment CR had
  `spec.image` + `spec.imagePullSecrets: ["stratus-registry-pull"]`; operator
  rendered pod pull secret and image. Deployment **413** `succeeded`; gateway
  `Host: loop845-ext.siren.local` `/up` **200** and `/fixture` **200**
  (`laravel=13.48.0`, `php=8.6.0`, `release=ext-registry-845`,
  `db_ok=true`, `migrations=4`, `config_cached=true`).
- **Tests:** control plane **382** (+1, `cargo test --release --manifest-path
  apps/control-plane/Cargo.toml --lib`); `cargo fmt --check` clean.
- **Cleanup:** app `loop845-ext` deleted **204** (no loop845 CRs/pods/Secrets),
  DB `loop845_ext` dropped, `stratus-registry-pull` and leftover
  `loop844-ext-build-manual-406-registry-auth` deleted, Zot auth container +
  SSD temp tree + git daemon/temp repo removed, node `manual-412`/`manual-413`
  images removed, control plane restored to `/tmp/start-cp-keyfile.sh`.
  Final: 6 default pods, 0 Jobs, apps `[siren]`, API health no-auth **401** /
  auth **200**, staging HTTP/HTTPS **200**, Zot 5050 catalog
  `[siren, stratus/buildkit, stratus/php, stratus/rust]`, host `/` disk
  **~5.5 GiB free**, node `/var` **~4.9 GiB free**.
- **Next candidate:** none unblocked — remaining items are owner/environment
  decisions (first `v0.1.0` tag push/follow-up GHCR cleanup, real-host cold
  install, multi-node/HA, public ACME/DNS, shared Reverb presence).

## Form-first operator UI pass 1 (owner-approved for v0.1)

Taste references for GitHub, Linear, Spotify, Netflix, and Shopify were
extracted locally with `extract-taste` into `taste/<slug>/` (canvases and
skills stay local-only, gitignored; `measure.mjs check` passed for all five).
The synthesis for Stratus: near-black operator ground (`#08090a`), hairline
panels, white pill primary actions, periwinkle focus/accent, green healthy,
amber dirty/pending, coral destructive/error; Inter/system sans and mono.

Shipped in `apps/control-plane`:

- `resources/css/app.css`: dark design tokens, component primitives (shell,
  panels, stats, pills/buttons, badges, tabs, form fields/labels/help/error,
  switches, alerts, tables, empty states, responsive drawer), plus a dark
  compatibility layer for legacy scaffold pages (legacy back-links hidden,
  legacy form rows wrap, light-only colour utilities remapped).
- `resources/js/layouts/AppLayout.tsx` + `components/ui.tsx` +
  `components/icons.tsx`: persistent sidebar navigation with active state,
  topbar search (`/`), API docs, mobile drawer, sign-out, and reusable
  form-first UI primitives.
- Redesigned pages: server auth templates (`login`, `forgot-password`,
  `reset-password`, `two-factor`), `Dashboard`, `Applications/Show`,
  `Approvals/Index`, `Approvals/Show`, `Tokens/Index`, `Users/Index`, and new
  `Error` (404/403/429/500). `AuditTimeline` restyled with the shared
  panels/tables.
- Legacy pages (Environment/Usage/Audit/Organizations/Routes/Schedules/
  Resources/etc.) render inside the shell with the dark compatibility layer;
  full component migration remains for the approved pass.

Verification (2026-12-18, live dev stack):

- `npm run types:check` passed; `npm run build` passed (Vite; 825 modules;
  CSS 48.38 kB, JS 746.56 kB). Control plane restarted on the new asset
  manifest (`/up` 200; `/login` dark auth).
- Headless Chrome (1440×1000, plus 390×844 mobile) screenshot review of
  login, dashboard, application settings, approvals, tokens, environment,
  usage, audit, organizations, resources, imports, routes, platform, 404,
  and mobile navigation; screenshots live locally under
  `/private/var/folders/m6/mldwxfvj3s95sh3wzr_35mm80000gn/T/stratus-ui-shots/`.
- Authenticated crawl of 21 routes: all rendered, 0 console/runtime errors,
  no horizontal overflow at 1440 or 390; form field names and POST actions on
  rewritten pages match the previous files (checked via diff); `/organizations/local`
  and the new `/definitely-not-a-page` Error page verified.
- Status: **approved by owner for v0.1** (2026-12-18) — `docs/23` UI gate
  checked; no tag/release created yet.

## Form-first operator UI pass 2 — all remaining pages migrated (owner-approved for v0.1)

Migrated the remaining 31 Inertia scaffold pages plus the shared
`ResourceGrants` component onto the shared dark operator shell/components:

- Environments: `Show` (deploy, canary, maintenance, commands, failed jobs,
  sizing, scaling/scheduler, domains, linked resources, Reverb, runtime,
  doctor, deploy hook, access, releases, variables/secrets, previews, activity,
  etc.) and `Logs`, `Deployments`, `VariablesDiff`, `Compare`, `Metrics`,
  `Events`, `CommandLogs`.
- Organizations: `Show` (quotas, usage, audit webhooks/exports, secrets,
  members, custom roles, git providers, invitations, applications, activity)
  and `Index`; `Invitations/Accept` + `Invalid`.
- Data: `Databases/Show` + `Backups`, `Caches/Show`, `Queues/Show`, plus
  `ResourceGrants` access panels.
- Applications: `Resources`, `Import`, `Notifications`; `Buckets/Show`.
- Operations: `Routes/Index` (actions kept inline/aligned), `Schedules/Index`,
  `Audit/Index`, `Usage`, `Search/Index`.
- Delivery/ops: `Deployments/Show` + `Logs`, `Previews/Show`,
  `Notifications/Index`, `Platform/Index`, `Profile`.

Every page now uses `Page`/`PageHeader`/crumbs, panels/forms/fields with
labels/hints/help, shared badges/tables/lists/alerts/empty states, Inertia
`Link` for internal navigation, and pill `.ui-btn` variants for every action
(no underlined text buttons). All form field names, actions, methods, CSRF
hidden inputs, confirm handlers, required/min/disabled/defaults, query params,
and hrefs were diffed against `HEAD` (0 missing fields/actions across the 31
files).

Verification (2026-12-18, live dev stack):

- `npm run types:check` and `npm run build` passed; control plane restarted on
  the new asset manifest (`/up` 200).
- No legacy `mx-auto max-w` wrappers, `underline` classes, old light colour
  utilities, or non-`ui-btn` action buttons remain in pages/components.
- Headless Chrome crawl of all migrated routes (dashboard, application,
  resources, import, environment + deployments/logs/events, preview,
  deployment + logs, approvals, routes, schedules, organizations/organization,
  users, usage, audit, notifications, platform, tokens, profile, search):
  0 console/runtime errors, no horizontal overflow; screenshots (desktop
  + mobile) refreshed locally under `/tmp/stratus-ui-shots/`.
- `Route` row TLS actions aligned inline; `Platform` deliveries link moved to
  header action; environment/organization long-form sections visually reviewed.
- Status: **owner-approved for v0.1** (2026-12-18) — `docs/23` UI gate marked
  complete; commits pushed to `main`; no release/tag created yet.

## Agent-first fresh-install MCP and E2E acceptance (loop 848)


Packaged `stratus/mcp` for fresh installs and proved the agent-first surface
end to end on kind (`stratus`, arm64):

- Added `apps/mcp/Dockerfile`; chart `mcp.enabled`/replicas/profile/
  allowedOrigins/resources/image (values, schema, `templates/mcp.yaml`),
  console ingress `/mcp` route to the MCP Service, control-plane
  `STRATUS_MCP_URL=https://<ingress host>/mcp`, and control-plane
  `STRATUS_TRUSTED_HOSTS` for the in-cluster Service DNS names (new
  `STRATUS_TRUSTED_HOSTS` handling in `app.rs` with `url_host` unit test).
  `mcp.enabled=false` omits deployment/route/URL.
- Images workflow selector/detection builds `/stratus/mcp`; Release matrix,
  `assemble-release.sh`, `release-dry-run.sh`, `release-artifacts` verifier,
  GHCR cleanup packages, k3s installer repository/digest flags, local-image
  install harness, and chart/script tests cover the fifth runtime image.
  Docs 10/12/13/18/23/38 refreshed (docs/13 stale limits removed).
- Live verification: built the MCP Linux binary in the Zot Rust builder and
  loaded `stratus/mcp:local` into kind; rendered the chart's MCP
  Deployment/Service in throwaway namespace `loop848-mcp` and ran against the
  restarted control plane (`STRATUS_TRUSTED_HOSTS=host.docker.internal`).
  Packaged MCP: `initialize` 200, admin `tools/list` 291 tools,
  `list_applications` tool call 200, no-token 401, GET /mcp 405, `/healthz`
  200. End-to-end probes through the packaged pod + API: agent token client
  pin 403 `client_not_allowed` vs allowed 200; destructive delete returned
  `approval_required` (approval 88), agent decision with allowed client 403
  `agent_cannot_decide`, human approve 200, MCP `_approval` retry deleted the
  app and consumed the approval once; agent `create_api_token` produced
  `actor=agent`; `read` scope write 403 `insufficient_scope`; budget 1 gave
  200 then 429 `budget_exhausted`; usage attribution listed the agent token.
- Cleanup: deleted throwaway apps/tokens/approvals/usage rows and namespace,
  restored original launcher, local images removed; final 6 default pods,
  0 Jobs, apps `[siren]`, API health 401/200, staging HTTP/HTTPS 200, disk
  ~3.8 GiB free on `/`.

## Image build vulnerability failures fixed (2026-12-19)

The `mcp (amd64 + arm64)` job in Images run **50382560267** (and the earlier
control-plane job in run **50354399531**) failed the Trivy policy gate on
rebuilt Debian bookworm runtime images: `debian:bookworm-slim` base packages
were stale (`libc6`, `libpam*`, `util-linux`, `libzstd1`, `zlib1g` HIGH)
and `CVE-2023-45853` (`zlib1g`, no-fix CRITICAL).

Fix: all Debian-based runtime Dockerfiles (`control-plane`, `mcp`, `operator`,
`gateway`, `resource-manager`, Rust/PHP base images, and local smoke images)
now run `apt-get upgrade -y --no-install-recommends` before installing extras,
and `scripts/vulnerability-policy.json` has a documented, 90-day exception
(expires **2027-03-18**) for the no-fix bookworm `zlib1g` minizip CVE (not used
by Stratus binaries); `scripts/test-vuln-gate.py` now asserts both the
exception window and the Dockerfile upgrade step. Verified offline:
`vuln-gate.py --check-policy` (exceptions 1), `test-vuln-gate.py`,
`test-release-publishing.py`, `make docs-check`. Pushing triggers fresh
multi-arch rebuilds/scans for the affected images.

## Base-image vulnerability gate follow-up (2026-12-19)

After the runtime image upgrade fix, Images run **50486444079** passed
`mcp`, `control-plane`, `operator`, and `gateway`, but failed `rust-base 1.100`
and `php-base {8.5,8.6}-fpm-bookworm` on the vulnerability gate. Blockers
were unused/stale Debian no-fix packages (`libsqlite3-0`, `linux-libc-dev`,
`libxml2`, `zlib1g-dev`) plus npm-bundled JS dependencies (`tar` 22
advisories, `brace-expansion`, `cross-spawn`, `picomatch`, `sigstore`,
`ip-address`, `pacote`).

Fix: `deploy/images/rust/Dockerfile` and `deploy/images/php/Dockerfile` now
install pinned `npm@12.2.3` after NodeSource nodejs (clearing all but npm's
bundled `tar@7.5.22`), and the policy documents 27 explicit 90-day exceptions
(4 bookworm no-fix CVE/package pairs + 22 npm-bundled tar advisories; all
expire 2027-03-18). `scripts/test-vuln-gate.py` checks those exceptions and
the Dockerfile npm upgrade. Offline checks passed (`vuln-gate --check-policy`,
`test-vuln-gate.py`, `test-release-publishing.py`, `make docs-check`).

## Node 24 minimum, Node 26 default (2026-12-19)

The build bases had kept Node 22 from the original scaffold because it was the
current LTS at the time; Node 22 is now maintenance-only, so Node 24 is the
minimum supported runtime and Node 26 is the default where available
(`deb.nodesource.com/setup_26.x` 26.15.1 and `node:26-bookworm` verified
available).

Updated: `deploy/images/rust/Dockerfile` (NodeSource 26.x),
`deploy/images/php/Dockerfile` + `Dockerfile.octane` (`ARG NODE_VERSION=26`,
24 supported; Octane also got the apt upgrade + npm 12.2.3 fix), the Images
PHP matrix + expected-images fixture, `packages/runtime-specs/php-laravel.yaml`
(`node: ["24","26"]`), `scripts/build-php-image.sh`, `crates/domain` build
defaults, `apps/control-plane/Dockerfile` + `deploy/dev/kind/siren.Dockerfile`
(`node:26-bookworm`), control-plane `engines` (`^24.11.0 || >=26.0.0`) and
`@types/node` 26, plus docs/READMEs. Verified: `types:check`, `npm run build`,
`test-php-image.py`, `test-vuln-gate.py`, `test-release-publishing.py`,
`vuln-gate --check-policy`, `cargo test --manifest-path crates/domain/Cargo.toml`
(64 passed), `make docs-check`.

## Octane libaom3 exception and multi-arch build timeout (2026-12-20)

Images run **50567549651** (Node 24 minimum / Node 26 default) passed gateway,
rust-base, operator, mcp, and both FPM PHP bases plus PHP 8.6 Octane, but:
- `php-base 8.5-octane-bookworm` failed the vulnerability gate on one bookworm
  no-fix CRITICAL: `CVE-2023-6879 libaom3` (present only in that FrankenPHP
  base; Stratus does not use AV1). Added a 28th documented 90-day exception
  (expires 2027-03-18) and a test assertion.
- `control-plane (amd64 + arm64)` was cancelled at the 180-minute job timeout
  while compiling `stratus-domain` under QEMU (~154 minutes into the build).
  Raised the multi-arch job timeout to **360 minutes** in `images.yml` and
  `release.yml`.

Offline checks passed (`vuln-gate --check-policy` exceptions 28,
`test-vuln-gate.py`, `test-release-publishing.py`). A follow-up push will
rebuild control-plane (Node 26 assets) and php 8.5 Octane and scan them.

## Native amd64/arm64 builds and registry build cache (2026-12-20)

Images and Release now build each architecture on native GitHub-hosted
runners instead of QEMU: amd64 on `ubuntu-24.04`, arm64 on the free
standard public-repo `ubuntu-24.04-arm` (4 vCPU/16 GB). The changes job expands
`first_party_builds` and `php_base_builds` matrices; build jobs push by digest
and upload per-arch metadata; publish jobs merge both digests with
`docker buildx imagetools create`, then keyless sign/attest/scan the merged
manifest exactly as before. Both workflows use scoped GHCR registry cache
(`<image>:buildcache-<arch>`, PHP `php:buildcache-<tag>-<arch>`, `mode=max`)
and serialize build/publish per image/arch. QEMU action removed; all other
pinned actions unchanged. `scripts/test-release-publishing.py` updated
(expanded matrices, native arm runners, cache/merge assertions, action counts);
`check-action-pins` now reports 85 references (10 actions) in 6 files and
`test-ghcr-cleanup.py` was updated to match. Verified offline:
`test-release-publishing.py`, `test-vuln-gate.py`, `test-ghcr-cleanup.py`,
`test-k3s-installer.sh`, `vuln-gate --check-policy`, Ruby YAML parse of both
workflows. Follow-up dispatch rebuilds `control-plane`, `php:8.5-octane`, and
`gateway` to validate native builds and cache.

### Native build validation on GitHub Actions (2026-12-20)

Dispatch run **50639958892** (`images=control-plane,php:8.5-octane,gateway`)
succeeded in **11m** on the native runners: `control-plane` (amd64+arm64),
`gateway` (amd64+arm64), and `php:8.5-octane-bookworm` (amd64+arm64) each
built on their native runner, pushed per-arch digests, merged with
`docker buildx imagetools create`, signed keyless, SBOM-attested, Trivy-scanned,
and passed `vuln-gate`. GHCR confirms multi-arch OCI indexes (`amd64`+`arm64`)
for `control-plane:main` (`sha256:0aa78cce…`), `gateway:main`
(`sha256:3cb4893a…`), and `php:8.5-octane-bookworm`
(`sha256:21a89d53…`), matching the `.sig`/`.att` tags, plus
`buildcache-amd64`/`buildcache-arm64` and
`buildcache-8.5-octane-bookworm-{amd64,arm64}` cache tags. Push CI run
`50639927176` green.

## Legacy GHCR cleanup follow-up applied (2026-12-20)

Plan run **50648771140** (`apply=false`) proposed **3 versions to delete, 143
kept**: `stratus/control-plane`, `stratus/operator`, and `stratus/gateway`
versions tagged `sha-9fa66d7, 0.1.0`. Protected: `main`, full-SHA tags,
signatures/attestations, dev chart prereleases, untagged versions, unknown
tags (including `buildcache-*`), and base-image packages `stratus/rust` and
`stratus/php` (never queried). Apply run **50648866148** (`apply=true`,
`confirm=delete-legacy-ghcr-tags`) deleted those 3 versions across 6 packages;
143 versions kept. `wake-proxy:0.1.0` shares its version digest with
`wake-proxy:main` (`sha256:d11cecac…`), so version-level protection keeps it;
no legacy tag remains on a removable version. `control-plane`, `operator`,
and `gateway` tag lists no longer contain legacy `0.1.0`/`sha-9fa66d7`.

## Local stack restored and verified (2026-12-20)

OrbStack and kind `stratus` were restarted after a machine restart; the four
port-forwards (55432, 56379, 18084, 18443) were restored. Recreated
`/tmp/stratus-key` from `.dev/env` and `/tmp/start-cp-keyfile.sh`, copied the
release binaries from the SSD release target, rebuilt the control plane and
operator with the trixie tag changes, and restarted both. Verified `/up` 200,
authenticated `/api/health` 200 (`version` 0.1.0), `/login` 200, staging HTTP
and HTTPS 200 through the gateway, and Zot catalog
`[siren, stratus/buildkit, stratus/php, stratus/rust]`. The pre-existing
`default/smoke` fixture pod is `ImagePullBackOff` (`smoke:local` image absent
from the kind node after restart); `siren` environments are healthy.

## Debian trixie base images and exception pruning (2026-12-20, loop 851)

All base, first-party service, and local Dockerfiles moved from Debian
bookworm to trixie: `rust:1.100-slim-trixie` (build base), `rust:1.100-trixie`
(service builders), `php:{8.5,8.6}-{fpm,octane}-trixie`,
`dunglas/frankenphp:1-php{8.5,8.6}-trixie`, `node:26-trixie`, and
`debian:trixie-slim`. Published/derived tags now use `-trixie`
(`ghcr.io/flakolefluk/stratus/rust:1.100-trixie`,
`php:{8.5,8.6}-{fpm,octane}-trixie`); runtime specs, release assembly/verifier,
`release-dry-run`, chart/install docs, and scripts were updated. Local trixie
builds and Trivy scans passed for PHP 8.6 FPM, PHP 8.5 Octane, the Rust base,
and the Debian runtime base; PHP images passed `php-entrypoint --check`
(PHP 8.6.1 / 8.5.14, Node 26.15.1, Composer 2.11.4, npm 12.2.3). Trixie removes
the bookworm no-fix `zlib1g`, `zlib1g-dev`, `libsqlite3-0`, and `libaom3`
exceptions; `scripts/vulnerability-policy.json` now documents **24** 90-day
exceptions (22 npm-bundled `tar@7.5.22` HIGH advisories plus trixie-unfixed
`CVE-2026-6653` `libxml2` and `CVE-2026-143060` `linux-libc-dev`), all expiring
2027-03-18. npm 12.2.3 still bundles tar 7.5.22 and its `^7.5.22` range does
not accept tar 8.x; replacing nested tar with 8.1.10 breaks npm
(`source.once is not a function`), and tar 7.5.24 still has all 22 advisories.
Verified offline: `vuln-gate --check-policy` (exceptions 24),
`test-vuln-gate`, `test-php-image`, `test-release-publishing`,
`test-release-dry-run`, `test-verify-release`, `test-secret-scan`,
`test-ghcr-cleanup`, `check-action-pins`, YAML parse, `cargo fmt --check`,
domain tests (64), control-plane lib tests (383). Push `Images` run
**50651302715** then succeeded green (29/29 jobs): native amd64+arm64 builds,
merged manifests, keyless signing/attestation, and Trivy scans passed for
`rust:1.100-trixie`, all four `php:{8.5,8.6}-{fpm,octane}-trixie` tags, and
all five runtime images; GHCR shows the new `-trixie` tags and updated
`main` digests. Gate output: `control-plane`, `gateway`, `operator`, and `mcp`
`findings=200 blocking=0 suppressed=0`; `rust` `suppressed=23`; `php`
`suppressed=24` (all four tags; per-policy exceptions only). Push CI
**50651302758** failed only on control-plane `cargo fmt --check` after the
shorter `trixie` strings changed line wrapping; fixed with `cargo fmt` in the
follow-up commit.

## Superseded bookworm GHCR base tags retired (2026-12-20, loop 852)

Extended `scripts/ghcr-legacy-cleanup.py` with `plan-base`/`apply-base`
commands (allowlist-only: `X.Y[-fpm|-octane]-bookworm` or
`buildcache-*-bookworm-{amd64,arm64}`; current trixie tags, shared
`buildcache-amd64`/`-arm64`, signatures/attestations, untagged and unknown tags
kept) and a `target` choice with per-target confirmation phrase in
`ghcr-cleanup.yml`. Offline fake-API tests cover base planning, mixed-version
protection, confirmation refusal, apply and workflow guards;
`scripts/test-ghcr-cleanup.py` passed and `check-action-pins` remains 85
references (10 actions) in 6 files.

- **Plan:** run **50687141265** (`target=bookworm-base-tags`, `apply=false`):
  `base plan: 7 versions to delete, 206 kept`. Removable:
  `stratus/rust` `1.100-bookworm`; `stratus/php` `8.5-fpm-bookworm`,
  `8.6-fpm-bookworm`, `8.5-octane-bookworm`, `8.6-octane-bookworm`,
  `buildcache-8.5-octane-bookworm-amd64`, and
  `buildcache-8.5-octane-bookworm-arm64`.
- **Apply:** run **50687218413** (`target=bookworm-base-tags`, `apply=true`,
  `confirm=retire-bookworm-base-tags`): deleted those 7 versions across 2
  packages; 206 versions kept.
- **GHCR after:** `stratus/rust` tags `1.100-trixie`, `buildcache-amd64`,
  `buildcache-arm64` + 9 sig/att; `stratus/php` tags the four `*-trixie` base
  tags + eight `buildcache-*-trixie-{amd64,arm64}` tags + 30 sig/att. No
  `-bookworm` base/buildcache tags remain; signatures/attestations untouched.

## Local dev trixie alignment, smoke fixture, docs/10 refresh (2026-12-20, loop 853)

- Built and pushed trixie base images to local Zot 5050:
  `stratus/rust:1.100-trixie` (`sha256:29852797…`),
  `stratus/php:8.6-fpm-trixie` (`sha256:38c5be55…`),
  `8.5-fpm-trixie` (`sha256:be8055ea…`),
  `8.5-octane-trixie` (`sha256:c296abdb…`), and
  `8.6-octane-trixie` (`sha256:c6c3721f…`).
- Updated `/tmp/start-cp-keyfile.sh` overrides to
  `host.docker.internal:5050/stratus/rust:1.100-trixie` and
  `host.docker.internal:5050/stratus/php:8.6-fpm-trixie`, restarted the control
  plane, and verified `GET /api/applications/siren/build-plan` reports
  `base_image=host.docker.internal:5050/stratus/rust:1.100-trixie`; `/up` 200.
  Updated `docs/08` BuildKit setup/restart note and `.dev`-derived launcher.
- Repaired the pre-existing `default/smoke` fixture pod: built a scratch image
  with a static Go `/up` server on `:8080` running as uid 65532, loaded it as
  `smoke:local` into the kind node, and recreated the pod. All **6 default
  pods** are now Running/Ready (`smoke`, `staging`, `staging-reverb`, gateway,
  postgres, valkey).
- Refreshed `docs/10-feature-gap-inventory.md` from the loop-530 snapshot to a
  status-verified loop-853 inventory (v0.1 host/DNS/owner gates, v0.3 done,
  v1.0 multi-target done with HA/upstream/host-bound remainders, Trixie
  supply-chain status, 24 exceptions, cleanup tool, non-goals). Updated
  `docs/07/08/19/20/23/38`.

## Fresh Ubuntu 24.04 VM cold-install rehearsal and fixes (2026-12-20, loop 854)

Rehearsed the real-host runbook on a fresh Linux VM before cloud-host
procurement: Lima 2.3.1 (`vz`, 4 vCPU / 6 GiB / 40 GiB) booted a clean Ubuntu
24.04.5 LTS guest, installed k3s v1.37.4+k3s1 with
`--kubelet-arg pod-max-pids=512`, Helm 3.22.2, cloned `main` (`a7e52a2`), and
ran `deploy/install/k3s.sh` against the published GHCR images pinned by the
resolved `main` digests (`control-plane` `sha256:b697defb…`, `operator`
`sha256:2c99860a…`, `gateway` `sha256:aeef9d4f…`, `wake-proxy`
`sha256:d11cecac…`, `mcp` `sha256:315a4862…`; `STRATUS_IMAGE_TAG=main`,
domain `apps.stratus.test`, the domain and console names resolved via
`--resolve`/hosts since the guest has no public DNS).

The rehearsal exposed and fixed six fresh-host bugs that kind/local smoke tests
had not covered:

- **CNPG client-side apply failed:** `kubectl apply -f cnpg-1.25.1.yaml`
  failed on the large `poolers` CRD annotation. `deploy/install/k3s.sh` now
  uses `kubectl apply --server-side --force-conflicts -f` (matching
  `install-local-release.sh` and the runbook); `docs/12` updated. Also aligned
  the installer's cert-manager manifest to v1.17.1 to match the runbook.
- **Rootless BuildKit crashed under Ubuntu AppArmor:** `rootlesskit: failed
  to share mount point: /: permission denied`. The chart now sets
  `securityContext.appArmorProfile.type=Unconfined` on the BuildKit container
  alongside unconfined seccomp and SETUID/SETGID caps; the pod starts and
  logs `running server on [::]:1234`.
- **Console Ingress certificate never issued by default:** `ingress.yaml`
  hardcoded `cert-manager.io/cluster-issuer: letsencrypt-prod`, which does not
  exist on a fresh install. The chart now selects `ingress.clusterIssuer`,
  then `gateway.tls.certManagerIssuer`, then the release ACME issuer when
  `gateway.tls.acme.enabled`, and otherwise renders a chart-managed
  self-signed `Issuer` (`stratus-console`) plus matching ingress annotation.
- **Gateway LoadBalancer Service conflicted with k3s Traefik:** both svclb
  DaemonSets requested host port 80, leaving `svclb-stratus-gateway` Pending
  and the gateway LoadBalancer external IP unassigned. The chart default
  `gateway.service.type` is now `ClusterIP`, with new
  `gateway.edgeRouting.enabled` (default true when ingress is enabled)
  rendering Traefik `IngressRoute` HTTP catch-all (`HostRegexp(.+)`,
  priority 1) to the gateway and `IngressRouteTCP` TLS passthrough
  (`HostSNI(*)`, `tls.passthrough: true`) on `websecure`. The exact console
  Ingress route wins for the console host (verified: console HTTPS 200/API
  health ok; unknown host HTTP and HTTPS both reached the gateway with
  `no route for host: ...` 404). Non-Traefik/direct-LB installs can disable
  edge routing and use `LoadBalancer`/`NodePort`.
- **Gateway TLS not enabled by the installer:** the k3s installer now enables
  `gateway.tls.enabled=true` with `gateway.tls.secretName=<release>-console-tls`
  (override `STRATUS_GATEWAY_TLS_SECRET`), so the gateway mounts the console
  TLS secret as its default certificate and the control plane can publish
  per-domain certificates into the gateway SNI secret. Chart README, values
  comments, and the `docs/12` Helm example updated for the single-host edge.
- **Installer `--wait` would hang on the first-consumer build-cache PVC:** a
  first `helm install --wait` waits for `stratus-build-cache` to bind, but it
  is only consumed by the first deployment. The installer now runs a plain
  Helm install followed by explicit `kubectl rollout status` waits for every
  deployment; the fresh install completed in **41s** end to end.

Fresh-install verification after the fixes: preflight `ready (0 warnings)`,
Helm revision 1 deployed, all **8 pods Running** (`buildkit`,
`control-plane`, `gateway`, `mcp`, `operator`, `postgres-1`, `registry`,
`valkey-0`), console `Certificate` Ready, console HTTPS `/up` 200,
`/api/health` `{"status":"ok","database":true,"organizations":0,"version":"0.1.0"}`,
console login POST 302, HTTP and HTTPS edge traffic reaches the gateway,
`/mcp` unauthenticated 401, and `llms.txt` 200. Offline checks updated and
passing: `scripts/chart-check.sh` (default self-signed Issuer + annotation,
ACME/existing-issuer annotations, BuildKit AppArmor, gateway ClusterIP +
Traefik routes, TLS passthrough) and `scripts/test-k3s-installer.sh`
(server-side CNPG apply, cert-manager v1.17.1, gateway TLS values, rollout
wait without Helm `--wait`). This does not replace the real-host
public-DNS/ACME/Siren-acceptance run; no real cloud host or public DNS was
used.

## Real-host cold install on Hetzner CX23 + public ACME (2026-12-21, loop 855)

The owner created a Hetzner Cloud project and saved a project API token at
`~/.config/stratus/hetzner-token` (mode 0600, never committed). Provisioning via
`hcloud` v1.72.1 created:

- SSH key `stratus-acceptance` (`~/.ssh/stratus_hetzner` local, pub uploaded);
- firewall `stratus-acceptance`: inbound TCP 22 from the owner's IP
  (`45.239.211.71/32`), TCP 80 and 443 from `0.0.0.0/0` + `::/0`; outbound
  default;
- one **CX23** (`fsn1`, x86, 2 shared vCPU / 4 GB RAM / 40 GB NVMe, IPv4
  `49.12.105.22`, IPv6 `2a01:4f8:c013:65bb::/64`), backups off, no extra
  volumes/snapshots/IPs. Hostname `stratus-acceptance`.

On the fresh Ubuntu 24.04.5 host (kernel 6.8.0-155): installed k3s
v1.37.4+k3s1 with `--write-kubeconfig-mode 644 --kubelet-arg
pod-max-pids=512`, Helm 3.22.2, cloned `main` (`fb3c621`). Temporary public DNS
uses wildcard `sslip.io` names for `49-12-105-22` (base domain
`apps.49-12-105-22.sslip.io`; console, `*.apps`, and `*.preview.apps` all
resolve to the host IPv4). Ran `./deploy/install/k3s.sh` with
`STRATUS_IMAGE_TAG=main` and the five GHCR `main` digests pinned.

- **Installer:** preflight `ready (0 warnings)`, Helm revision 1 deployed,
  rollout waits passed, **82s** end to end. All **8 pods Running**
  (`buildkit`, `control-plane`, `gateway`, `mcp`, `operator`, `postgres-1`,
  `registry`, `valkey-0`), console self-signed `Certificate` Ready.
- **Public ACME:** upgraded with `gateway.tls.acme.enabled=true`,
  `gateway.tls.acme.http01.ingressClass=traefik`, placeholder ACME email
  `stratus-acceptance@sslip.io`. `ClusterIssuer/stratus-acme` Ready; console
  `Certificate` Ready in **50s** via HTTP-01 with **Let's Encrypt** issuer
  (`C=US, O=Let's Encrypt, CN=YR1`), valid 2026-12-21 → 2027-03-21.
- **Public verification from the Mac (no `-k`):**
  `https://console.apps.49-12-105-22.sslip.io/up` 200 with
  `ssl_verify_result=0`; `/api/health` `{"status":"ok","database":true,
  "organizations":0,"version":"0.1.0"}`; `/login` 200; password login POST 302
  → `/` 200; `/mcp` unauthenticated 401. Dashboard password is on the host at
  `/root/stratus-acceptance-password`; Helm values at
  `/root/stratus-values.yaml`.
- **Remaining acceptance work:** connect the private Siren GitHub repository
  (`flakolefluk/siren`, requires GitHub OAuth/token), deploy Siren with
  managed DB/cache/queue/Reverb, preview, backup/restore, agent deploy with
  approval, usage/webhook checks; optionally replace the temporary `sslip.io`
  domain and placeholder ACME email with the owner's domain/email before
  recording final acceptance and ticking `docs/23`.

### Siren deploy fixes found on the real host

- **Build-cache PVC namespace:** the chart created `stratus-build-cache` in the
  release namespace (`stratus-system`) while build Jobs run in the tenant
  namespace (`default`) and mount it there, so the first Siren build Job stayed
  `Pending` (`persistentvolumeclaim "stratus-build-cache" not found`). The
  chart now renders the PVC in `controlPlane.env.STRATUS_NAMESPACE` (default
  `default`); `chart-check` covers both default and custom tenant namespaces.
  On the live host the PVC was created in `default` manually to unblock.
- **Bundled registry hostname:** `STRATUS_REGISTRY` defaulted to the short
  `stratus-registry:5000`, which resolves from the control-plane namespace but
  not from build Jobs in `default`; the first Siren build failed at push with
  `lookup stratus-registry ... no such host`. The chart configmap now uses
  `stratus-registry.<release-namespace>.svc.cluster.local:5000` and the
  BuildKit address FQDN; `chart-check` asserts both.
- **Containerd HTTP mirror for bundled Zot:** the bundled registry serves plain
  HTTP; the node's containerd needs a mirror entry. `deploy/install/k3s.sh`
  now writes `/etc/rancher/k3s/registries.yaml` for
  `<release>-registry.<namespace>.svc.cluster.local:5000` (when running as
  root in bundled mode) and restarts k3s; `docs/12` documents the manual
  equivalent, and `test-k3s-installer.sh` checks the file.
- **Cold build footprint:** the Siren Rust release build took **17m02s** to
  compile plus ~81s to export on the 2 vCPU / 4 GB CX23 (the build pod hit
  memory pressure; 2 GiB swap was added on the host during acceptance). The
  docs target (2 vCPU / 4 GB) works but 8 GB is recommended for cold Rust
  builds. A control-plane restart during the first failed build left
  deployment 1 stuck in `building` until cancelled (`POST
  /api/deployments/1/cancel`), which is a deployment-reconciliation follow-up.

### Real-host follow-ups found during Siren deploy (2026-12-21)

- **Auto-generate `APP_KEY` per environment.** `docs/05` says the platform
  injects `APP_KEY` when absent, but Stratus currently only reports
  `missing_app_key` in doctor. Siren's `production` secret was patched manually
  with a generated `base64:...` key (doctor now 0 blockers / 2 info). Add
  per-environment APP_KEY generation (Laravel Rust and PHP) and a test.
- **Reconcile in-flight deployments on control-plane restart.** Deployment 1
  stayed `building` after its build Job failed and the control plane restarted;
  it required `POST /api/deployments/1/cancel` before deployment 2 could start.
  Startup reconciliation should mark orphaned `building` deployments failed (or
  resume polling their Jobs).
- **Placeholder image pod before first deploy.** Creating the `production`
  environment applied a placeholder image (`stratus/siren:main`) that stayed
  `ImagePullBackOff` until the first successful build/rollout. Do not create or
  roll the workload until a real image exists (or represent it as pending).
- **BuildKit cache reuse across build Jobs.** Deployment 2 recompiled all Rust
  crates (~17m) instead of reusing the first build's cache; verify the
  `stratus-build-cache` mount/buildkitd cache path and consider sccache. The
  2 vCPU / 4 GB host needed 2 GiB swap during the cold build; document 8 GB as
  recommended for Rust builds.
- **Deployments navigation.** Environment Show already has a Deployments
  button; `Applications/Show` now also links each environment row to
  `/environments/{slug}/deployments` (frontend change committed; live host
  needs the next control-plane image rollout to show it).
- **Remaining Siren acceptance:** verify deployment 2 push → Zot → rollout,
  app host Let's Encrypt cert and `/up`, managed Postgres/Valkey/Reverb/queue,
  preview, backup/restore, agent MCP approval/usage/webhook, then optionally
  switch from temporary `sslip.io` + placeholder ACME email to owner domain.

- **Build logs are empty while a deployment is building.** `deployment.logs`
  is only persisted after the build Job finishes (`build_job.rs` reads the pod
  logs at the end); `/api/deployments/{id}/logs` returns 404 during the build
  and the Deployments/Logs page renders blank. Add live log streaming (or a
  live Job-log fallback) and an explicit "build in progress, logs appear when
  the Job finishes" empty state; until then use
  `kubectl -n default logs job/siren-build-manual-<id> -c build -f` on the host.

### Siren deploy status after registry fixes (2026-12-21)

Deployment 2 build completed (image
`stratus-registry.stratus-system.svc.cluster.local:5000/siren:manual-2`,
digest `sha256:4e8b7508…`) after the HTTP mirror endpoint was changed from the
cluster-DNS hostname to the node NodePort (`http://49.12.105.22:30500`;
containerd on the node cannot resolve cluster DNS). Deployment 2's deploy Job
was accidentally deleted during diagnosis, so it failed at the deploy command;
`POST /api/deployments/2/retry` created deployment 3 with the prebuilt image
and succeeded in 16s; production pod became 1/1 Running, HTTP `/up` 200.
Further findings:

- **Gateway certificate namespace:** `certificates.rs` writes the cert-manager
  Certificate and gateway SNI secret in `STRATUS_NAMESPACE` (`default`), but
  the gateway Deployment/secret live in the release namespace
  (`stratus-system`), so issued certs were never mounted or rolled. Workaround
  on the live host: copied `stratus-gateway-certificates` from `default` to
  `stratus-system` and rolled the gateway; HTTPS `/up` then verified with
  Let's Encrypt. Fix: separate `STRATUS_GATEWAY_NAMESPACE` (chart sets release
  namespace) for certificate/secret/roll operations.
- **Default environment host cert not auto-issued:** after deploy the route
  existed but `tls.state=missing`; issued via
  `POST /api/routes/production.apps.49-12-105-22.sslip.io/issue` (worked:
  cert-manager `stratus-acme`, 89 days). Auto-issue on first deploy/route.
- **`APP_URL` not injected:** Laravel Rust `TrustHosts` rejected the app host
  with 400 until `APP_URL` was set. `PATCH /api/environments/production`
  staged `APP_ENV=production`, `APP_DEBUG=false`,
  `APP_URL=https://production.apps.49-12-105-22.sslip.io`; retry deployment 4
  applied staged config and succeeded. Platform should inject `APP_URL` (and
  sensible production defaults) per environment per `docs/05`.
- **Siren `/siren` 500 now means missing managed resources:** Siren tries
  Postgres at `127.0.0.1:5432` (`connection refused`); `/up` 200 and
  `/api/version` 200. Next: attach bundled Postgres (pgvector), Valkey/cache,
  queue, Reverb and set `QUEUE_CONNECTION=redis`, `CACHE_STORE=redis`,
  `SESSION_DRIVER=database`, `BROADCAST_CONNECTION=reverb`,
  `SEARCH_ENGINE=database` before final acceptance.
- **Old failed ReplicaSets linger:** placeholder pods
  (`production-5d658f5c58-rfpf6`, `production-f58956979-7b84n`) remain
  `ErrImagePull` after successful rollouts; operator/control-plane cleanup or
  reconciliation needed.

### Real-host Siren acceptance and fresh-host findings (2026-12-21, loop 856)

On the Hetzner CX23 host (`https://console.apps.49-12-105-22.sslip.io`),
managed Postgres with pgvector (`siren-db`), Valkey (`siren-cache`), a queue
worker (`siren-queue`), and managed Reverb (`production-reverb`) were attached
to `production`, with `QUEUE_CONNECTION=redis`, `CACHE_STORE=redis`,
`SESSION_DRIVER=database`, `SEARCH_ENGINE=database`, and
`BROADCAST_CONNECTION=reverb`. Deployment 6 ran migrations and succeeded;
`/siren` returned 200 with ETag + `304` on `If-None-Match` after seeding.
Siren incident declare/update, queue workflows, notification deliveries,
pgvector hybrid/semantic search, and Reverb `IncidentUpdated` broadcast through
the gateway were verified. Preview `pr-1` served HTTPS `/siren` 200 after
issuing its certificate and overriding `APP_URL`. Backup `siren-db-backup-1797853133`
created, verified (28 tables), and restored in place with incidents, updates,
deliveries, and the `vector` extension intact. Remote MCP initialize/tools,
profiles (`read` 87 / `deploy` 98 / `admin` 291), agent deployment approval,
action approval (`202` → human approve → `X-Stratus-Approval` retry → `204`,
reuse `409`), destructive `428`/dry-run/confirm gate, agent-minted token forced
to `actor=agent`, agent decision blocked (`403 agent_cannot_decide`),
token budget exhaustion (`429 budget_exhausted`), usage attribution/budgets,
and signed `approval.requested`/`approval.decided` webhooks (delivered,
`X-Stratus-Signature`, notification history) were verified.

Fresh-host findings exposed during this acceptance:

- **Critical — API/MCP auth disabled by default in the chart.** The Helm chart
  did not set `STRATUS_AUTH_REQUIRED=true`, so `/api` and `/mcp` accepted
  unauthenticated or invalid tokens; audit actor was `api`, usage metering was
  zero, and an agent token could approve deployments. Enabling auth live fixed
  all of those behaviors. Chart now defaults `STRATUS_AUTH_REQUIRED=true`.
- **Critical — operator RBAC missing HPA/PDB.** `reconcile_environment` failed
  on every pass at `horizontalpodautoscalers` get (403), so environment status
  never updated (`ready_replicas=0` in routes) and PDB creation would fail.
  Added `autoscaling/horizontalpodautoscalers` and
  `policy/poddisruptionbudgets` to the operator ClusterRole.
- **Control-plane RBAC incomplete.** Backup schedule/create failed on
  `cronjobs` get and `persistentvolumeclaims` patch; also missing pods
  delete/exec, events/namespaces, and networkpolicies. Expanded the chart
  ClusterRole accordingly.
- **Gateway certificate namespace.** Cert-manager Certificates and the gateway
  SNI secret were written in tenant `default` instead of release
  `stratus-system`; added `STRATUS_GATEWAY_NAMESPACE` (chart sets release
  namespace) for certificate/secret/roll and remote sync source.
- **Route certificates not auto-issued.** Production, preview, and Reverb hosts
  stayed `tls.state=missing` until manual issue; ACME issue could exceed the
  30s request timeout. Added background/scheduled `backfill_routes` covering
  environment/preview/Reverb hosts, kicked after deploy/preview/Reverb attach,
  and raised issue routes to 2 minutes.
- **Reverb env/routing.** Injected `REVERB_HOST`/`PUSHER_HOST` used the tenant
  namespace gateway host (404; no route) and browser `VITE_REVERB_*` used
  http/80. Env now uses the public TLS ws host by default with
  `https/443` (dev override `STRATUS_REVERB_INTERNAL_HOST`), and the Reverb CR
  hosts include the internal host only when overridden.
- **Preview `APP_URL`.** Manual preview creation inherited production
  `APP_URL` and returned 400; previews now inject `APP_URL` from the preview
  host in both manual and webhook paths.
- **Deploy command did not see staged resources.** Retrying with staged
  `resources` ran migrations without `DATABASE_URL`; deploy-command Jobs now
  merge pending resources (and org secrets) and open sealed staged env values.
- **Platform env defaults / APP_KEY.** Added platform `APP_ENV`, `APP_DEBUG`,
  `APP_URL` injection on create/rollout and per-environment `APP_KEY`
  generation into `<env>-secrets`.
- **Queue command.** Laravel Rust queue creation produced an empty command and
  the operator fallback was `./app`; now defaults to
  `/usr/local/bin/<app> queue:work --queue=<name>`.
- **Placeholder pods / stale Jobs.** Operator now skips/deletes app and queue
  workloads until a real image exists; build Jobs get TTL cleanup, cancel
  deletes the build Job, and startup recovery cancels abandoned non-terminal
  deployments (keeping approval-pending queued ones).
- **Bundled registry mirror.** Chart Service is NodePort 30500 and the
  installer mirror endpoint uses node IP:30500 (containerd cannot resolve
  cluster DNS).
- **Live build logs.** `/api/deployments/{id}/logs` and the Logs page fall back
  to the running build Job's `build` container logs and show an in-progress
  empty state.

Code/chart/installer fixes and tests were applied in loop 856; the host still
needs the next image rollout + Helm upgrade to drop the manual workarounds and
re-verify the clean acceptance.

- **Control-plane scheduler was not running in the chart.** The control-plane
  Deployment only ran the HTTP server; scheduled tasks (certificate backfill,
  approval expiry, recovery, retention, usage, alerts) had never run
  (`/api/scheduled-runs` showed all `never`). The chart now runs a `scheduler`
  sidecar container with `stratus-control-plane schedule:work` sharing the
  same env/secret/key volume as the API container.

### Clean fresh-host re-verification after loop-856 upgrade (2026-12-21)

Pushed `32721af` + `1f55b53`; CI and Images runs
`50809947759`/`50809947607` green; rebuilt `control-plane`
(`sha256:87e0065c…`) and `operator` (`sha256:ff15399e…`) images. Upgraded the
Hetzner release to chart revision 4 with `/root/stratus-values.yaml` (explicit
values: domain/console host, dashboard password, ACME `stratus-acme` HTTP-01
`stratus-acceptance@sslip.io`, pinned `main` digests, admin MCP profile) and
adopted the manually created build-cache PVC into Helm. Verified clean:

- Unauthenticated `/api/applications` and invalid-token `/mcp` return `401`;
  admin token and chart-managed MCP (`admin` profile) work; scheduler sidecar
  `2/2` Running, `/api/scheduled-runs` shows `autoscale_queues`,
  `canary_analysis`, `log_drains` succeeded, and auto backfill issued the
  preview + Reverb certs.
- Operator reconciles without RBAC errors (`ready_replicas=1`, rollout
  `complete`); control-plane RBAC backup schedule/create/verify works
  (`siren-db-backup-1797860150`, verified 28 tables) and test backups were
  deleted.
- Reattached Reverb with the new env (`ws.apps...`, `443`, `https`), auto
  issued its cert in `stratus-system`, and verified `wss://ws.apps...`
  Pusher handshake + `IncidentUpdated` event through the gateway.
- Created preview `pr-3` with no manual `APP_URL` or cert: preview env
  injected `APP_URL=https://pr-3...`, scheduler backfilled the cert, and HTTPS
  `/siren` returned `200` with valid TLS; preview deleted (`204`).
- Agent deployment approval (agent admin token approve -> `403
  agent_cannot_decide`, human approve -> deployment 11 succeeded), signed
  `approval.requested`/`approval.decided` webhooks delivered (`200`), usage
  attribution (`58` requests across admin/agent tokens), client pin (`403
  client_not_allowed` for wrong client, `200` for allowed), signed approval
  page `200`.
- Live build logs: started build deployment 12, `GET
  /api/deployments/12/logs` returned `200` with live BuildKit output while the
  build Job was running; cancel stopped and cleaned the build Job/pod.
- Doctor `0 blockers / 0 warnings / 2 info` after promoting sealed Reverb
  credentials to the environment Secret. Siren `/siren` 200, ETag/304,
  `/up` 200, `/api/version` 200, console `/up` 200 with Let's Encrypt TLS.
- Cleanup: deleted test tokens 2–6, previews, backups, webhook sink, completed
  command/backup Jobs, stale manual-workaround cert-manager Certificates and
  Secrets in `default`; kept admin token id 1 and Siren resources. Host values
  are `/root/stratus-values.yaml`; host repo at `1f55b53`.

Remaining non-blocking follow-up: verify BuildKit cache reuse on the next
full Siren build (the aborted deployment 12 only reached base-image load);
document 8 GB recommended for cold Rust builds (done in `docs/12`). The v0.1.0
tag/release remains owner-gated.

### Siren PR #1 root status page and Stratus startup-recovery hotfix (2026-12-21)

Opened Siren PR #1 (`feat/root-status-page`): the default team's status page is served at `/` (with root `/feed`, `/events`, `/incidents/{id}`, `/subscribe`, `/subscribe/sms`); explicit `/{team}` pages remain for multi-team setups. Targeted Siren tests passed locally (`status_page`, `subscriptions`, `welcome`, `content` = 17 tests); the PR's GitHub Actions jobs did not start because the private repo account hit a GitHub billing/spending-limit block, and the local full suite hit disk while linking parallel test binaries (rely on CI once billing/space is available).

While building the PR preview, the newly-added Stratus boot hook fired on every `schedule:run` child process and cancelled in-flight deployments every minute (`booted` runs for CLI commands too). Fixed in `9b25b30`: startup recovery and boot cert backfill only run for the bare HTTP server invocation; rebuilt control-plane (`sha256:3f2dceb8…`) and upgraded the Hetzner host. Built Siren branch image `siren:manual-14` via temporary environment `root-pr-build` (deleted after rollout), created preview `pr-1` (`https://pr-1.apps.49-12-105-22.sslip.io/`): root `/`, `/feed`, `/incidents/1`, `/events?once=1` all 200 with valid auto-issued TLS; `/siren` remains as the explicit team alias. Merging Siren PR #1 does not auto-deploy production; trigger a Stratus deploy afterward.


### Native PR preview builds and deploy-on-push (2026-12-21, loop 857)

Shipped the generic Stratus-native preview pipeline (not Siren-specific):

- `5bafd49`: shared `git_build` plan/backend setup, `preview_build` service that
  enqueues a normal `Deployment` (`triggered_by=preview`) for the preview
  environment, builds the PR branch/commit with the application's own runtime,
  build commands, root, repository, and registry, publishes the image to the
  `Preview` CR (old image stays live until rollout), runs deploy/readiness checks,
  records failures, and cancels/cleans prior builds. `pull_request` events
  `opened`/`reopened`/`synchronize`/`ready_for_review` build the head SHA;
  `closed` deletes the preview and derived environment. Fork PRs are ignored by
  default (`STRATUS_PREVIEW_ALLOW_FORKS` to opt in). GitHub `push` events deploy
  matching non-preview environment branches through the same
  approval/paused/lock/active checks as manual deploys
  (`STRATUS_GITHUB_DEPLOY_ON_PUSH`, default on). Preview default host is
  `pr-{n}.{STRATUS_PREVIEW_HOST_SUFFIX or STRATUS_BASE_DOMAIN}`; migration adds
  `deployment_id`/`commit_sha`/`image`/`failure_reason` to `previews`. Helm adds
  `secrets.githubWebhookSecret` and optional `secrets.githubToken`.
- `f622fca`/`3790544`: preview builds use the normal `manual-{deployment_id}`
  tag so `/api/deployments/{id}/logs` streams live BuildKit output; PR comments
  include status/commit/failure and are synced when the build finishes.
- CI run `50852275986` green, Images run `50852276027` green. Upgraded the
  Hetzner host to control-plane `sha256:1a569d52…` (operator unchanged
  `sha256:ff15399e…`), host repo `/root/stratus` at `3790544`. Configured
  GitHub webhook id `728043352` on `flakolefluk/siren` (events `pull_request` +
  `push`, JSON, 64-char HMAC secret in chart `secrets.githubWebhookSecret`);
  ping delivery returned `200`. No GitHub comment token is configured on the
  host yet, so comment posting/sync was not live-verified.
- Live verification: pushing to Siren PR #1 dispatched a signed webhook
  (`synchronize`, `200`) and created deployment 15 (`a845cad`) through the
  native build path; deployment 15 succeeded with `siren:preview-1-15`,
  preview `ready`, and served `https://pr-1.apps.49-12-105-22.sslip.io/` 200
  (`Siren Demo status`, `/feed` 200). After upgrading and pushing `d635339`,
  deployment 16 built `siren:manual-16`; `/api/deployments/16/logs` returned
  live BuildKit compiler output while the Job ran, the old preview image served
  during the build, then Preview CR/derived Deployment switched to
  `siren:manual-16` and preview became `ready` (root `/`, `/feed` 200).
  Console `/up`, production `/`, `/siren` remained 200. A temporary PR #2
  created preview `pr-2` and build Job `siren-build-manual-17`; closing it
  deleted the preview, `siren-pr-2` derived environment, and terminated/removed
  its build Job (no preview Jobs left).
- Host issue found during deployment 16: `default/stratus-build-cache` grew to
  12 GiB on a 10 GiB local-path PVC (quota not enforced by local-path), pushing
  the 38 GiB host into kubelet `DiskPressure`; pods were evicted and the
  preview rollout stalled until the cache was cleared and k3s restarted. After
  recovery deployment 16 finished `succeeded`/`ready`. BuildKit still recompiles
  the full Rust dependency graph on each preview build (~12m); cache reuse and
  cache quota enforcement remain open in `docs/10`.


### Automated GitHub webhook setup (2026-12-21, loop 858)

Made preview webhook setup automatic instead of manual:

- `da3faf3`: `POST /api/applications/{application}/previews/webhook` and
  `stratus previews-setup <application>` create or update the GitHub webhook
  through the organization's connected GitHub token using
  `GITHUB_WEBHOOK_SECRET` and `APP_URL` (override `STRATUS_WEBHOOK_URL`),
  subscribing to **Pull requests** and **Pushes**. Connecting GitHub, creating
  or updating an application repository, or picking a repo in the dashboard
  now best-effort auto-registers the webhook (idempotent, same-URL hook patched
  in place). GitHub repository matching normalizes HTTPS/SSH clone URLs to
  `owner/name`. Helm now auto-generates `GITHUB_WEBHOOK_SECRET` when
  `secrets.githubWebhookSecret` is empty and preserves it via lookup across
  upgrades. Docs updated in `docs/11`, `docs/12`, `docs/16`, `docs/17`, and the
  CLI README.
- CI run `50870557560` green, Images run `50870557594` green; upgraded Hetzner
  host to control-plane digest
  `sha256:e3847a2040401b47d64ce9153959bd6039eab9518aab9066a0e5be490b07b2a6`,
  host repo at `da3faf3`.
- Live verification: `PATCH /api/applications/siren` with the repository
  automatically updated webhook `728043352` in place (audit
  `application.preview_webhook_configured`, action `updated`); explicit
  `POST /api/applications/siren/previews/webhook` and CLI
  `stratus previews-setup siren` both returned
  `id=728043352 action=updated`; GitHub still lists exactly one webhook with
  events `pull_request` + `push`. Removed explicit
  `secrets.githubWebhookSecret` from `/root/stratus-values.yaml`, upgraded
  with Helm, confirmed the chart preserved the existing secret (sha256
  unchanged), re-ran `previews-setup`, and redelivered a webhook delivery
  (`status=OK`, HTTP `200`).


### PR preview comments enabled and verified (2026-12-21, loop 858)

Configured `secrets.githubToken` on the Hetzner host with the existing
organization GitHub PAT (`~/.config/stratus/github-token`, user
`flakolefluk`), upgraded the chart, and verified `STRATUS_GITHUB_TOKEN` is
present in `stratus-secrets` (93 chars) alongside the chart-preserved webhook
secret. Opened temporary Siren PR #3: Stratus posted
`Stratus preview: https://pr-3.apps.49-12-105-22.sslip.io` with
`Status: building · 0401341`, stored `github_comment_id=7923571645` on the
preview, and edited the same comment to `Stratus preview removed.` when the PR
was closed/deleted; preview and build Job were removed.


### BuildKit cache reuse and quota fix (2026-12-21, loop 859)

Root cause of the slow full-recompile builds: Laravel Rust apps ship
`.cargo/config.toml` with `build-dir = "{cargo-cache-home}/build/laravel-rust"`,
so compiled dependencies live under `/usr/local/cargo/build` (CARGO_HOME in
the base image), not `/workspace/target`. The generated Dockerfile cached
`/usr/local/cargo/registry`, `/usr/local/cargo/git`, and `/workspace/target`
but not `/usr/local/cargo/build`, so every source change recompiled the full
dependency graph and the build-dir ended up in the image layer.

- `25555f9`: mount `/usr/local/cargo/build` as a BuildKit cache mount; update
  the runtime spec and domain tests. Add `build.cache.maxMb` to the chart
  (`STRATUS_BUILD_CACHE_MAX_MB`, default lowered to `5000` MB), schedule the
  cache prune every six hours, and lower the control-plane fallback default.
- `e50c988`: add `[worker.oci]` GC settings to the generated
  `buildkitd.toml` capped by `STRATUS_BUILD_CACHE_MAX_MB`.
- `f08b7f2`: after each cached build run
  `buildctl-daemonless.sh prune --keep-storage <max>` so old layer snapshots
  are pruned per build while recent cache mounts stay warm.
- Live verification on Hetzner (upgraded to control-plane
  `sha256:4e530e56…`, host repo `f08b7f2`; cache PVC cleared first):
  - Cold build deployment 20: created `20:18:44Z`, build completed/started
    rollout `20:33:27Z` (~14m43s), finished `20:33:42Z`; preview ready with
    `siren:manual-20`; PR #1 comment posted.
  - Warm build deployment 21: created `21:04:09Z`, started rollout
    `21:06:16Z` (~2m7s build), finished `21:06:44Z` (~2m35s total, ~6x
    faster); preview ready with `siren:manual-21`; existing PR comment updated
    to `Status: ready · 1056583`; cache PVC ~5.9 GiB.
  - Manual prune probe (`buildctl-daemonless.sh prune --keep-storage 5000` on
    the cache PVC) reduced `6.9G` to `4.3G` while keeping the cargo cache
    mount snapshots. After `f08b7f2`, build deployment 23 (created `23:49:09Z`,
    started rollout `23:51:17Z`, finished `23:51:46Z`, `siren:manual-23`) left
    the cache at `5.5G` (under the 6000 MB limit; host override
    `build.cache.maxMb: 5000` then set and verified in `stratus-config`),
    preview `/` returned 200 (`Siren Demo status`), and PR #1 comment updated
    to `Status: ready · cdd43ca`.


### GitHub push -> production deploy live verification and docs refresh (2026-12-22, loop 860)

- Cloned production into a temporary environment `push-deploy-test`
  (`push-deploy.apps.49-12-105-22.sslip.io`, branch patched to
  `test/stratus-push-deploy`, `APP_URL` patched, secrets copied) and pushed
  empty commit `0ded916` to a new `test/stratus-push-deploy` branch. GitHub
  delivered the `push` webhook (`status=OK`, HTTP `200`); Stratus matched the
  environment and created deployment 24 for commit `0ded916`, built
  `siren:manual-24`, and rolled it out (`succeeded`, rollout `complete`).
  `https://push-deploy.apps.49-12-105-22.sslip.io/up` and `/` both returned
  `200`. The build was cold because the six-hourly cache safety prune had just
  run at 00:00 UTC with the cache over the new 5000 MB limit; after the build
  the per-build prune left the cache at ~4.4 GiB (under limit).
- Cleanup: `DELETE /api/environments/push-deploy-test` returned `204`; deleted
  the remote/local test branch. Verified only `production` and `siren-pr-1`
  environments remain, with no push-deploy pods/services/deployments/certs/
  secrets and no build Jobs; node `DiskPressure=False`, host root ~6.5 GiB
  free.
- Docs housekeeping: refreshed `docs/10-feature-gap-inventory.md` (snapshot
  loop 859, real-host acceptance/MCP marked Done, remaining v0.1 gate is owner
  release approval, blocked table trimmed) and the UI note in
  `docs/23-launch-checklist.md`.


### v0.1.0 release published (2026-12-22, loop 861)

- Prepared release commit `82a0acf` (v0.1.0 release notes, regenerated
  CHANGELOG, install/release docs), CI run `50943943739` green, annotated tag
  `v0.1.0` pushed. Release workflow run `50945452319` completed **success**:
  validated the tag, built/signed/attested/scanned all five multi-arch runtime
  images, published and signed the Helm chart `0.1.0`, verified base images,
  assembled and verified the release bundle, and published GitHub Release
  `v0.1.0` at
  `https://github.com/flakolefluk/stratus/releases/tag/v0.1.0`
  (`Stratus 0.1.0`, 7 assets: `release-manifest.json`, `sbom.cdx.json`,
  `secret-scan.json`, `SHA256SUMS`, `stratus-0.1.0-release.tar.gz`,
  `stratus-0.1.0.tgz`, `stratus-docs-0.1.0.tar.gz`).
- Downloaded the release assets and ran
  `python3 scripts/verify-release.py --expect-version 0.1.0 --expect-tag v0.1.0
  --expect-commit 82a0acf21004a1f7183de381740a96a6c11e8865
  stratus-0.1.0-release.tar.gz`: verified manifest, `SHA256SUMS`, bundle (6
  files), SBOM (779 components), secret scan clean over 762 files. GHCR
  `0.1.0` tags match the manifest digests:
  - control-plane `sha256:5422549a13e91b0fd22f63d4c044becc1324b772211b0bd32d53ca77b033b089`
  - operator `sha256:0565979e8e0c98033e3cb17269de710191958ef189810d51055993b8529b8f78`
  - gateway `sha256:c68c640cb5a394ced27496b94e41430d1440f1fcd68d101a5cd410d6c3389ac0`
  - wake-proxy `sha256:482415fcf4212512e2d46d96a31a4258e22dffd5e9e4b39e1e3ea75dfda1e880`
  - mcp `sha256:ed162c9e9f3f54540c04fe9a9c7b6efb36a9048afb6254b49e7403584e4aaeeb`
  - chart `sha256:3cacd41488683225e0a55ada9a4f8926f82b94eff5777982080a17fa7cc8ecd8`
- `STRATUS_CHART_VERSION=0.1.0 STRATUS_IMAGE_TAG=0.1.0 make ghcr-rehearsal`
  passed after fixing the rehearsal script for the auth-required chart default
  and release-tag cosign identity: chart and five image signatures verified
  keyless, chart installed pinned by digest, operator/wake-proxy smoke pods
  started, console `/up` 200, `/api/health` 200
  (`{"status":"ok","database":true,"organizations":0,"version":"0.1.0"}`),
  gateway 404 for unknown host, cleanup removed release/namespace/database.
  (The first rehearsal attempt failed on `/api/health` 401 because the chart
  now requires auth by default; the rehearsal script now disables the bearer
  gate only for its throwaway local smoke install and auto-selects the
  release workflow identity for semver releases.)

### Published v0.1.0 -> v0.2 upgrade rehearsal (2026-12-22, loop 862)

- `scripts/rehearse-upgrade.sh` now defaults to
  `STRATUS_UPGRADE_V01_SOURCE=published`: resolves the published
  `oci://ghcr.io/flakolefluk/stratus/charts/stratus:0.1.0` OCI chart digest and
  the five digest-pinned release images, verifies their keyless signatures with
  the release-tag workflow identity, installs the chart pinned by digest,
  renders explicit external Postgres/Valkey values with auth disabled only for
  the probe, and retags the pulled v0.1.0 control-plane/gateway/wake-proxy
  images as `v0.2` for the upgrade phase. `STRATUS_UPGRADE_V01_SOURCE=local`
  keeps the old repo-chart/local-image path.
- Live run on kind (`./scripts/rehearse-upgrade.sh`, zero test/operator
  rebuilds):
  - verified chart `sha256:3cacd414…` and all five images (`control-plane
    5422549a…`, `operator 0565979e…`, `gateway c68c640c…`, `wake-proxy
    482415fc…`, `mcp ed162c9e…`);
  - v0.1.0 fresh install: `100 migrations ran.`, health/org/app/token/org
    secret/keys verified, audit rows 3;
  - backup 113,962 bytes sha256 `edc4223a…`; restore into
    `stratus_upgrade_restore` matched 49 public tables and row counts;
  - phase A (0.2.0 chart copy, no pending migrations): `No pending migrations
    found.`, pod image `stratus/control-plane:v0.2`, data/keys unchanged,
    rollback restored the published digest image;
  - phase B (simulated pending `2027_02_26_000000_add_edge_namespace_to_clusters_table`):
    `1 migration ran.`, column recreated, data/keys unchanged, rollback left
    the migrated schema in place;
  - cleanup removed release, namespace, both databases, and `v0.2` retags.
- Added offline `scripts/test-upgrade-rehearsal.py` (stubbed kubectl/helm/
  docker/curl/cosign) covering published digest verification, digest-pinned
  values, retagging, rollback output, cleanup, signature-skip mode, local
  source mode, and invalid source rejection; wired into `scripts/ci-local.sh`
  and `.github/workflows/ci.yml`. Docs 20/23/28 updated.

## Roadmap and gap-inventory refresh (2026-12-22, loop 863)

- **Docs-only loop.** Refreshed `docs/31-roadmap.md` after the `v0.1.0`
  release and the published-chart upgrade rehearsal: v0.1 now records the
  2026-12-22 release (tag, Release workflow, GitHub Release assets, offline
  bundle verification, GHCR digest match, `make ghcr-rehearsal`), real-host
  acceptance, supply chain, and optional follow-ups; v0.2 marks multi-arch
  images/digest pinning, bundled Zot/BuildKit install path, control-plane
  Postgres backup/restore + sealing-key rotation drill, per-application
  approval webhooks, environment compute attribution, and the kind upgrade
  rehearsal done, and records HA + second-host upgrade rehearsal as blocked
  and the v0.2.0 release as owner-approval-gated.
- Aligned `docs/10-feature-gap-inventory.md` to loop 863: `v0.1.0` marked
  released, real-host status and resolved list updated, the tag/Release row
  marked done with release evidence, v0.2 scope updated, the blocked table now
  lists the v0.2.0 release and second-host/HA blockers instead of the
  completed v0.1.0 tag, and the suggested order starts with v0.2.0 release
  prep.
- Verification: `make docs-check` passed (`test-docs-site.py` 5 tests OK;
  `docs-site.py --check` reports the current page/link counts and
  deterministic archive). No source, service, or cluster changes. Live stack
  unchanged: 6 default pods, 0 Jobs, `/up` 200, `/api/health` 401/200
  (`{"status":"ok","database":true,"organizations":1,"version":"0.1.0"}`),
  staging HTTP/HTTPS 200, disk ~5.2 GiB free on `/`. Next candidate: none
  unblocked beyond owner/environment-gated work (`v0.2.0` release approval,
  second host/HA, domain/DNS, upstream Reverb presence, fresh-host PHP
  validation).

## v0.2.0 release preparation (2026-12-22, loop 864)

- Bumped first-party versions/default image tags to `0.2.0` across Cargo
  manifests/locks, CLI/MCP/control-plane, OpenAPI + Rust/TS client metadata,
  Helm charts/values/README, k3s installer, and release/install/rehearsal
  tests. `scripts/rehearse-upgrade.sh` derives its target chart version
  (`STRATUS_UPGRADE_V02_VERSION`, default `0.2.0`).
- Added v0.2.0 release notes, refreshed install/upgrade/publishing docs, and
  regenerated `CHANGELOG.md`. CI `50965350608` green on `0daff6d`; the
  published v0.1.0 → 0.2.0 upgrade rehearsal passed live on kind with
  cosign-verified published chart/images, backup/restore, no-op migration +
  rollback, and simulated pending migration + forward-only rollback.
- Commits `cefcf63` (Prepare v0.2.0 release), `0daff6d` (test tag fix),
  `c0219bd` (handoff docs). No `v0.2.0` tag/Release created yet.

## Second-host upgrade rehearsal on a real Hetzner host (2026-12-22, loop 865)

- Added `scripts/rehearse-upgrade-host.sh` (`make upgrade-rehearsal-host`) for
  a fresh Linux host with k3s: installs CNPG/cert-manager if missing, downloads
  the published v0.1.0 release manifest, verifies the release chart + five
  images keyless on the host, installs the published chart with bundled CNPG
  Postgres + Valkey, seeds an organization/application/token/org secret, backs
  up and restores the database, upgrades to the repository `0.2.0` chart
  pinned to v0.2 image digests (default v0.1 digests; override with
  `STRATUS_UPGRADE_V02_*_DIGEST` and verify main signatures), checks the
  migrate init container no-op and rollback, then simulates one pending
  migration and verifies forward-only rollback. Shell syntax check wired into
  `scripts/ci-local.sh` and CI.
- Provisioned temporary Hetzner cpx22 `stratus-upgrade-probe` (fsn1,
  Ubuntu 24.04.5, 2 vCPU / 4 GB / 80 GB, IPv4 `167.233.19.98`), installed k3s
  v1.37.4+k3s1 (`pod-max-pids=512`), helm, cosign, and cloned `main` at
  `8a0053a`.
- Live run: v0.1.0 published chart digest `sha256:3cacd414…` + images
  control-plane `5422549a…`, operator `0565979e…`, gateway `c68c640c…`,
  wake-proxy `482415fc…`, mcp `ed162c9e…`; v0.2 chart from the repository
  `0.2.0` with main images at `cefcf63` (control-plane `67a81576…`, gateway
  `ca90d816…`, wake-proxy `9611a6e2…`). All release and main keyless
  signatures verified on the host.
  - Fresh v0.1.0 install: `100 migrations ran.`, org/app/token/org secret
    seeded, audit rows 3, keys checksummed.
  - Backup 113,960 bytes sha256 `330d4df5…`; restore into `stratus_restore`
    matched 49 public tables and row counts.
  - Phase A (no pending migrations): `No pending migrations found.`, pod image
    switched to the main control-plane digest, data/keys/org secret unchanged,
    rollback restored the v0.1.0 digest.
  - Phase B (simulated pending
    `2027_02_26_000000_add_edge_namespace_to_clusters_table`): `1 migration
    ran.`, column recreated, rollback left the migrated schema in place.
  - Cleanup removed the release and namespace; the temporary host was deleted
    after the run.
- The first attempt failed before install because helm did not have
  `KUBECONFIG` exported in the non-interactive shell; the script now defaults
  to `/etc/rancher/k3s/k3s.yaml` when present.

## Operator leader election, HA chart plumbing, and multi-node/HA validation (2026-12-22, loop 866)

- Code (`8a0053a`): operator Lease-based leader election
  (`coordination.k8s.io/v1` Lease `<release>-operator` in the release
  namespace; `POD_NAME`/`POD_NAMESPACE`, `STRATUS_OPERATOR_LEADER_ELECTION`
  default on, 15s lease / 5s renew / 2s retry, graceful controller shutdown on
  loss, opt-out via `STRATUS_OPERATOR_LEADER_ELECTION=false`; 8 new unit
  tests). Chart adds lease RBAC/env, `operator.leaderElection`,
  `postgres.instances` (CNPG), HA docs, and chart-check coverage. The
  control-plane schedule (43 tasks) uses `schedule.use_cache("database")` +
  `.name(...).on_one_runner().without_overlapping()` so scheduler sidecars
  across replicas run each due task once per minute.
- Provisioned a temporary 3-node k3s v1.37.4+k3s1 embedded-etcd HA cluster on
  Hetzner cpx22 fsn1 servers: `stratus-upgrade-probe` (`167.233.19.98`,
  control-plane/etcd), `stratus-ha-node-1` (`2.28.97.246`), and
  `stratus-ha-node-2` (`5.75.231.159`); firewall allowed
  6443/2379/2380/10250/8472 between nodes. Deployed chart `0.2.0` with main
  images at `8a0053a` (control-plane `904f3dbf…`, operator `1c757f90…`,
  gateway `ca90d816…`, wake-proxy `9611a6e2…`, mcp `e9757d44…`),
  `postgres.instances=3`, control-plane/gateway/operator/mcp replicas=2,
  PDBs, and topology spread. Installed control-plane replicas=1 for the
  initial migration, then upgraded to 2 with a no-op migrate.
- Verified:
  - CNPG 3/3 instances spread one per node; operator 2 replicas with lease
    `stratus-operator` (one leader, one standby); PDBs present; `schedule:list
    --json` reported 43/43 tasks with `on_one_server: true`; `cache` and
    `cache_locks` tables present.
  - Leader failover: deleting the leader pod moved the lease to the
    replacement pod after 47s (30s pod termination grace + 15s lease;
    `leaseTransitions=2`) and the new leader reconciled a new Cache CR
    (`ha-probe-cache2` Deployment/Service ready); abrupt force-delete moved
    leadership in 14s (`leaseTransitions=3`) and reconciled existing caches.
  - Postgres failover: deleting primary `stratus-postgres-1` promoted
    `stratus-postgres-2`; `/api/health` 200
    (`{"status":"ok","database":true,"organizations":1,"version":"0.2.0"}`),
    org/app/token/org secret and 100 migrations intact; the old pod was
    recreated (CNPG `terminationGracePeriodSeconds=1800`).
  - Node failure: stopped k3s on `stratus-ha-node-2`; API stayed 200 via the
    remaining server/control-plane; taint eviction rescheduled
    control-plane/gateway/operator pods (5m toleration) and the CNPG operator
    pod was rescheduled. Deleting primary `stratus-postgres-2` while node2 was
    down promoted the sole surviving replica `stratus-postgres-1`; API/data/org
    secret stayed healthy. Restarted node2, cleaned stale terminating pods, and
    the cluster returned to 3 Ready nodes and CNPG 3/3. Scaled
    `cnpg-controller-manager` to 2 replicas (lease `db9c8771.cnpg.io`, 2 pods)
    for operator HA. A replacement control-plane pod whose migrate init
    container hit the DB outage stayed in `Init:Error` backoff; deleting the
    pod recovered it in 2s while the existing control-plane pod kept serving.
  - Cleanup: deleted all three temporary servers, both temporary firewalls,
    and the temporary rules added to the acceptance firewall; verified only
    `stratus-acceptance` server/firewall/Primary IPs remain and no
    volumes/snapshots/networks exist. Acceptance host unchanged and healthy
    (console/Siren production/preview 200).

## v0.2.0 release published (2026-12-22, loop 867)

- Tagged `v0.2.0` (annotated) on `9157f9d2bde111e7e24082b2d9793656213ad245`
  and pushed; Release workflow run **51055278907** completed success
  (validate tag, five multi-arch image builds/publishes, signed chart
  publish, GitHub Release).
- GitHub Release `https://github.com/flakolefluk/stratus/releases/tag/v0.2.0`
  published with 7 assets (`Stratus 0.2.0`, not draft/prerelease).
- Downloaded the release bundle to `/tmp/stratus-release-v0.2.0` and ran
  `scripts/verify-release.py --expect-version 0.2.0 --expect-tag v0.2.0
  --expect-commit 9157f9d2…`: manifest, `SHA256SUMS`, and bundle validated
  (SBOM 779 components, secret scan clean over 765 files, 6 bundle files).
- GHCR `0.2.0` tags match the manifest digests:
  - control-plane `sha256:c5ae33d0dfe5f153ce95adab112be20374ea117a47cd3c49d877d537a61f1b18`
  - operator `sha256:b8d865d8cbd7f2b4d840863e63479c382125b6ae1599be51a762b7a45ec2c843`
  - gateway `sha256:a2aa432b90386e277daeb1b4bef26b30d4e6ebbc1fc241494444c0a60e26d4a7`
  - wake-proxy `sha256:eec23c5a4fab7436cb24fdef495a219c901651ffef417430d4738eb56eca82ca`
  - mcp `sha256:316c909f1a461f9b11c7d684f1538c504e68ade15516e1d73061dc2b4e9501cf`
  - chart `sha256:1b777ff22c598db21cc87d061baa2196c266c2d85b40ae596daf170fc3c5fe3f`
- `make ghcr-rehearsal` passed for chart 0.2.0 and images 0.2.0: chart and
  all five image keyless signatures verified with the release-tag identity,
  digest-pinned chart installed in throwaway kind namespace, every pod image
  digest-pinned, operator/wake-proxy smoke pods started, console `/up` 200,
  `/api/health` 200 `{"status":"ok","database":true,"organizations":0,
  "version":"0.2.0"}`, gateway 404 for unknown host, cleanup removed release/
  namespace/database. SBOM attestations verified keyless for chart and
  control-plane with the `release.yml@refs/tags/v0.2.0` identity.
- The Hetzner acceptance host was not touched; it still runs the verified
  pre-release acceptance build (`f08b7f2` digest) and Siren production/preview.

## Fresh-host PHP/Laravel acceptance on published v0.2.0 (2026-12-22, loop 868)

Provisioned a temporary Hetzner cpx32 `stratus-php-probe` (fsn1, Ubuntu
24.04.5, 4 vCPU / 8 GB / 160 GB, IPv4 `5.75.231.159`) with a temporary
firewall (SSH owner IP + public 80/443), installed k3s v1.37.4+k3s1
(`pod-max-pids=512`, bundled Zot containerd mirror), Helm 3.22.2, and cosign
3.1.7. Verified the published v0.2.0 OCI chart (`sha256:1b777ff2…`) and all
five release images keyless on the host with the release-tag identity, then
installed the chart pinned by digest with all five image digests from the
v0.2.0 release manifest, ACME HTTP-01 (`stratus-acme`, ingressClass traefik),
bundled CNPG/Valkey/Zot/BuildKit.

**Fresh v0.2.0 install:** 8 pods Running (`buildkit`, `control-plane`,
`gateway`, `mcp`, `operator`, `postgres-1`, `registry`, `valkey-0`), console
`Certificate` Ready with **Let's Encrypt** TLS, public
`https://console.apps.5-75-231-159.sslip.io/up` 200 (`ssl_verify_result=0`),
`/api/health` 401 without a token and 200
`{"status":"ok","database":true,"organizations":0,"version":"0.2.0"}` with
the bootstrap admin token (`POST /api/tokens` while the token table was
empty). **Finding:** `helm upgrade --install --wait` timed out after 10m
(release status `pending-install`) because the tenant
`default/stratus-build-cache` PVC is `WaitForFirstConsumer` and stays Pending
until the first build Job mounts it; all workloads were healthy. Re-running
`helm upgrade` without `--wait` marked the release deployed (revision 2).

**PHP/Laravel acceptance:** created org `php-acceptance`, app
`php-acceptance` (`runtime=php-laravel`, repository `flakolefluk/stratus`,
branch `main`, `root_directory=deploy/images/php/fixtures/stock-laravel`).
Build plan resolved `FROM ghcr.io/flakolefluk/stratus/php:8.6-fpm-trixie`,
deploy `php artisan migrate --force`, `config_cache=false`. Created managed
Postgres `php-acceptance-db` (1 GiB), managed Valkey `php-acceptance-cache`
(256 MB), environment `production` on
`php-acceptance.apps.5-75-231-159.sslip.io` (512 MiB, scheduler enabled,
resources `[php-acceptance-db, php-acceptance-cache]`, env `APP_ENV`,
`APP_DEBUG=false`, `FIXTURE_RELEASE`, `QUEUE_CONNECTION=redis`,
`CACHE_STORE=redis`, `SESSION_DRIVER=database`, `PHP_VERSION=8.6`,
`PHP_RUNTIME=fpm`, `LOG_CHANNEL=stderr`, `HORIZON_MAX_PROCESSES=1`, auto
`APP_KEY`), and Horizon queue `php-acceptance-queue` (`command=["php","artisan","horizon"]`,
1..2 workers). Doctor: 0 blockers / 1 warning (`local_filesystem`) / 3 info;
runtime summary `php-laravel`, PHP 8.6, FPM, deploy/health/schedule/queue
defaults correct.

- **Finding — build-time `.env` quoting:** first deploy failed
  `build_failed` in 31s: with `APP_NAME=PHP Acceptance` the generated
  Dockerfile wrote `'APP_NAME=PHP Acceptance'` to `/workspace/.env`, and
  Composer's post-autoload `php artisan package:discover` failed with
  `Failed to parse dotenv file. Encountered unexpected whitespace at [PHP
  Acceptance]`. Workaround: `APP_NAME=PHPAcceptance`; deploy 2 succeeded in
  65s (`php-acceptance:manual-2`, digest `sha256:a4241765…`). Fix needed:
  quote/escape build-time `.env` values in the generated PHP Dockerfile.
- **Public app TLS:** `Certificate` issued by Let's Encrypt in ~27s; public
  `https://php-acceptance.apps.5-75-231-159.sslip.io/up` 200
  (`ssl_verify_result=0`), `/` 200, `/fixture` 200:
  `{"framework":"laravel","laravel":"13.48.0","php":"8.6.1","release":"realhost-v1","app_env":"production","app_debug":false,"config_cached":true,"db_ok":true,"migrations":4,"events":["scheduler"],"failed_jobs":0,"queue_connection":"redis","horizon":true,"storage_writable":true}`.
  Deployment logs (`GET /api/deployments/2/logs`) and environment logs
  (`GET /api/environments/production/logs`) returned 200
  (`php-entrypoint: rendered 27 environment value(s) into /workspace/.env`).
- **Scheduler:** `scheduleWakeTimes=["* * * * *"]`, `schedule_next_wake_at`
  set, CronJob `production-scheduler` on image `manual-2`, scheduled Job
  Complete, event `scheduler` recorded.
- **Horizon/queue/failed jobs:** `php artisan fixture:queue --name
  realhost-job` processed (`events` includes `realhost-job`);
  `fixture:fail --name realhost-fail` produced `failed_jobs=1`.
  **Finding:** `GET /api/environments/production/failed-jobs` returned 503
  `failed to upgrade to a WebSocket connection: failed to switch protocol:
  403 Forbidden`; adding a temporary `get` on `pods/exec` to the control-plane
  ClusterRole changed it to 400 Bad Request (managed DB pods run two
  containers `postgres`+`exporter` while `AttachParams` omits the container,
  and WebSocket exec RBAC needs checking on Kubernetes 1.37). Retried via
  command `php artisan queue:retry all` → event `realhost-fail-retried`,
  `failed_jobs=0`. Fix needed: set the exec container and align
  `pods/exec` RBAC.
- **Zero-downtime FPM redeploy + rollback:** deploy 3 (`FIXTURE_RELEASE=realhost-v2`)
  succeeded in 57s with **62/62** `/up` samples 200; `/fixture` reported
  `release=realhost-v2`. Rollback to release 2 (deployment 4) succeeded in
  12s; `/fixture` reported `release=realhost-v1`.
- **Octane:** updated env `PHP_RUNTIME=octane`, `OCTANE_WORKERS=7`; doctor
  reported `server=octane`, `octane_workers=7` (`override`); deploy 5
  succeeded in 80s with **85/85** `/up` samples 200; pod log
  `php-entrypoint: octane workers=7 (override)` / `INFO Server running`;
  `/fixture` reported `release=realhost-octane-v3`.
- **Scale-to-zero:** patched the Environment CR (`scheduler=false`,
  `replicas=0`, `scaleToZero=true`, `sleepTimeoutSeconds=5`; API `replicas`
  is staged for the next deploy, so used the same direct CR patch as loop
  801); 0 pods, then the first `/up` returned 200 in **11.82s**, pod ready 1,
  `/fixture` still Octane; restored.
- **Preview:** created preview PR #1 (branch `main`, `database_branch=true`,
  host `pr-1.apps.5-75-231-159.sslip.io`, `FIXTURE_RELEASE=preview-pr-1`):
  auto-built/deployed deployment 6 in 24s, status `ready`, derived env
  `php-acceptance-pr-1`, Let's Encrypt host `/up` 200, `/fixture` reported
  `release=preview-pr-1` with main DB events; a preview-only event stayed in
  the branch (production did not see it); database refresh created
  `stratus_pr_1_1797946152039` and dropped the previous branch with events
  reset; deleting the preview returned 204, host 404, derived env/pod gone,
  branch drop Job Complete.
- **Reverb injection:** attached `production-reverb` on
  `ws.apps.5-75-231-159.sslip.io`; Reverb CR/Deployment/Service created and
  production pod env had all 12 `REVERB_*`/`PUSHER_*` values. The stock
  Laravel fixture has no `laravel/reverb` package, so the Reverb process pod
  was not ready; detached cleanly. PHP Reverb E2E remains verified on kind
  (loops 794/795/820).
- **Usage/logs:** `GET /api/usage/environments` returned the production row
  and boundary metadata; deployment and environment log endpoints returned
  200.

**Cleanup:** deleted app `php-acceptance` (204; cascade removed environments,
resources, queue, preview/reverb, secrets; only completed command/branch pods
remained on the throwaway host), deleted the temporary server and firewall,
and verified only `stratus-acceptance` server/firewall/Primary IPs remain and
no volumes/snapshots/networks exist. Acceptance host unchanged and healthy
(console/Siren production/preview 200).

**Follow-ups from this acceptance (before v0.3 support):** quote/escape
build-time `.env` values; fix failed-jobs exec container + `pods/exec` RBAC;
document or fix `helm --wait` with the `WaitForFirstConsumer` build-cache PVC;
refresh stale `docs/30` support-matrix statuses. Remaining v0.3 scope after
these fixes: cost-model refinements and audit/usage export/retention tiers.

## Fix fresh-host PHP acceptance findings (2026-12-22, loop 869)

- **Build-time `.env` quoting:** `crates/domain/src/build.rs` now double-quotes
  every build-time `.env` value (escaping `\` and `"`) before writing the
  temporary `.env`, so values with spaces/quotes (for example
  `APP_NAME="PHP Acceptance"`) parse in Laravel's dotenv loader and Composer's
  post-autoload `artisan package:discover` succeeds. Updated the Dockerfile
  snapshot and control-plane build-plan test (now uses `APP_NAME=Acme Corp`);
  domain tests 64, control-plane tests 387.
- **Failed-jobs exec container + RBAC:** `apps/control-plane/src/services/failed_jobs.rs`
  now picks the database/cache container (`postgres`, `mysql`, `valkey`,
  `redis`, else the first container) for pod exec, skipping the managed
  exporter sidecar; the same selection is used for Redis push. Added unit test
  `exec_container_skips_managed_metrics_sidecars`. Chart control-plane
  ClusterRole now grants `pods/exec` `get` in addition to `create` (WebSocket
  exec on Kubernetes 1.37); `chart-check.sh` asserts both.
- **`helm --wait` and the build-cache PVC:** `deploy/helm/stratus/templates/build-cache.yaml`
  now creates the tenant `stratus-build-cache` PVC as a `pre-install` hook with
  `helm.sh/resource-policy: keep`, so Helm's readiness wait does not block on
  the `WaitForFirstConsumer` PVC; the claim persists across upgrades and
  uninstalls (delete manually to drop the cache). Verified with a minimal chart
  on kind: `helm install --wait` and `helm upgrade --wait` both complete while
  the PVC remains Pending until first use; chart-check asserts the annotations.
  Updated `docs/12` note.
- Verification: `cargo fmt --check`, domain clippy/tests (64), control-plane
  clippy/tests (387), `scripts/chart-check.sh`, and docs checks; no live
  Hetzner host was re-provisioned (the acceptance host was deleted in loop
  868).

## Cost model, scaled exports, and retention tiers (2026-12-22, loop 870)

- **Cost model:** new `services/pricing.rs` reads micro-USD rates for API
  requests (`STRATUS_API_COST_MICROS_PER_1K_REQUESTS`), compute
  (`..._COMPUTE_COST_MICROS_PER_REPLICA_HOUR`), scheduler
  (`..._SCHEDULER_COST_MICROS_PER_HOUR`), queue
  (`..._QUEUE_COST_MICROS_PER_WORKER_HOUR`), database
  (`..._DATABASE_COST_MICROS_PER_GIB_HOUR`), and cache
  (`..._CACHE_COST_MICROS_PER_MIB_HOUR`). `UsageTotal`, `UsageReport`, and
  `ApplicationUsage` expose `price_micros`/`cost_micros`; per-environment
  compute/API costs and totals are included; dashboard Usage page, CLI
  `usage`, CSV exports, OpenAPI, and the Rust client carry the new fields.
  Invoices remain optional/out of scope.
- **Exports at scale:** `exports:run` and the daily export task now write both
  usage and audit CSVs for every organization with an `export_bucket`
  (`exports/organizations/<slug>/{usage,audit}/<date>.csv`) in addition to the
  platform bucket. Audit exports page through events in batches (no 100k cap),
  stream rows to a temp file, and `S3Target::put_file` switches to S3
  multipart uploads above 8 MiB. Organization export audit metadata and the
  dashboard history include the audit key and event count.
- **Retention tiers:** organizations gain `retention_tier`
  (`standard` 30d, `extended` 90d, `compliance` 365d) and
  `usage_retention_days` (migration `2027_03_21_000000_add_retention_tier_to_organizations_table`).
  Effective audit/usage windows are the explicit override, else tier, else
  platform default, capped by `STRATUS_AUDIT_RETENTION_MAX_DAYS` /
  `STRATUS_USAGE_RETENTION_MAX_DAYS` (365). Scheduled pruning is tier-aware
  (`services/retention.rs`); retention preview includes usage counts and
  effective windows; API, dashboard, CLI, MCP, and docs expose the fields.
- **Verification:** `cargo fmt --check`, control-plane clippy/tests (401 passed,
  including pricing, retention-tier, export CSV, and multipart upload tests),
  CLI/MCP/API-client checks, `npm run types:check`, docs-check, and
  chart-check.
- **Acceptance host refresh (item 4):** backed up the control-plane database
  to `/root/stratus-backup-20261222T152311Z.sql` and Helm values to
  `/root/stratus-values.yaml.bak-loop870`; upgraded `stratus-acceptance`
  (`stratus-system`, revision 15) from the pre-release `f08b7f2` build to the
  published `stratus-0.2.0` OCI chart (`sha256:1b777ff2…`) with the five
  v0.2.0 digest-pinned images; updated `/root/stratus-values.yaml` to the same
  digests; webhook secret hash unchanged; pods healthy (control-plane +
  scheduler sidecar, operator leader Lease, gateway, MCP, Postgres, Valkey,
  registry, BuildKit); console `/up` 200, API `/api/health` version `0.2.0`,
  Siren production `/`, `/feed`, `/up` 200, merged PR #1 preview gone (404).
  Root free ~8.7 GiB. Additional adapters and the upstream Reverb Redis
  prototype were not started.

## v0.3.0 release and acceptance host upgrade (2026-12-22, loop 871)

- **Release prep:** bumped first-party versions/default image tags to `0.3.0`
  across Cargo manifests/locks, CLI/MCP/control-plane, OpenAPI + Rust client,
  Helm charts/values/READMEs, k3s installer, dashboard fallback, and release/
  install/rehearsal tests; added v0.3.0 release notes and v0.3 upgrade notes
  (retention-tier migration), refreshed docs, and regenerated `CHANGELOG.md`.
  CI `51098346272` green on `43803db8` (after regenerating the Rust API client
  to match the new OpenAPI schema).
- **Release published:** annotated tag `v0.3.0` on
  `43803db8e531cc54ed5f07c8713eca9d3b85c960`; Release workflow `51100214893`
  success; GitHub Release `https://github.com/flakolefluk/stratus/releases/tag/v0.3.0`
  (`Stratus 0.3.0`, 7 assets, not draft/prerelease). Downloaded the bundle to
  `/tmp/stratus-release-v0.3.0`; `scripts/verify-release.py --expect-version
  0.3.0 --expect-tag v0.3.0 --expect-commit 43803db8…` passed (manifest,
  SHA256SUMS, bundle 6 files, SBOM 779 components, secret scan clean over 768
  files). GHCR `0.3.0` digests match the manifest: chart `206e47c5…`,
  control-plane `9941a61d…`, operator `c5386772…`, gateway `b5589425…`,
  wake-proxy `ed99de5d…`, mcp `88b1d8a2…`; base images `rust` `67152a1b…`,
  `php-8.5-fpm` `ae7e55df…`, `php-8.5-octane` `6db0333d…`, `php-8.6-fpm`
  `b6417d8b…`, `php-8.6-octane` `52ed3bd3…`.
- **Acceptance host upgrade:** backed up the control-plane DB to
  `/root/stratus-backup-20261222T154710Z.sql` (sha256 `b94c40d9…`) and values
  to `/root/stratus-values.yaml.bak-v030`; updated `/root/stratus-values.yaml`
  to v0.3.0 digests and ran `helm upgrade` to the published chart `0.3.0`
  (pulled digest `206e47c5…`, revision 16). Migration init applied the new
  organization columns (`retention_tier`, `usage_retention_days`); pods healthy
  (control-plane + scheduler sidecar, operator leader Lease on the new pod,
  gateway, MCP, Postgres, Valkey, registry, BuildKit); webhook secret hash
  unchanged (`ad3c3a4e…`); data preserved (1 application, 1 environment, 13
  deployments, 0 previews, 149 audit rows, 1 API token); production still runs
  `siren:manual-25`; console `/up` 200, `/api/health` version `0.3.0`, Siren
  `/`, `/feed`, `/up` 200; host root ~13 GiB free.
- **Follow-ups:** v0.4 is not defined; blocked items remain upstream Reverb
  Redis presence, public DNS-01 credentials, real-cloud metadata denial,
  Terraform provider release/listing, and time-gated vulnerability exceptions.

## Laravel Go runtime plan for v0.4 (2026-12-22, loop 872)

- Owner enabled Laravel Go as the v0.4 third runtime. Added
  `docs/adr/0013-laravel-go-runtime-order.md` and
  `docs/39-laravel-go-runtime-plan.md`: compatibility contract (runtime id
  `laravel-go`, Go 1.27+, Node 24/26, single binary + `public/`/`storage/`,
  `migrate --force`, `/up`, `queue:work`, `schedule:run`/`schedule:list`,
  `reverb:start`), 12 loop-sized phases (0 runtime abstraction through 11
  docs/release prep), first-loop instructions, and risks/decisions.
- Refreshed `docs/31` (v0.4 roadmap), `docs/10` (v0.4 row/order), `docs/30`
  (Laravel Go planned v0.4), README roadmap, and `docs/08` handoff. No code
  shipped; Phase 0 is the next candidate.

## Laravel Go runtime Phase 0 abstraction (2026-12-22, loop 873)

- **Runtime value and spec:** added `RuntimeKind::LaravelGo` (`laravel-go`) to
  `crates/domain/src/runtime.rs` (parse/ALL/unsupported message) and
  `packages/runtime-specs/laravel-go.yaml` (Go 1.27, Node 24/26, Go base image,
  `/up`, migrate, queue/schedule/reverb contracts, `base_image_manifest_key: go`).
- **Build-plan seam:** `BuildRuntime::LaravelGo` + `BuildSpec::laravel_go` with
  an initial single-stage Go Dockerfile (`ghcr.io/flakolefluk/stratus/go:1.27-trixie`,
  npm cache, `CGO_ENABLED=0 go build -o /usr/local/bin/app .`, runtime env
  `APP_ENV`/`APP_DEBUG`/`SERVER_HOST`/`SERVER_PORT`/`APP_BASE_PATH`), runtime
  build-plan dispatch, `STRATUS_BUILD_BASE_IMAGE_GO` local/private override, and
  release-manifest key `go` (manifest entries arrive in Phase 1).
- **Detection and validation:** GitHub detection fetches `go.mod` and accepts
  `go.laravel.com` (and legacy `github.com/laravel/go-framework`) as
  `laravel-go`; plain Go stays unsupported with `go.mod does not require
  go.laravel.com`. Create/update/import manifests accept `laravel-go` and
  reject unknown runtimes with 422 listing all three runtimes.
- **Doctor and surfaces:** `diagnose_for("laravel-go", facts)` runs initial Go
  rules (debug, missing `APP_KEY` with `./app key:generate --show`, sqlite,
  server host, replica-local cache/session/queue/filesystem, secret-in-spec,
  Reverb log guidance, queue/schedule guidance, trusted proxies). Runtime
  summary/defaults use `/usr/local/bin/app` for deploy, queue, scheduler, and
  Reverb; OpenAPI enums, CLI/MCP runtime inputs, and dashboard runtime
  labels/select include Laravel Go.
- **Verification:** `cargo fmt --check`; domain tests **66**; control-plane
  tests **407** (including Go runtime, build-plan, detection, doctor, and
  runtime summary tests); CLI 6, MCP 7; `npm run types:check` and
  `npm run build`; docs-check/chart-check. Rebuilt the control-plane release
  binary via `scripts/build-watchdog.py` on
  `/Volumes/PortableSSD/stratus-release-target` (2m18s), restarted detached,
  and applied two pending dev-DB migrations (`2027_03_20` previews,
  `2027_03_21` organization retention tier). Live kind API probes on throwaway
  `loop873-go` (deleted 204): create returned `runtime=laravel-go`; build-plan
  returned `binary=app`, `binary_path=/usr/local/bin/app`,
  `base_image=ghcr.io/flakolefluk/stratus/go:1.27-trixie`,
  `deploy_command=/usr/local/bin/app migrate --force`, Go Dockerfile; invalid
  runtime `node` returned 422 listing `laravel-rust, php-laravel, laravel-go`;
  update round-trip php-laravel -> laravel-go 200; export runtime
  `laravel-go`; import preview with laravel-go manifest 200 and unknown
  runtime 422; environment doctor returned `runtime=laravel-go`,
  `/usr/local/bin/app` schedule/queue/deploy commands and Go checks
  (`local_filesystem`, `queue_schedule_guidance`, `trust_proxies`). Cleanup:
  app deleted 204, default stack healthy (health 200, staging HTTP/HTTPS 200),
  disk ~5.0 GiB free on `/`.

## Laravel Go runtime Phase 1 base image (2026-12-22, loop 874)

- **Image:** added `deploy/images/go/Dockerfile` (multi-stage: `golang:1.27-trixie`
  builder with NodeSource Node 26 and npm 12.2.3; `debian:trixie-slim` runtime
  with ca-certificates/tzdata/git, copied Go + Node toolchain, npm/npx symlinks,
  non-root 1000:1000, `/workspace/{public,storage}`, `GOTOOLCHAIN=local`,
  `GOCACHE=/tmp/go-build`, `CGO_ENABLED=0`), `deploy/images/go/README.md`, and
  `deploy/images/go/fixtures/expected-images.json`.
- **Local/image automation:** `scripts/build-go-image.sh` (build, `--push`,
  `--load-kind`, `--node`, Go 1.27 validation, `STRATUS_BUILD_BASE_IMAGE_GO`
  hint); Images workflow `go-base` / `go:1.27` selector with build args,
  native amd64/arm64 builds, multi-arch publish, SBOM/secret scan, keyless
  sign/attest, Trivy + vuln gate; release manifest base-image key `go` wired
  through `scripts/assemble-release.sh`, `scripts/verify-release.py`,
  `scripts/release-dry-run.sh`, `scripts/test-release-publishing.py`,
  `scripts/test-verify-release.py`, `scripts/test-release-dry-run.py`, and the
  control-plane manifest pin parser (six keys, `go` resolves
  `go:1.27-trixie`); `scripts/test-go-image.py` snapshot checks plus
  `ci-local.sh`/`ci.yml` wiring; docs 20/30/31/38/39 updated.
- **Verification:** built image (`go1.27.5`, Node `v26.15.1`, npm `12.2.3`,
  `uid=1000 app`); a mounted smoke Go app compiled with `CGO_ENABLED=0` and
  served `/up` 200; `scripts/build-go-image.sh --push --load-kind` pushed
  `127.0.0.1:5050/stratus/go:1.27-trixie` (`sha256:697e7b681685…`, 612 MB) and
  loaded it into kind; throwaway `loop874-go-smoke` pod on
  `host.docker.internal:5050/stratus/go:1.27-trixie` printed `uid=1000(app)`,
  Go 1.27.5, Node 26.15.1, npm 12.2.3, then deleted. Offline checks:
  `test-go-image.py`, `test-verify-release.py`, `test-release-publishing.py`,
  `test-release-dry-run.py`, `test-secret-scan.py`, `check-action-pins.py`
  (97 references), `make docs-check`, `cargo fmt --check`, control-plane lib
  tests **407**. Rebuilt the release control plane via
  `scripts/build-watchdog.py` on `/Volumes/PortableSSD/stratus-release-target`
  (74 s), restarted detached, and live-checked a 6-entry manifest pin on
  throwaway `loop874-go`: `GET /api/applications/loop874-go/build-plan` 200
  with `base_image=127.0.0.1:5050/stratus/go:1.27-trixie@sha256:6666…` and Go
  Dockerfile; app deleted 204, control plane restarted without the manifest
  env, temp manifest removed. Default stack healthy (health 200, staging
  HTTP/HTTPS 200, 6 default pods, 0 Jobs/CronJobs), Zot catalog includes
  `stratus/go`, disk **2.6 GiB** free on `/` (SSD targets reused).

## Laravel Go runtime Phase 2 build plan + Dockerfile (2026-12-22, loop 875)

- **Domain build plan/Dockerfile:** `crates/domain/src/build.rs` now renders a
  multi-stage Laravel Go Dockerfile: `AS build` stage with
  `COPY --chown=1000:1000`, Go module/build and npm cache mounts
  (`/go/pkg/mod`, `/tmp/go-build`, `/home/app/.npm`, all `uid=1000,gid=1000`),
  optional `npm_token` BuildKit secret, temporary non-secret build `.env`
  (Vite/build env, cleaned before commit), the existing package.json/lockfile/
  scripts.build-gated npm step, and `CGO_ENABLED=0 go build -o app .`;
  `AS runtime` stage copies only `/workspace/app` -> `/usr/local/bin/app`,
  `/workspace/public`, and `/workspace/storage` from the build stage. The
  base-image `ENV`/non-root contracts are unchanged. `BuildSpec` gains
  `go_cache`; `packages/runtime-specs/laravel-go.yaml` and
  `deploy/images/go/README.md` use the effective cache paths and build output.
- **Control plane:** `services/build.rs` applies `non_secret_build_env` to
  Laravel Go plans (same secret filter as PHP), exposes `npm_token` in
  `build_secrets`, and keeps `STRATUS_BUILD_BASE_IMAGE_GO` + 6-key manifest
  pin dispatch; deploy and preview scheduling collect the environment's
  build env for Go as well as PHP (the existing secret out-of-band path
  resolves `NPM_TOKEN`). New Go Dockerfile snapshots
  (`go-dockerfile.txt`, `go-dockerfile-build-env.txt`) and build-plan tests
  in domain and control plane.
- **Verification:** domain tests **69**, control-plane lib tests **408**,
  `cargo fmt --check`, `scripts/test-go-image.py`; a real `docker build` of the
  generated Dockerfile against a throwaway Go+Vite-like app (from the build-env
  snapshot with local Zot base) compiled and ran as uid 1000: `/up` 200,
  `/` returned `built:Probe O'Reilly` from the Vite-style build step, and the
  final image omitted source/.env/build script. Rebuilt the release control
  plane via `scripts/build-watchdog.py` on
  `/Volumes/PortableSSD/stratus-release-target` (80.8 s), restarted detached
  with `STRATUS_BUILD_BASE_IMAGE_GO=host.docker.internal:5050/stratus/go:1.27-trixie`.
  Live kind probe on throwaway `loop875-go` (`laravel-go`) + env
  `loop875-prod` (`VITE_APP_NAME`, `APP_URL`, secret `APP_KEY`/`DATABASE_URL`/
  `NPM_TOKEN`): `GET /api/applications/loop875-go/build-plan?environment=loop875-prod`
  returned 200 with local Go base image, `/usr/local/bin/app` binary/deploy
  command, `build_secrets=["npm_token"]`, non-secret `build_env` (no
  `APP_KEY`/`DATABASE_URL`/`NPM_TOKEN`), and the multi-stage Dockerfile with
  cache/secret mounts, build `.env`, `go build -o app .` and runtime
  binary/public/storage copies; app deleted 204. Stack healthy (health 200,
  staging HTTP/HTTPS 200, 18 Running pods, 0 Jobs/CronJobs), disk **2.4 GiB**
  free on `/`, Zot kept local Go tag.

## Laravel Go runtime Phase 3 deploy lifecycle wiring (2026-12-22, loop 876)

Shipped `docs/39` Phase 3:

- **Runtime env defaults:** `services::environments::runtime_env_defaults`
  keeps the shared platform defaults (`APP_ENV=production`, `APP_DEBUG=false`,
  `APP_URL`) and adds Laravel Go's `APP_BASE_PATH=/workspace`,
  `SERVER_HOST=0.0.0.0`, `SERVER_PORT=8080`, plus an explicit empty
  `DB_CONNECTION` default. Laravel Go reads `DB_CONNECTION` as a named
  connection lookup while resource secrets emit the Laravel PHP `pgsql`/`mysql`
  value; the empty default keeps Go on the embedded `DATABASE_URL` and remains
  overridable. Environment creation, preview creation/webhooks, and deploy
  rollout (including older environments) all use the runtime-aware defaults.
- **`APP_KEY` lifecycle:** environments continue to get an auto-generated
  `APP_KEY` at creation; `build::resolve_go_app_key` mirrors the PHP preflight
  and returns **422** with `./app key:generate --show` guidance from
  `POST /environments/{env}/deploy` before enqueueing when the key is absent
  from applied/pending env and injected `envFrom` secrets. The Go doctor
  `missing_app_key` blocker reuses `GO_MISSING_APP_KEY_MESSAGE` and the shared
  `envFrom` secret check. Deploy no longer silently generates a key for Go.
- **Resource env aliases:** managed/external/preview `DATABASE_URL`/
  `REDIS_URL`/`DB_*`/`REDIS_*` helpers already serve Go; live verified external
  database and cache secrets expose both the URL and Laravel aliases, while
  explicit `QUEUE_CONNECTION`, `CACHE_STORE`, `SESSION_DRIVER`, and
  `BROADCAST_CONNECTION` environment values are preserved.
- **Verification:** domain tests **69**, control-plane **410** (+3),
  `cargo fmt --check`; rebuilt the release control plane via
  `scripts/build-watchdog.py` on `/Volumes/PortableSSD/stratus-release-target`
  (3.9 s incremental), restarted detached. Live kind probe on throwaway
  `loop876-go` (`laravel-go`) + `loop876-prod`:
  - `POST /api/applications` returned `runtime=laravel-go`; environment create
    generated secret key `APP_KEY` and the Environment CR carried
    `APP_ENV=production`, `APP_DEBUG=false`, `APP_URL`, `APP_BASE_PATH=/workspace`,
    `SERVER_HOST=0.0.0.0`, `SERVER_PORT=8080`, `DB_CONNECTION=""`, plus explicit
    `QUEUE_CONNECTION=redis`, `CACHE_STORE=redis`, `SESSION_DRIVER=database`,
    `BROADCAST_CONNECTION=log`.
  - After deleting the `APP_KEY` secret, doctor returned `blockers` with
    `missing_app_key` (`./app key:generate --show`) and deploy returned **422**
    with no deployment row; restoring `APP_KEY` via `PUT /variables` staged it,
    cleared the doctor blocker, and deploy reached commit-validation **422**.
  - Doctor runtime summary reported `laravel-go` with
    `/usr/local/bin/app migrate --force`, `queue:work --queue=<name>`,
    `schedule:run`, and `/up`.
  - External database `loop876-extdb` secret emitted `DATABASE_URL` +
    `DB_CONNECTION=pgsql`, `DB_HOST/PORT/DATABASE/USERNAME/PASSWORD`; external
    cache `loop876-extcache` emitted `REDIS_URL` +
    `REDIS_HOST/PORT/PASSWORD/DB/CACHE_DB` (`2`/`2`).
  - Cleanup: `DELETE /api/applications/loop876-go` **204**; app/env/secrets/CRs
    removed, apps `[siren]`, 6 Running pods, 0 Jobs/CronJobs, health 200,
    staging HTTP/HTTPS 200, disk **2.5 GiB** free on `/`.

## Laravel Go runtime Phase 4 — fixture, live build/deploy, rollback, wake (loop 877)

Shipped `docs/39` Phase 4:

- **Committed fixture:** `deploy/images/go/fixtures/laravel-go-app` pins
  `go.laravel.com v0.5.0` with `go.sum`; `GET /up`, `GET /` (release text),
  `GET /fixture` (JSON: Go/framework versions, release, app env/debug/URL,
  queue/cache/session config, scheduler description, DB ok, migrations,
  fixture events, failed jobs), `GET /api/version`; framework migrations for
  cache/jobs/sessions plus `fixture_events`; `fixture:heartbeat` command
  scheduled every minute; SQLite-backed feature tests (`tests.New` appends
  `sqlite.Driver` only in tests; production bootstrap registers Postgres only).
  `scripts/test-go-image.py` snapshot-checks the fixture, routes, migrations,
  schedule, tests, and docs; `deploy/images/go/README.md` and fixture README
  document it.
- **Live kind verification:** throwaway app `loop877-go` (`laravel-go`,
  `git://host.docker.internal:9418/laravel-go-fixture.git`, commit `af65ef4`)
  with external `loop877-db` (Postgres `loop877_go` on `stratus-postgres`) and
  `loop877-cache` (Valkey db 6), environment `loop877-prod`
  (`loop877.siren.local`, `FIXTURE_RELEASE=v1`, `QUEUE_CONNECTION=redis`,
  `CACHE_STORE=redis`, `SESSION_DRIVER=database`, `memory_limit=256Mi`):
  - In-cluster build deployed `host.docker.internal:5050/loop877-go:manual-415`
    (deployment **415** succeeded, default deploy command
    `/usr/local/bin/app migrate --force` ran 4 migrations: cache, cache_locks,
    jobs/failed_jobs/job_batches/job_batch_jobs, sessions, migrations,
    fixture_events); pod logged `Server running at http://[::]:8080`,
    `/api/deployments/415/logs` 200 with build log.
  - Gateway HTTP and HTTPS `/up` 200; `/` `laravel-go fixture release=v1`;
    `/fixture` 200 `{framework: laravel-go, laravel: 0.5.0, go: go1.27.5,
    release: v1, app_env: production, app_debug: false,
    app_url: https://loop877.siren.local, queue_connection: redis,
    cache_store: redis, session_driver: database, scheduler:
    fixture:heartbeat every minute, db_ok: true, migrations: 4, events: [],
    failed_jobs: 0}`; `/api/version` `{go: go1.27.5, laravel: 0.5.0}`.
  - Zero-downtime v1→v2: staged `FIXTURE_RELEASE=v2` -> deployment **416**
    succeeded; continuous gateway poll recorded 496 `release=v1` 200 responses
    then 17 `release=v2` 200 responses with zero non-200 responses; `/fixture`
    reported `release=v2`, `db_ok=true`, migrations 4.
  - Rollback: `POST /api/environments/loop877-prod/rollback {"release":415}`
    queued deployment **417** (image `manual-415`), succeeded; poll recorded 53
    `release=v2` then 9 `release=v1` 200 responses with zero non-200; `/fixture`
    healthy.
  - Scale-to-zero: PATCH `scale_to_zero=true`, `sleep_timeout_seconds=30`;
    operator scaled Deployment to 0 replicas/pods after idle; first `/up`
    returned 200 in **13s**, pod Ready, `/fixture` healthy (`release=v1`,
    `db_ok=true`).
  - Cleanup: `DELETE /api/applications/loop877-go` **204** (CR/env/secrets
    removed), `loop877_go` database dropped, Valkey db 6 flushed, Zot
    `loop877-go` manifests deleted (catalog back to `[siren, stratus/buildkit,
    stratus/go, stratus/php, stratus/rust]`), node fixture images removed, git
    daemon stopped, temp dirs/module caches removed; 6 default pods, 0
    Jobs/CronJobs, health 200, staging HTTP/HTTPS 200. Node disk recovered from
    full during the first failed build (SQLite test dependency was moved
    test-only; `crictl rmi --prune` reclaimed ~2 GiB); host disk **5.4 GiB**
    free on `/`, kind node **4.8 GiB** free.
- **Tests:** fixture `go test ./...` (4 feature tests) and `go vet`; control
  plane unchanged (410); `scripts/test-go-image.py`, docs-check. Next: Phase 5
  queues and workers (`docs/39`).

## Laravel Go runtime Phase 5 — queues, workers, failed jobs, restart (loop 878)

Shipped `docs/39` Phase 5:

- **Control plane:** `services/runtime_commands.rs` adds
  `queue_restart_command` (Go `/usr/local/bin/app queue:restart`, PHP
  `php artisan queue:restart`, Rust `None`); `jobs/deploy.rs` and
  `services/deployment.rs` run it as a best-effort one-shot Job after rollout
  and after a failed-health rollback (failure logs a warning, never fails the
  deploy). Go failed jobs: `FailedJobs::retry_go`/`retry_all_go` look up the
  row's UUID (`job_id`) and exec `/usr/local/bin/app queue:retry <job_id>` in a
  running environment app pod (label `stratus.dev/environment=<env>`, container
  chosen by `exec_container` so sidecars are skipped); the handler routes
  `laravel-go` retries there without requiring `REDIS_URL` (database/Redis/SQS
  connections all go through the framework). Redis queue purge deletes
  Laravel Go's `:delayed`/`:reserved`/`:payloads`/`:attempts`/`:notify`
  companion keys along with the list.
- **Fixture:** `jobs/fixture_jobs.go` (`RecordFixtureEvent`,
  `FailFixtureEvent` fails once and records `<event>-retried` on retry),
  registered in `bootstrap/app.go`; `GET /fixture/queue?event=&sleep=` and
  `GET /fixture/fail?event=` dispatch them (GET so CSRF middleware does not
  block fixture probes); SQLite feature tests cover queued processing,
  failure recording, `queue:retry all`, and the retried event.
- **Live kind verification:** throwaway `loop878-go` (`laravel-go`, local git
  daemon commit `867e369`) with **managed** `loop878-db` (Postgres 1 GiB) and
  `loop878-cache` (Valkey 128 MB), env `loop878-prod`
  (`loop878.siren.local`, `QUEUE_CONNECTION=redis`, `CACHE_STORE=redis`,
  `SESSION_DRIVER=database`, `FIXTURE_RELEASE=v1`, 256Mi) and queue
  `loop878-workers`:
  - Deployment **420** succeeded (`host.docker.internal:5050/loop878-go:manual-420`,
    4 migrations); `/up` 200; `/fixture` reported `queue_connection=redis`,
    `cache_store=redis`, `session_driver=database`, `db_ok=true`, `failed_jobs=0`.
  - Queue create defaulted to `["/usr/local/bin/app","queue:work","--queue=default"]`;
    worker pod ran and `GET /fixture/queue?event=queue-v1` was processed to
    `events:["queue-v1"]`.
  - `GET /fixture/fail?event=fail-v1` produced `failed_jobs=1`;
    `GET /api/environments/loop878-prod/failed-jobs` listed the UUID row and
    error; `POST .../failed-jobs/1/retry` returned
    `{"retried":1,"job_id":"01a29ecf-0fe6-76f3-8318-7c911b956373","queue":"default"}`;
    worker processed `fail-v1-retried` and `failed_jobs` returned to 0.
  - `POST .../failed-jobs/retry-all` with two failures returned
    `{"retried":2,"failed":0,"errors":[]}` and both retried events landed.
  - `GET /api/queues/loop878-workers/depth` reported 2 pending slow jobs;
    `POST .../purge` purged the pending job and depth returned 0; processed
    events were `["queue-v1","fail-v1","fail-v1-retried","slow-1","slow-2"]`.
  - Deploy **420** also exercised `queue:restart`: the existing worker pod
    restarted (restart count 1) right after deploy success while its
    Deployment image was still the previous release, then the operator rolled
    it to the new image.
  - Cleanup: `DELETE /api/applications/loop878-go` **204** (no loop878 pods,
    Jobs, CRs, PVCs, or secrets); Zot `loop878-go` manifests deleted (catalog
    back to `[siren, stratus/buildkit, stratus/go, stratus/php, stratus/rust]`);
    node fixture images removed; git daemon stopped; temp repo/caches removed;
    6 default pods, 0 Jobs/CronJobs, apps `[siren]`, health 200, staging
    HTTP/HTTPS 200, disk **5.5 GiB** free on `/`.
- **Tests:** control plane **413** (+3: queue restart commands, Go retry
  command, Go purge companion keys), `cargo fmt --check`; fixture
  `go test ./...` (6 feature tests); `scripts/test-go-image.py`; docs-check.
  Next: Phase 6 scheduler and wake capture (`docs/39`).

## Laravel Go runtime Phase 6 — scheduler and wake capture (loop 879)

Shipped `docs/39` Phase 6:

- **Domain parser:** `parse_schedule_list` now extracts `"expression"` values
  from Laravel Go `schedule:list --json` (the verified `go.laravel.com v0.5.0`
  shape: array of objects with `expression`, `command`, `description`,
  `next_due_date`, `next_due_date_human`, `timezone`, `has_mutex`,
  `repeat_seconds`, `environments`, `on_one_server`), tolerates console
  warning prefixes, dedupes/validates expressions, and falls back to the PHP
  text-table/plain-row parser when no JSON expressions are present.
- **Control plane:** `runtime_commands::schedule_capture_command` selects
  `php artisan schedule:list` for PHP and `/usr/local/bin/app schedule:list
  --json` for Laravel Go (Rust returns `None`); deploy capture runs for PHP and
  Go, patches `spec.scheduleWakeTimes`, and remains best-effort. Go doctor
  guidance now names `UseCache("database")` + `CACHE_STORE=database` for
  `OnOneRunner`/`WithoutOverlapping`.
- **Fixture:** added `TestScheduleRunRunsHeartbeat` (SQLite feature test that
  `schedule:run` records a heartbeat event); `scripts/test-go-image.py`
  snapshot-checks it; fixture and Go-base READMEs updated.
- **Live kind verification:** throwaway `loop879-go` (`laravel-go`, local git
  daemon commit `b507d38`) with external `loop879-db` (Postgres `loop879_go` on
  `stratus-postgres`), env `loop879-prod` (`loop879.siren.local`,
  `QUEUE_CONNECTION=database`, `CACHE_STORE=database`, `SESSION_DRIVER=database`,
  `FIXTURE_RELEASE=v1`, `scheduler: true`, 256Mi):
  - Deployment **421** succeeded (`host.docker.internal:5050/loop879-go:manual-421`,
    4 migrations); control-plane log `captured schedule wake times
    deployment_id=421 environment="loop879-prod" count=1`; Environment CR
    stored `scheduleWakeTimes: ["* * * * *"]`, `schedulerCommand:
    ["/usr/local/bin/app","schedule:run"]`; `GET /api/environments/loop879-prod/status`
    returned `schedule_wake_times: ["* * * * *"]`, count 1, and
    `schedule_next_wake_at: "2026-12-22T17:44:00Z"`.
  - Gateway `/up` 200 and `/fixture` reported framework `laravel-go`, laravel
    `0.5.0`, go `go1.27.5`, `queue_connection=database`,
    `cache_store=database`, `session_driver=database`, `db_ok=true`,
    migrations 4, events `["heartbeat"]` from the scheduler CronJob
    (`loop879-prod-scheduler-29966023` Complete) running
    `["/usr/local/bin/app","schedule:run"]` on `* * * * *`.
  - `POST /api/environments/loop879-prod/schedule` returned
    `/usr/local/bin/app schedule:list`; command Job log printed
    `fixture:heartbeat  * * * * *  2026-12-22 17:44:00`.
  - Patching the CR to `scaleToZero: true, replicas: 0` woke the sleeping Go
    environment at the due captured UTC cron (`spec.replicas=1`, deployment
    1/1 ready, operator log `waking sleeping environment for scheduled task
    environment=loop879-prod`).
  - Cleanup: `DELETE /api/applications/loop879-go` **204**; `loop879_go`
    dropped; Zot `loop879-go` manifest deleted (catalog back to `[siren,
    stratus/buildkit, stratus/go, stratus/php, stratus/rust]`); node fixture
    image removed; git daemon stopped; temp repo/Go caches removed; 6 default
    pods, 0 Jobs/CronJobs, apps `[siren]`, health 200, staging HTTP/HTTPS 200,
    disk **6.2 GiB** free on `/`.
- **Tests:** domain **70** (+1 JSON/warning parser test), control plane **414**
  (+1 Go/Rust deploy capture dispatch), fixture `go test ./...` (7 feature
  tests), `scripts/test-go-image.py`, docs-check. Next: Phase 7 doctor rules +
  runtime summary (`docs/39`).

## Laravel Go runtime Phase 7 — doctor rules and runtime summary (loop 880)

Shipped `docs/39` Phase 7:

- **Go version resolution:** `build::normalize_go_version` /
  `resolve_go_version` accept `1.27` and patch versions (`1.27.5` -> `1.27`),
  default to `1.27`, and reject unsupported `GO_VERSION` values with **422**
  on build-plan and deploy preflight; `BuildRuntime::laravel_go_with` carries
  the resolved base tag.
- **Go doctor rules:** blockers for `APP_DEBUG=true` in production-like
  environments, missing `APP_KEY`, unsupported `GO_VERSION`/`go.mod` `go`
  directive, and `DB_CONNECTION=sqlite`; warnings for `SERVER_HOST` not
  `0.0.0.0`, `CACHE_STORE=memory` with the scheduler enabled
  (`OnOneRunner`/`WithoutOverlapping` locks), replica-local cache/session/
  database queue state, local filesystem uploads, `BROADCAST_CONNECTION=log`
  with Reverb attached, missing `go.sum`/`package-lock.json`, missing
  `go.laravel.com` (or legacy `github.com/laravel/go-framework`) dependency,
  missing `go` directive, and sensitive values in the spec; info guidance for
  Go build steps (`npm ci`/`npm run build`/`CGO_ENABLED=0 go build`), queue/
  schedule commands, and trusted proxies. `repository_facts` now fetches
  `go.mod` alongside `composer.json`.
- **Runtime summary:** `RuntimeSummary.go_version` is populated for Laravel Go
  (null for Rust/PHP) and surfaced in the API/OpenAPI, generated Rust client,
  dashboard Runtime panel, CLI `doctor` (`go=1.27`), and MCP
  `environment_doctor`.
- **Negative fixtures:** `deploy/images/go/fixtures/negative/unsupported-app`
  (Go 1.24, no `go.laravel.com`, no `go.sum`/`package-lock.json`) and
  `incomplete-app` (Go 1.27 + `go.laravel.com`, missing lockfiles), asserted
  by `scripts/test-go-image.py`.
- **Live kind verification:** throwaway `loop880-go` (`laravel-go`) with
  `loop880-prod` (`CACHE_STORE=memory`, `GO_VERSION=1.22`,
  `FILESYSTEM_DISK=local`, `scheduler: true`):
  - Doctor returned **blockers** (1 blocker / 2 warnings / 3 info) with
    `unsupported_go_version` (`GO_VERSION=1.22 ... use 1.27`),
    `memory_cache_scheduler_locks`, and `local_filesystem`.
  - `GET /api/applications/loop880-go/build-plan?environment=loop880-prod`
    and `POST /api/environments/loop880-prod/deploy` both returned **422**
    `Go version \`1.22\` is not available in the base image matrix; use 1.27`.
  - After patching to `CACHE_STORE=database`, `FILESYSTEM_DISK=s3`,
    `scheduler=false`, doctor returned **ok** (0/0/3) and runtime summary
    `go_version: "1.27"` with `/usr/local/bin/app` schedule/queue/deploy
    commands and Go worker sizing text.
  - `loop880-clean`: build-plan returned
    `ghcr.io/flakolefluk/stratus/go:1.27-trixie`; CLI doctor printed
    `runtime=laravel-go | go=1.27 | schedule=/usr/local/bin/app schedule:run |
    queue=/usr/local/bin/app queue:work --queue=<name>` and status `ok`.
  - `loop880-pinned` (`GO_VERSION=1.27.5`, `CACHE_STORE=memory`,
    `scheduler: true`): doctor normalized `go_version: "1.27"` with the
    `memory_cache_scheduler_locks` warning; build-plan returned the same
    `go:1.27-trixie` base image.
  - Cleanup: `DELETE /api/applications/loop880-go` **204**; apps `[siren]`,
    6 default pods, 0 Jobs/CronJobs, health 200, staging HTTP/HTTPS 200, disk
    **6.2 GiB** free on `/`.
- **Tests/checks:** domain **70**, control-plane **418** (+4: Go version
  build plan, Go version/memory lock doctor, Go repository rules, negative
  fixtures), `cargo fmt --check`, `scripts/test-go-image.py`,
  `npm run types:check` + `npm run build`, `make docs-check`. Next: Phase 8
  previews and database branches (`docs/39`).

## Laravel Go runtime Phase 8 — previews and database branches (loop 881)

- **Runtime-aware branch env:** added `sync_database_aliases_for_runtime` and
  `preview_branches::apply_branch_database` (used by preview create and DB
  refresh) so Laravel Go keeps `DB_CONNECTION` empty while pointing at the
  branch `DATABASE_URL` + `DB_*` aliases (prevents the PHP `pgsql` connection
  value from failing Go's named-connection lookup; explicit app overrides are
  preserved). PHP/Rust behavior unchanged.
- **Fixture:** `GET /fixture/record?event=<name>` inserts a fixture event
  directly for preview branch isolation checks; test + snapshot check added.
- **Live kind proof:** throwaway `loop881-go` (`laravel-go`, local git daemon
  with `main` `8078a90` and `preview-branch` `f7ed73a`), external Postgres
  `loop881_go` attached as `loop881-db`, environment `loop881-prod`
  (`loop881.siren.local`, 256Mi, `FIXTURE_RELEASE=main-v1`), deploy 422
  succeeded; `POST /api/applications/loop881-go/previews` PR 1
  (`database_branch=true`, `environment=loop881-prod`, host
  `pr-1.loop881.siren.local`):
  - branch Job copied `loop881_go` -> `loop881_go_pr_1`; Preview CR/derived
    Environment env had `DB_CONNECTION=""`, branch `DATABASE_URL`/`DB_DATABASE`,
    `DB_*` aliases, resources `["loop881-db"]`; inherited secret
    `loop881-go-pr-1-secrets` carried `APP_KEY` annotation `["APP_KEY"]`.
  - preview deploy 423 succeeded from `preview-branch`; `/up` 200, `/` showed
    `release=preview-pr-1 branch=preview`, `/fixture` `db_ok=true`,
    migrations 4, events `["main-seed"]` copied from main.
  - `/fixture/record?event=preview-only` wrote only the branch (preview
    `["main-seed","preview-only"]`, main `["main-seed"]`).
  - `POST /api/previews/86/database/refresh` created
    `loop881_go_pr_1_1797962779782` from main (`main-seed`, `main-seed-2`),
    dropped the old branch, updated Preview/derived env; pod rolled and
    `/fixture` showed `db_ok=true`, `["main-seed","main-seed-2"]`.
  - `DELETE /api/previews/86` 204: drop Job removed the branch DB, Preview +
    derived Environment/secret gone, host 404, previews `[]`.
  - Signed GitHub webhook flow (`pull_request` opened PR 2, no preview image
    override, `preview_database_branch=true`): preview 87 built natively from
    `preview-branch` (deployment 424), branch `loop881_go_pr_2`, host
    `pr-2.siren.local` `/up` 200 with inherited `release=main-v1`,
    `branch=preview`, copied events; `closed` webhook deleted preview/branch.
  - Cleanup: app 204, `loop881_go` dropped, no loop881 CRs/Jobs/PVCs/secrets,
    Zot `loop881-go` manifests deleted (catalog `[siren, stratus/buildkit,
    stratus/go, stratus/php, stratus/rust]`), node images pruned, git daemon
    stopped, temp files removed; 6 default pods, 0 Jobs/CronJobs, health 200,
    staging HTTP/HTTPS 200, disk **5.0 GiB** free `/`.
- **Tests:** domain **73** (+3 preview alias runtime tests), control-plane
  **419** (+1 branch env), Go fixture `go test ./...` 8, `test-go-image.py`,
  `cargo fmt --check`. Control plane rebuilt via watchdog on SSD (75.5 s),
  restarted detached. Next: Phase 9 Reverb/WebSockets (`docs/39`).

## Laravel Go runtime Phase 9 — managed Reverb and WebSockets (2026-12-22, loop 882)

Shipped `docs/39` Phase 9:

- **Control plane:** `reverb_command` resolves `/usr/local/bin/app reverb:start`
  for `laravel-go` (`services/reverb.rs` test added); `attach` injects all 17
  `BROADCAST_CONNECTION`/`REVERB_*`/`VITE_REVERB_*`/`PUSHER_*` variables and
  includes `STRATUS_REVERB_INTERNAL_HOST` in the CR `hosts` when set.
- **Fixture:** `/fixture` reports `reverb_aliases` (17 keys),
  `reverb_configured`, `reverb_host`, `reverb_scheme`, `pusher_host`, and
  `broadcast_connection`; `GET /fixture/broadcast?event=<name>&channel=<name>&message=<text>`
  publishes immediately through the configured broadcaster
  (`broadcast.SendNow`, `private-` channel prefix supported);
  `routes/channels.go` authorizes the private channel `fixture.demo` at
  `POST /broadcasting/auth` (and refuses other rooms); bootstrap wires
  `Routes.Channels`. Fixture SQLite feature tests cover the aliases,
  immediate publish, and private channel authorization; fixture/Go-base
  READMEs and `scripts/test-go-image.py` updated.
- **Live kind proof:** throwaway app `loop882-go` (`laravel-go`, local git
  daemon commit `1120da0` at `git://host.docker.internal:9418/laravel-go-fixture.git`)
  with external Postgres `loop882_go` attached as `loop882-db` and environment
  `loop882-prod` (`loop882.siren.local`, 256Mi, `FIXTURE_RELEASE=reverb-v1`,
  `QUEUE_CONNECTION/CACHE_STORE/SESSION_DRIVER=database`):
  - Deployment 425 succeeded (`host.docker.internal:5050/loop882-go:manual-425`);
    `/up` 200; `/fixture` before attach had `reverb_configured: false` with all
    17 `reverb_aliases` false, `db_ok: true`, migrations 4.
  - Control plane restarted with
    `STRATUS_REVERB_INTERNAL_HOST=stratus-gateway.default.svc.cluster.local`;
    `POST /api/environments/loop882-prod/reverb` (`host=ws.loop882-prod.siren.local`,
    `allowed_origins=127.0.0.1,loop882.siren.local`) returned 200
    (`ready_replicas: 1`). The Reverb CR command was
    `["/usr/local/bin/app","reverb:start"]`, env had `APP_ENV`,
    `REVERB_APP_ID/KEY/SECRET`, `REVERB_SERVER_HOST=0.0.0.0`,
    `REVERB_SERVER_PORT=8080`, `REVERB_APP_ALLOWED_ORIGINS`, and hosts
    `["ws.loop882-prod.siren.local","stratus-gateway.default.svc.cluster.local"]`;
    the Reverb pod ran 1/1 with log `Reverb running at ws://[::]:8080`.
  - The app pod rolled with all 17 Reverb variables; `/fixture` reported
    `reverb_configured: true`, all aliases true, `reverb_host`/`pusher_host`
    `stratus-gateway.default.svc.cluster.local`, `reverb_scheme: http`,
    `broadcast_connection: reverb`.
  - WebSocket probe through gateway `127.0.0.1:18084` (Host
    `ws.loop882-prod.siren.local`, path `/app/<key>?protocol=7`, Origin
    `http://127.0.0.1`): `101 Switching Protocols` with valid accept header,
    `pusher:connection_established` (`socket_id: 80165989.3`), public channel
    `fixture` subscribed (`pusher_internal:subscription_succeeded`),
    `pusher:ping` -> `pusher:pong`; `POST /broadcasting/auth` on the app host
    with `Sec-Fetch-Site: same-origin` returned a signed grant for
    `private-fixture.demo` (403 for `private-fixture.other`), private channel
    subscribed; `GET /fixture/broadcast?event=fixture.updated&channel=fixture&message=hello-fanout`
    returned 200 and the socket received `fixture.updated`; `GET
    /fixture/broadcast?event=fixture.private&channel=private-fixture.demo&message=secret-fanout`
    returned 200 and the socket received the private event (data JSON
    `{"message":"secret-fanout"}`).
  - Cleanup: `DELETE /api/environments/loop882-prod/reverb` 200
    (`enabled: false`), Reverb CR/Deployment removed and Reverb env removed
    from the app Deployment; `DELETE /api/applications/loop882-go` 204 (no
    loop882 pods/CRs/secrets); `loop882_go` dropped; Zot `loop882-go` manifest
    deleted (catalog back to `[siren, stratus/buildkit, stratus/go,
    stratus/php, stratus/rust]`); node image removed; git daemon stopped; temp
    files removed; control plane restarted without the internal-host override;
    6 default pods, 0 Jobs/CronJobs, apps `[siren]`, health 401/200, staging
    HTTP/HTTPS 200, disk **4.9 GiB** free `/`.
- **Tests/checks:** control plane **420** (+1 Go Reverb command test), fixture
  `go test ./...` 11 feature tests (+3), `go vet`, `scripts/test-go-image.py`,
  `cargo fmt --check`, `make docs-check`. Next: Phase 10 stock starter fixture +
  full acceptance (`docs/39`).

## Laravel Go runtime Phase 10 — stock starter fixture, full kind acceptance (2026-12-22, loop 883)

Shipped the Phase 10 stock starter fixture and full kind acceptance:

- **Fixture:** `deploy/images/go/fixtures/stock-go` pins `github.com/laravel/go`
  starter commit `c849ba1` (Go 1.27, `go.laravel.com v0.5.0`, Inertia React +
  Vite Plus `package.json`/`package-lock.json`/`vite.config.ts`/`Welcome.tsx`)
  and keeps the real starter layout; fixture-only additions are
  `handlers/fixture` (`GET /fixture` reporting framework/Go versions, release,
  env, DB/migrations/events/failed jobs, queue/cache/session, `frontend_built`
  + `frontend_entry` from `public/build/manifest.json`, schedule;
  `/fixture/record`, `/fixture/queue`, `/fixture/fail`),
  `fixture:heartbeat` every minute alongside `inspire` hourly, the
  `fixture_events` migration, and SQLite test-only `tests.New`
  (`modernc.org/sqlite` indirect deps added by `go mod tidy`). Fixture README
  and `deploy/images/go/README.md` updated; `scripts/test-go-image.py` asserts
  the starter/frontend/lock/fixture snapshot.
- **Local checks:** stock-go `go test ./...` 7 feature tests, `go vet ./...`;
  `npm ci` + `npm run build` (`vp build`) produced
  `public/build/manifest.json` and `/build/assets/app-*.js`; no committed
  `node_modules` or `public/build`.
- **Live kind proof:** throwaway `loop883-go` (`laravel-go`, local git daemon
  `git://host.docker.internal:9418/stock-go.git` commit `31d89ed`) with
  external Postgres `loop883_go` attached as `loop883-db` and environment
  `loop883-prod` (`loop883.siren.local`, 256Mi, `FIXTURE_RELEASE=stock-v1`,
  `QUEUE_CONNECTION/CACHE_STORE/SESSION_DRIVER=database`, `scheduler: true`):
  - Doctor **0 blockers** / 1 warning (`local_filesystem`) / 3 info; runtime
    summary `laravel-go` `go_version: "1.27"`, deploy `/usr/local/bin/app
    migrate --force`, schedule `/usr/local/bin/app schedule:run`, queue
    `/usr/local/bin/app queue:work --queue=<name>`; build-plan base
    `host.docker.internal:5050/stratus/go:1.27-trixie` (local override),
    `build_secrets: ["npm_token"]`, non-secret build env, generated Dockerfile
    runs `npm ci`, `npm run build`, `CGO_ENABLED=0 go build -o app .`.
  - Deployment 426 succeeded (`manual-426`): `/up` 200, `/` Inertia HTML
    references `/build/assets/app-DGchL9UB.js` (+ css/runtime/Welcome/Error),
    asset HTTP 200 `text/javascript` 357,275 bytes, `/fixture` `db_ok: true`,
    migrations 5, `frontend_built: true`, `frontend_entry:
    assets/app-DGchL9UB.js`, release `stock-v1`, framework `0.5.0`, Go
    `go1.27.5`; HTTPS `/up` 200.
  - Deploy captured `scheduleWakeTimes: ["* * * * *","0 * * * *"]` with
    `schedulerCommand: ["/usr/local/bin/app","schedule:run"]`, CronJob
    `loop883-prod-scheduler`; `POST .../schedule` Job printed
    `fixture:heartbeat  * * * * *` and `inspire  0 * * * *`; CronJob Job
    completed and recorded a `heartbeat` event.
  - Queue `loop883-workers` Deployment ran default
    `["/usr/local/bin/app","queue:work","--queue=default"]`;
    `/fixture/queue?event=stock-queued` processed; `/fixture/fail?event=stock-fail`
    recorded `failed_jobs: 1`; app-pod `/usr/local/bin/app queue:retry all`
    retried it and worker recorded `stock-fail-retried` with `failed_jobs: 0`.
  - Staged `FIXTURE_RELEASE=stock-v2` via `PUT /variables`, deploy 427
    succeeded and `/fixture` showed `stock-v2`; `POST .../rollback
    {"release":426}` created deployment 428 and `/fixture` returned
    `stock-v1`.
  - Preview 88 (`pull_request: 1`, `branch: preview-branch`,
    `environment: loop883-prod`, `database_branch: true`, host
    `pr-1.loop883.siren.local`): branch DB `loop883_go_pr_1` copied, deployment
    429 succeeded, preview `/up` 200 with frontend asset, `/fixture` `db_ok`,
    migrations 5, frontend built, copied events; `/fixture/record?event=preview-only-883`
    stayed on the branch; `DELETE /api/previews/88` 204 dropped the branch DB
    and host returned 404.
  - Scale-to-zero: after `PATCH` `scale_to_zero: true`,
    `sleep_timeout_seconds: 20`, scheduler disabled on deployment 430, the
    gateway idle watcher scaled the CR to `replicas: 0`; first `/up` returned
    **200 in 2s**, app pod `1/1` running, `/fixture` `stock-v1`/`db_ok`/
    `frontend_built`/migrations 5 and CR `replicas: 1`.
  - Cleanup: `DELETE /api/applications/loop883-go` 204, `loop883_go` dropped,
    no loop883 CRs/Jobs/CronJobs/secrets/pods, Zot `loop883-go` manifests
    deleted (catalog `[siren, stratus/buildkit, stratus/go, stratus/php,
    stratus/rust]`), node images removed, git daemon stopped, temp files
    removed; 6 default pods, 0 Jobs/CronJobs, apps `[siren]`, health 401/200,
    staging HTTP/HTTPS 200, disk **4.6 GiB** free `/`.
- **Checks:** `go test ./...` (stock-go 7), `go vet`, `npm ci` + `npm run
  build`, `scripts/test-go-image.py`, `make docs-check`; no Rust changes or
  control-plane rebuild. Next: temporary Hetzner fresh-host acceptance on the
  published v0.3.0/v0.4 image base, then Phase 11 release prep.

## Post-Phase-10 CI remediation (2026-12-22, loop 884)

- **Clippy/format:** `3c70dae3` replaced `filter(..).next()` with `Iterator::find` in
  `services/failed_jobs.rs` and `or_insert_with(String::new)` with `or_default()`
  in `crates/domain/src/resources.rs`; `f49f511b` ran `cargo fmt` on the
  control-plane files from Phases 5/6/7/9.
- **Workflow checks:** `scripts/test-vuln-gate.py` now expects the fourth
  Images Trivy scan (Go base image) and checks `deploy/images/go/Dockerfile`
  for trixie/upgrade/npm; `scripts/test-ghcr-cleanup.py` expects the current
  97 action-pin references. `e022c623` bumped `golang.org/x/net` v0.62.0 ->
  v0.64.0 (and `x/crypto` v0.59.0 -> v0.60.0) in both Go fixtures to clear
  CVE-2026-97044 in the CI filesystem scan.
- **Verification:** `cargo fmt --check` (domain + control-plane), clippy
  `-D warnings` (domain + control-plane), control-plane lib tests **423**,
  `scripts/test-vuln-gate.py`, `scripts/test-ghcr-cleanup.py`,
  `scripts/test-go-image.py`, `make docs-check`; CI green on `e022c623`.
  Images published `control-plane` at `f49f511b` (`sha256:385dbd9a…`),
  `operator`/`gateway`/`mcp` at `e022c623` (dispatched:
  `74cac138…`/`a6a73418…`/`64478c70…`), and `go:1.27-trixie`
  (`sha256:9671f664…`); `wake-proxy` source was unchanged from v0.3.0
  (`sha256:ed99de5d…`).

## Laravel Go fresh-host acceptance on main images (2026-12-22, loop 885)

Provisioned a temporary Hetzner cpx32 `stratus-go-probe` (`5.75.231.159`,
fsn1, Ubuntu 24.04.5, 4 vCPU / 8 GB / 150 GB) with a temporary firewall (SSH
owner IP + public 80/443), installed k3s v1.37.4+k3s1 (`pod-max-pids=512`,
bundled Zot containerd mirror), Helm 3.22.2, and cosign 3.1.7. Verified the
keyless signatures of the four main images (`control-plane` `f49f511b`,
`operator`/`gateway`/`mcp` `e022c623`), `wake-proxy` v0.3.0 (release tag
identity, unchanged source), and the `go:1.27-trixie` base image on the host.
Installed repository chart `0.3.0` at `e022c623` pinned by digest with ACME
HTTP-01 (`stratus-acme`, ingressClass traefik), bundled CNPG/Valkey/Zot/
BuildKit; `helm upgrade --install --wait` succeeded at revision 1 (8 pods
Running, console Let's Encrypt TLS `/up` 200 `ssl_verify_result=0`, auth
401/401, `/api/health` version `0.3.0`, bootstrap admin token).

**Stock Laravel Go acceptance:** created org `go-acceptance`, app `stock-go`
(`laravel-go`, repository `flakolefluk/stratus` `main`,
`root_directory=deploy/images/go/fixtures/stock-go`), managed Postgres
`stock-go-db` (1 GiB) and Valkey `stock-go-cache` (256 MB), environment
`stock-go-prod` (`stock-go.apps.5-75-231-159.sslip.io`, 256 Mi, scheduler on,
`QUEUE_CONNECTION`/`CACHE_STORE`/`SESSION_DRIVER=database`, auto `APP_KEY`,
resources `[stock-go-db, stock-go-cache]`), and queue `stock-go-workers`.

- **Doctor/build-plan:** doctor **0 blockers / 1 warning** (`local_filesystem`)
  / **3 info**; runtime summary `laravel-go` `go_version: "1.27"`,
  `/usr/local/bin/app migrate --force`, `schedule:run`, `queue:work --queue=<name>`;
  build plan base `ghcr.io/flakolefluk/stratus/go:1.27-trixie`, generated
  Dockerfile with `npm ci`/`npm run build`/`CGO_ENABLED=0 go build -o app .`.
  Queue defaulted to `["/usr/local/bin/app","queue:work","--queue=default"]`.
- **Deploy:** deployment 1 succeeded in **34s** (digest `sha256:53e707ca…`,
  5 migrations). Public app Let's Encrypt TLS `/up` 200 `ssl=0`, `/` 200 with
  `/build/assets/app-DGchL9UB.js`, `/fixture` `db_ok: true`, `migrations: 5`,
  `frontend_built: true`, `frontend_entry: assets/app-DGchL9UB.js`, `release:
  realhost-v1`, `laravel: 0.5.0`, `go: go1.27.5`; deployment/environment log
  endpoints 200.
- **Scheduler:** captured `scheduleWakeTimes: ["* * * * *","0 * * * *"]`,
  scheduler CronJob ran `/usr/local/bin/app schedule:run` and recorded
  `heartbeat` events; `POST .../schedule` Job log printed `fixture:heartbeat`
  and `inspire`.
- **Queue/failed jobs:** `/fixture/queue?event=realhost-job` processed;
  `/fixture/fail?event=realhost-fail` recorded `failed_jobs: 1`;
  `GET .../failed-jobs` listed job 1; `POST .../failed-jobs/1/retry
  {"confirm":true}` returned `retried: 1`, worker recorded
  `realhost-fail-retried`, `failed_jobs: 0`.
- **Finding (fixed loop 886):** a partial `PATCH /environments/{env}` `env`
  map (full replacement) removed runtime defaults including `DB_CONNECTION`;
  deployment 2 then failed `deploy command failed: laravel: DB_CONNECTION is
  set to "pgsql", which isn't a connection in config.Database.Connections`
  because the managed DB resource secret injected `DB_CONNECTION=pgsql`.
  Cleared pending changes, staged only `FIXTURE_RELEASE=realhost-v2` via
  `PUT /variables`, then:
- **Zero-downtime redeploy + rollback:** deployment 3 succeeded with **52/52**
  `/up` samples 200; `/fixture` `realhost-v2`. `POST .../rollback
  {"release":1}` created deployment 4, succeeded in 23s with **28/28** `/up`
  samples 200; `/fixture` `realhost-v1`.
- **Scale-to-zero:** patched CR `scheduler=false`, `replicas=0`,
  `scaleToZero=true`, `sleepTimeoutSeconds=5`; Deployment reached 0 pods;
  first `/up` returned **200 in 11.79s**, CR `replicas: 1`, `/fixture` healthy;
  restored scheduler/replicas/sleep 300.
- **Preview + branch DB:** preview 1 (PR 1, branch `main`,
  `environment=stock-go-prod`, `database_branch=true`, host
  `pr-1.apps.5-75-231-159.sslip.io`, `FIXTURE_RELEASE=preview-pr-1`) built and
  deployed deployment 5 in 20s; branch DB `stratus_pr_1` copied production
  events; preview Let's Encrypt `/up` 200 `ssl=0`, frontend built, `/fixture`
  copied `realhost-main-seed`; `preview-only` stayed on the branch (production
  did not see it). `POST /api/previews/1/database/refresh` created
  `stratus_pr_1_1797968293664`, dropped `stratus_pr_1`, rolled the preview pod,
  and reset events; `DELETE /api/previews/1` returned 204, host 404, branch DB
  dropped, derived pods/jobs gone.
- **Managed Reverb:** attached `ws.stock-go.apps.5-75-231-159.sslip.io`;
  Reverb CR command `["/usr/local/bin/app","reverb:start"]`, pod 1/1 Running
  (`Reverb running at ws://[::]:8080`), API `ready_replicas: 1`; detached
  cleanly.
- **Cleanup:** `DELETE /api/applications/stock-go` 204 cascaded resources/envs/
  secrets/CRs; temporary server `stratus-go-probe` and firewall deleted; only
  `stratus-acceptance` server/firewall/Primary IPs remain and console/Siren
  production are healthy (200). Host root had 134 GiB free before deletion.

## Fix Go runtime defaults after staged env removals (2026-12-22, loop 886)

- **Fix (`f9596e29`):** `services/deployment.rs` adds
  `apply_runtime_env_defaults_to_vars` and
  `merge_runtime_env_defaults_into_patch`. Deploy-command Jobs and rollout env
  patches re-apply missing runtime defaults after staged env removals (or for
  older environments), while explicit values still win. This restores Go
  `DB_CONNECTION=""` (blocking the resource secret's `pgsql`) and
  `APP_BASE_PATH=/workspace`/`SERVER_*`/platform defaults. Three unit tests
  added; control-plane lib tests **423**, clippy/fmt clean.
- **Live kind proof:** throwaway `loop884-go` with prebuilt local image
  (`host.docker.internal:5050/loop884-go:manual-1`) and external Postgres
  `loop884_go` attached as `loop884-db` (resource secret `DB_CONNECTION=pgsql`);
  deployment 432 succeeded (`/fixture` `db_ok: true`). Deleted variables
  `DB_CONNECTION` and `APP_BASE_PATH` (pending `null` patches), then deployment
  434 succeeded instead of failing on `pgsql`; deployment config had
  `DB_CONNECTION=""` and `APP_BASE_PATH="/workspace"`, CR defaults restored,
  pending cleared, `/fixture` healthy. Cleanup: app 204, DB dropped, Zot
  manifest deleted, local image removed; 6 default pods, 0 Jobs/CronJobs, apps
  `[siren]`.

## v0.4.0 release preparation (2026-12-22, loop 887)

- **Version bump:** first-party Rust manifests and lockfiles, Helm charts
  (`stratus`/`gateway`) and default image tags, `deploy/install/k3s.sh`,
  `scripts/chart-check.sh`, upgrade rehearsal scripts, release/installer/GHCR
  tests, OpenAPI, npm + Rust API client metadata, dashboard fallback version,
  and docs site examples now target `0.4.0`.
- **Docs:** added v0.4.0 release notes and upgrade notes (no new
  control-plane migrations or CRD changes from v0.3.0), refreshed
  first-install, environment variables (`GO_VERSION` + Go runtime defaults),
  testing, launch checklist, support matrix (Laravel Go supported in v0.4.0),
  roadmap, gap inventory, release/publishing status, Laravel Go plan status,
  README, and CHANGELOG; recorded loops 884-886 in `docs/07`/`docs/19`.
- **Verification:** `make docs-check`, `scripts/test-go-image.py`,
  `scripts/test-vuln-gate.py`, `scripts/test-release-publishing.py`,
  `scripts/test-release-dry-run.py`, `scripts/test-k3s-installer.sh`,
  `scripts/chart-check.sh`, `cargo fmt --check`, control-plane clippy/tests
  (423), `git diff --check`. **Tag `v0.4.0`, Release workflow, bundle/GHCR
  verification, and acceptance host upgrade await explicit owner approval.**

## v0.4.0 release and acceptance host upgrade (2026-12-22, loop 888)

- **Release published:** annotated tag `v0.4.0` on
  `d1753a01a598407eaeaea23c3e6cf5cb90c68351`; Release workflow `51160932887`
  success; GitHub Release `https://github.com/flakolefluk/stratus/releases/tag/v0.4.0`
  (`Stratus 0.4.0`, 7 assets, not draft/prerelease). Bundle downloaded to
  `/tmp/stratus-release-v0.4.0`; `scripts/verify-release.py --expect-version
  0.4.0 --expect-tag v0.4.0 --expect-commit d1753a01…` passed (manifest,
  SHA256SUMS, bundle 6 files, SBOM 845 components, secret scan clean over 854
  files). GHCR `0.4.0` digests match the manifest: chart `87094137…`,
  control-plane `b03264f4…`, operator `c33d1751…`, gateway `d659cbfe…`,
  wake-proxy `d530f48c…`, mcp `fd9f66d1…`; base image `go` `9671f664…`.
  Keyless release signatures verified locally for the chart and five images.
- **Acceptance host upgrade:** backed up the control-plane DB to
  `/root/stratus-backup-20261222T202414Z.sql` (1,802,675 bytes, sha256
  `62e4e21f…`) and values to `/root/stratus-values.yaml.bak-v040`; updated
  `/root/stratus` to tag `v0.4.0`, applied CRDs, updated
  `/root/stratus-values.yaml` to v0.4.0 digests, and upgraded to the published
  chart `0.4.0` (pulled digest `87094137…`). Revision 17 briefly upgraded the
  chart with the old v0.3.0 digests because the local values edit assertion
  failed before the values file was copied; the values file was corrected to
  the v0.4.0 digests and revision 18 pinned every component to v0.4.0.
  Migrate init logged `No pending migrations found.`; pods healthy
  (control-plane + scheduler, operator leader lease on the new pod, gateway,
  MCP, Postgres, Valkey, registry, BuildKit); webhook secret hash unchanged
  (`ad3c3a4e…`), sealing key hash `e993663f…`; data preserved (1 application,
  1 environment, 13 deployments, 0 previews, 149 audit rows, 1 API token);
  production still runs `siren:manual-25`; console `/up` 200 `ssl=0`,
  `/api/health` 200 version `0.4.0`, Siren `/`, `/feed`, `/up` 200; host root
  ~13 GiB free. Only `stratus-acceptance` server/firewall remain.

## Build-cache PVC lifecycle fix (2026-12-22, loop 889)

- **Fix:** `deploy/helm/stratus/templates/build-cache.yaml` now uses
  `helm.sh/hook: pre-install,pre-upgrade` (with `resource-policy: keep`), so a
  fresh install still skips the `WaitForFirstConsumer` readiness wait while an
  upgrade recreates a missing `stratus-build-cache` PVC. Existing claims are
  kept, never deleted. Updated `scripts/chart-check.sh`, `docs/12-first-install.md`,
  and the chart README.
- **Verification:** minimal Helm live test on kind proved a
  `pre-install,pre-upgrade` PVC hook installs, upgrades cleanly with the
  existing claim preserved, and cleans up; `scripts/chart-check.sh` passes all
  renders; `git diff --check`. (Acceptance host already had the PVC recreated
  manually during Siren PR #5; no host upgrade needed for this main-branch fix.)

## Published v0.4.0 fresh-host acceptance (2026-12-22, loop 890)

Provisioned a temporary Hetzner cpx32 `stratus-v040-probe` (`5.75.231.159`,
fsn1, Ubuntu 24.04.5, 4 vCPU / 8 GB / 160 GB) with firewall
`stratus-v040-probe` (SSH owner IP `45.239.211.71/32`, public 80/443).
Installed k3s v1.37.4+k3s1 (`pod-max-pids=512`), Helm 3.22.2, and cosign
v2.4.3; configured the bundled Zot containerd mirror
(`http://5.75.231.159:30500`), CloudNativePG v1.25.1, and cert-manager
v1.17.1. Verified the published OCI chart
`oci://ghcr.io/flakolefluk/stratus/charts/stratus@sha256:87094137…` and all
five v0.4.0 image digests keyless with the release-tag identity
(`release.yml@refs/tags/v0.4.0`); the base `go:1.27-trixie` digest
`9671f664…` verified with the Images workflow identity. Installed the chart
pinned by digest with ACME HTTP-01 (`stratus-acme`, ingressClass traefik),
bundled CNPG/Valkey/Zot/BuildKit, revision 1; all 8 pods Running and the
build-cache PVC Pending as designed. Console certificate was Let's Encrypt;
public `/up` 200, `/api/health` 401 without a token and 200
`{"status":"ok","database":true,"organizations":0,"version":"0.4.0"}` with
the bootstrap admin token.

**Stock Laravel Go acceptance:** created org `go-acceptance`, app `stock-go`
(`laravel-go`, repository `flakolefluk/stratus` `main`,
`root_directory=deploy/images/go/fixtures/stock-go`), managed Postgres
`stock-go-db` (1 GiB) and Valkey `stock-go-cache` (256 MB), environment
`stock-go-prod` (`stock-go.apps.5-75-231-159.sslip.io`, 256Mi, scheduler on,
`APP_URL`, `FIXTURE_RELEASE=realhost-v1`, database queue/cache/session,
resources `[stock-go-db, stock-go-cache]`), and queue `stock-go-workers`.
Deployment 1 succeeded in **41s** (build 186s, image `stock-go:manual-1`,
digest `33ec6cb5…`, 5 migrations). Public app Let's Encrypt TLS `/up` 200,
`/` 200 with frontend asset 200, `/fixture` `db_ok: true`, `migrations: 5`,
`frontend_built: true`, `go: go1.27.5`, `laravel: 0.5.0`, `release:
realhost-v1`; scheduler CronJob completed and recorded `heartbeat`;
`/fixture/queue?event=v040-queued2` was processed by the worker (`events`
included `v040-queued2`). Deploy 2 (`FIXTURE_RELEASE=realhost-v2`) succeeded
in 60s; rollback `{"release":1}` created deployment 3, succeeded in 25s, and
`/fixture` returned `realhost-v1`. Preview 1 (PR 1, branch `main`,
`database_branch: true`, `FIXTURE_RELEASE=preview-v1`) built/deployed
deployment 4; preview Let's Encrypt `/up` 200, `/fixture` `preview-v1` with
copied events; `DELETE /api/previews/1` 204, preview host 404, branch drop
Job Complete. Scale-to-zero (`scaleToZero=true`, `sleepTimeoutSeconds=5`)
scaled the Deployment to 0; after the gateway route refresh the first `/up`
returned 200 in **12s**; restored scheduler/replicas/sleep 300. Cleanup:
`DELETE /api/applications/stock-go` 204 cascaded app resources/secrets/CRs;
temporary server `stratus-v040-probe` and firewall deleted; only
`stratus-acceptance` server/firewall/Primary IPs remain.

## Provider-specific external DB/cache adapters (2026-12-22, loop 891)

- **Domain:** `crates/domain/src/external.rs` adds provider normalization and
  URL TLS defaults for databases (`generic`, `aws-rds`, `aws-aurora`, `neon`,
  `planetscale`) and caches (`generic`, `aws-elasticache`, `upstash`).
  Non-generic database providers require a matching engine and default
  `sslmode=require` (Postgres) / `ssl-mode=REQUIRED` (MySQL), rejecting
  plaintext URLs; Upstash requires `rediss://`; ElastiCache accepts
  `redis://` or `rediss://`; `generic` leaves the URL unchanged. Five domain
  tests added.
- **API/CRD/operator:** `CreateDatabase` and `CreateCache` accept `provider`;
  the normalized URL is stored in the `<name>-env` Secret alongside the
  existing aliases, and `spec.externalProvider` is stored on the Database/Cache
  CR. CRD schemas, operator spec structs, OpenAPI, CLI (`--provider`), and MCP
  tool schemas/handlers updated.
- **Docs:** `docs/12` external databases/caches section, `docs/17` env alias
  note, `docs/10` gap inventory, and `docs/30`/`docs/31` status.
- **Verification:** domain tests **78**, control-plane tests **425**; live
  temporary control-plane on the v0.4.0 host against a scratch
  `stratus_adapter` database and remote k3s: Neon external database created
  with `spec.externalProvider=neon`, secret `DATABASE_URL` ended
  `?sslmode=require`, CRD persisted the field; Upstash external cache created
  with `externalProvider=upstash` and a `rediss://` secret; plaintext Neon
  `sslmode=disable` and Upstash `redis://` both returned 422; probe app
  deleted and scratch database dropped. `cargo check` for operator, CLI, and
  MCP; `cargo clippy -D warnings` for domain, control-plane, and operator;
  `cargo fmt --check`; `scripts/chart-check.sh`; `make docs-check`; and YAML
  parse checks passed.

## Images digest resolution retry after multi-arch publish (2026-12-23, loop 892)

- **Finding:** Images run `51228813230` on `403a2877` failed only in
  `operator (multi-arch publish)` at `Sign and verify operator (keyless)`.
  `docker buildx imagetools create` had pushed `operator:main` and
  `operator:sha-403a2877…`, but an immediate `imagetools inspect` returned
  `not found` (GHCR read-after-write race). The `| tr -d` pipeline masked the
  failed inspect, wrote an empty digest to `dist/build-operator.json`, and
  cosign failed on `operator@`. Chart, control-plane, gateway, mcp, and all
  amd64/arm64 builds passed.
- **Fix:** added `scripts/resolve-image-digest.sh` (12 attempts, 2s delay,
  validates `sha256:<64 hex>`, fails nonzero with no output). The Images
  workflow merge steps for first-party images and rust/php/go base images now
  resolve digests through it. `scripts/test-release-publishing.py` asserts
  all four uses/no direct inspect and exercises retry, invalid digest, and
  usage behavior with stub Docker binaries.
- **Verification:** `scripts/test-release-publishing.py`,
  `scripts/test-release-dry-run.py`, `scripts/check-action-pins.py`, and
  `git diff --check` passed; CI `51239637480` green. Dispatched Images run
  `51239649032` (`images=operator`) succeeded: amd64/arm64 builds, merge and
  publish, keyless sign/verify, SBOM attestation/verify, vulnerability scan,
  and policy gate. Operator `sha-04ef25bc69f3293057dccbacf249ae139696f4c9`
  digest `sha256:f9f2e603efd13d19c3ecc17a865f1e8ecadeece7ceaeb3211c5a91c10d416068`
  verified with cosign.

## Terraform provider and dashboard external provider presets (2026-12-23, loop 893)

- **Terraform provider:** `stratus_database` and `stratus_cache` resources now
  accept `external_provider` (optional/computed, replace-on-change) and send
  `provider` on create; both resources and data sources expose
  `external_provider` from `spec.externalProvider`. Updated
  `internal/client` specs/create inputs, README examples, and the live
  acceptance config (Neon database + ElastiCache cache). Added unit tests for
  request bodies/response mapping, schema attributes, and provider mapping.
- **Dashboard:** external database attach form offers `generic`, `aws-rds`,
  `aws-aurora`, `neon`, and `planetscale`; external cache attach form offers
  `generic`, `aws-elasticache`, and `upstash`. Resource lists and database/cache
  detail pages display the selected provider; rebuilt `public/build` assets.
- **Verification:** `go test ./...`, `go vet ./...`, and `gofmt -l` clean in
  `packages/terraform-provider`; `npm run types:check` and `npm run build` in
  `apps/control-plane`; local control plane serves the rebuilt `app` asset 200
  containing the new provider options; `make docs-check` and `git diff --check`.

## Additional external provider presets (2026-12-23, loop 894)

- **Domain presets:** added database providers `azure-flexible-server`
  (aliases `azure`, `azure-database`), `gcp-cloud-sql` (aliases `cloud-sql`,
  `gcp`), and `digitalocean` (aliases `digital-ocean`, `do`), plus cache
  providers `azure-redis` (aliases `azure-cache`, `azure`; requires
  `rediss://`), `gcp-memorystore` (aliases `memorystore`, `gcp`), and
  `digitalocean` (aliases `digital-ocean`, `do-redis`). Database presets accept
  Postgres or MySQL and apply the existing TLS defaults/rejections.
- **Surfaces:** updated OpenAPI enums, MCP schemas, CLI help, dashboard
  provider selects (with labels), Terraform provider README, README, docs/10,
  docs/12, docs/17, and docs/30. Rebuilt `public/build` assets.
- **Verification:** domain tests **78**, `cargo fmt --check`, dashboard
  `npm run types:check`/`npm run build`, OpenAPI YAML parse, live local API
  verification against the refreshed dev control plane: created external
  Azure Flexible Server (Postgres), GCP Cloud SQL (MySQL), and DigitalOcean
  (Postgres) databases with secrets normalized to `sslmode=require` /
  `ssl-mode=REQUIRED` and `spec.externalProvider` persisted; created Azure
  Cache for Redis (`rediss://`), GCP Memorystore, and DigitalOcean caches;
  Azure Cache for Redis rejected `redis://` with 422; throwaway app/resources
  removed. Rebuilt dashboard asset served 200 containing the new provider
  labels.

## Local dev stack refresh to v0.4.0 (2026-12-23, loop 895)

- Rebuilt `/tmp/stratus-control-plane` and `/tmp/stratus-operator` from main
  (`2de360d1` + loop 894 changes) with `CARGO_PROFILE_DEV_DEBUG=0`,
  `CARGO_INCREMENTAL=0`, and a throwaway `STRATUS_TARGET_DIR`
  (`scripts/build-watchdog.py`); replaced the old `0.3.0` dev binaries and
  restarted both host processes with the existing launchers/env. Applied the
  current CRDs to local kind.
- **Verification:** local `/api/health` 200
  `{"status":"ok","database":true,"organizations":1,"version":"0.4.0"}`;
  local apps `[siren]`; staging HTTP/HTTPS 200; 6 default pods, 0
  Jobs/CronJobs; operator reconciled the loop-894 external resources and was
  restarted cleanly; transient build target removed, disk ~3.5 GiB free.

## Fix provider alias test after memorystore preset (2026-12-23, loop 896)

- **Finding:** CI run `51346750579` failed `http::handlers::caches::tests::provider_presets_validate_cache_tls` because `memorystore` became a valid alias for `gcp-memorystore`, while the handler test still expected it to be rejected as unknown.
- **Fix:** updated the handler test to use `oracle-cache` as the unknown provider and added Azure Cache for Redis (`rediss://` accepted, `redis://` rejected) and `memorystore` alias coverage. `cargo fmt --check` and local control-plane lib tests **425 passed**.

## Siren validation feedback: rate-limit ceiling, prebuilt deploy warning, cert cleanup, SQS docs (2026-12-23, loop 897)

- **Gateway rate limits (intentional):** the global per-host + client-IP bucket
  (`gateway.rateLimit.rps`/`burst`, default 50/100) is a hard platform ceiling;
  per-environment `rateLimitPerSecond`/`rateLimitBurst` only tighten it (the
  effective limit is `min(global, env)`). Raising an env above the global
  ceiling has no effect. Documented in OpenAPI (`UpdateEnvironment` also gained
  the previously missing rate-limit fields), CLI/MCP help, dashboard field
  hints, docs/12/17/30, README, chart values/README, and gateway code comments.
  No precedence change.
- **Prebuilt images (intentional opt-in):** prebuilt image deploys do not
  inherit the runtime default `deployCommand` because their binary layout is
  unknown; platform-built images still fall back to the runtime default. Added
  a deploy-time warning: `DeployAccepted`/awaiting-approval responses now carry
  `warnings` (for example a prebuilt image with no deployed or staged
  `deployCommand`), and CLI `deploy`/`ship` print warnings. Doctor's existing
  `prebuilt_deploy_command` warning remains; OpenAPI, CLI help, and docs/12
  explain setting `--deploy-command`.
- **Certificate cleanup (bug fixed):** deleting an Environment CR now removes
  each host's cert-manager Certificate first and then its target Secret via
  `certificates::remove` (`EnvironmentTarget::delete` captures CR hosts before
  deletion). Direct environment deletion also cleans Domain-row hosts; preview
  deletion cleans the preview host + Preview CR hosts; application cascade
  continues cleaning domains, and now CR hosts/preview hosts too.
- **SQS documentation gap:** documented external SQS queue workers in README,
  docs/12, docs/17 (injected `SQS_QUEUE_URL`, `SQS_REGION`, `QUEUE_BACKEND`,
  `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY`), docs/30, docs/16, CLI README,
  and the OpenAPI `createQueue` schema (`backend`, `queue_url`, `region`,
  `endpoint`, `access_key_id`, `secret_access_key`, plus `alert_depth`, `fifo`,
  `keep_awake`). No queue behavior changes; credentials live in `<queue>-sqs`
  and SQS is never provisioned.
- **Verification:** control-plane lib tests **426 passed** (including
  `prebuilt_deploy_warns_without_an_explicit_command`), `cargo fmt --check`,
  dashboard `npm run types:check`/`npm run build`, OpenAPI YAML parse; live
  local API deploy of a prebuilt image returned the warning; local kind env
  delete removed a dummy cert-manager Certificate
  `stratus-cert-loop897-apps-siren-local` and its target Secret; throwaway app,
  CRs, certs, and deployments cleaned up; regenerated `packages/api-client/rust`
  for `DeployAccepted.warnings`; `make docs-check`, `git diff --check`.

## v0.5.0 release and acceptance host upgrade (2026-12-23, loop 898)

- **Release prep (`6204cbca`):** owner approved the 0.5 release; bumped
  workspace/crate/client versions and lockfiles, Helm chart `0.5.0`/appVersion
  and default image tags, installer defaults, OpenAPI `info.version`,
  dashboard fallback + rebuilt assets, and release/upgrade script tests to
  `0.5.0`; added v0.5.0 release notes + upgrade notes (external DB/cache
  provider presets, prebuilt deploy warnings, rate-limit ceiling docs, cert
  cleanup, build-cache PVC hook, Images digest retry, SQS docs; no new
  migrations; additive `spec.externalProvider` CRD field); refreshed
  README/roadmap/gap inventory/support matrix/release docs/CHANGELOG.
  Verification: `make docs-check`, `scripts/chart-check.sh`, `helm template`,
  YAML parse, dashboard `npm run types:check`/`npm run build`, `cargo fmt
  --check`, regenerated Rust API client (no diff after `cargo fmt`),
  `scripts/test-release-publishing.py`, `test-ghcr-rehearsal.py`,
  `test-upgrade-rehearsal.py`, `test-release-dry-run.py`,
  `test-k3s-installer.sh`, `git diff --check`. CI `51383837272` green; Images
  `51383837259` green on `6204cbca`.
- **Published:** annotated tag `v0.5.0` on `6204cbca`; Release workflow
  `51389866324` success (17:06:00-17:09:52Z); GitHub Release `Stratus 0.5.0`
  with 7 assets. Bundle `/tmp/stratus-release-v0.5.0/stratus-0.5.0-release.tar.gz`
  verified offline (`verify-release.py --expect-version 0.5.0 --expect-tag
  v0.5.0 --expect-commit 6204cbca…`: manifest, SHA256SUMS, bundle; SBOM 845
  components; secret scan clean 856 files). GHCR `0.5.0` digests match the
  manifest: chart `sha256:960ab1e1…`, control-plane `a2ea2645…`, operator
  `c944797e…`, gateway `4bde9ac2…`, wake-proxy `361a155f…`, mcp `79f6634d…`;
  verified all six keyless release signatures and the control-plane SBOM
  attestation with the `release.yml@refs/tags/v0.5.0` identity.
- **Acceptance host upgrade:** backed up Postgres
  `/root/stratus-backup-20261223T171114Z.sql` (2,951,217 bytes, sha256
  `3b9498c5…`), values `/root/stratus-values.yaml.bak-v050`, and secret
  `/root/stratus-secrets-backup-20261223T171115Z.yaml` (0600); checked out
  host repo at tag `v0.5.0` (`6204cbca`); updated values to v0.5.0 chart/image
  digests; applied CRDs server-side (`externalProvider: string` present on
  Database/Cache CRDs); `helm upgrade stratus … --version 0.5.0 --atomic
  --timeout 10m` from chart `stratus-0.5.0` to revision 19. Migrate init:
  `No pending migrations found.` All 8 system pods Running (old pods
  terminated); operator leader Lease moved to new pod and reconciled
  `siren-queue`/`siren-cache`/`production`/`siren-db`; gateway routes
  `count=2`; console TLS `stratus-console-tls` Ready True (expires
  2027-03-21T01:21:37Z); host disk 15G free.
- **Preservation and live verification:** baseline == after: organizations 1,
  applications 1, environments 1, deployments 15, api tokens 1, audit logs
  197, migrations 101; `STRATUS_SECRET_KEY` sha256 `640ab4cd…` and `APP_KEY`
  sha256 `f93cacbd…` unchanged; CRs unchanged (1 environment, 1 database, 1
  cache, 1 queue, 1 reverb). Console `/api/health` 200
  `{"status":"ok","database":true,"organizations":1,"version":"0.5.0"}`,
  `/llms.txt` 200, `/` 302, `/mcp` route alive; `siren:manual-28` production
  `/up` 200 and `/` 200; live external-provider probe `POST
  /api/applications/siren/databases` with `provider=oracle` returned 422
  listing the supported presets and left the database list unchanged
  (`siren-db`). Only `stratus-acceptance` server/firewall remain.

## Local dev stack refresh to v0.5.0 (2026-12-23, loop 899)

- Freed disk before the build by removing disposable Cargo build cache
  `~/.cargo/build/laravel-rust` (2.5 GiB), stale repository `target/` (32 MiB),
  and Go build cache (1.2 GiB); free space 1.1 -> 4.8 GiB.
- Rebuilt `/tmp/stratus-control-plane` and `/tmp/stratus-operator` from main
  (`a9936f30`, v0.5.0) with `CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_INCREMENTAL=0`,
  and a throwaway `STRATUS_TARGET_DIR`
  (`<temp>/opencode/stratus-target`) via `scripts/build-watchdog.py`
  (control-plane 67.5s, operator 12.9s sharing the target dir); installed both
  mode-0700 over the old 0.4.0 binaries; stopped old PIDs and restarted with
  the existing launchers/env (`/tmp/start-cp-keyfile.sh`; operator
  `RUST_LOG=info STRATUS_SECRET_KEY_FILE=/tmp/stratus-key`).
- Applied current CRDs to local kind server-side (`externalProvider: string`
  present on Database/Cache CRDs).
- **Verification:** local `/api/health` 200
  `{"status":"ok","database":true,"organizations":1,"version":"0.5.0"}`;
  local apps `[siren]`; staging HTTP/HTTPS 200; 6 default pods Running
  (`smoke`, `staging`, `staging-reverb`, `stratus-gateway`, `stratus-postgres`,
  `stratus-valkey`), 0 Jobs/CronJobs; operator reconciled environments/previews
  cleanly after restart; live external-provider probe returned 422 listing the
  supported presets; transient build target removed, disk ~4.8 GiB free.
