# Capacity plan — apps, environments, and previews per cluster

> Snapshot: **2026-12-15** (loop 764). Companion to
> `docs/14-agent-fleet-operations.md` §9 (fleet load rehearsal) and
> `docs/32-metrics-and-telemetry.md` (PostgreSQL connection saturation alert).

This is the planning model for how many applications, environments, and
previews fit on one Stratus cluster, and the script that checks it against a
live cluster or a hypothetical node shape.

## How to run it

```sh
# Live inventory + remaining capacity on the dev cluster
export STRATUS_TOKEN=$(cat /tmp/stratus-token)
python3 scripts/capacity-plan.py --base-url http://127.0.0.1:8000
# or: make capacity-plan

# Check a total target against the live node allocatable
python3 scripts/capacity-plan.py --base-url http://127.0.0.1:8000 \
  --apps 4 --environments 10 --previews 5 --preview-database

# Fully offline against a hypothetical node shape (v0.1 = 2 vCPU / 4 GiB)
python3 scripts/capacity-plan.py --plan-only --node-cpu 2 --node-memory 4Gi \
  --node-pods 110 --apps 4 --environments 4 --previews 1 --preview-database

# JSON for automation / CI
python3 scripts/capacity-plan.py --plan-only --json
```

The target check exits `0` when the plan fits under the reserve and `1` when
any dimension is exceeded (the output names the exceeded dimensions).

Live mode reads:

- `kubectl get nodes -o json` — sum of allocatable CPU, memory, and pod slots
  (and ephemeral storage when reported).
- `kubectl get pods -A -o json` — active pod requests, using
  `max(sum(containers), max(initContainers))` per pod and skipping
  `Succeeded`/`Failed` pods.
- `kubectl get pvc -A -o json` — requested PVC storage and bound claims.
- Control-plane API (`--token` or `STRATUS_TOKEN`) — application, non-preview
  environment, preview, database, cache, and queue counts.
- `GET /metrics` — `stratus_postgres_connections_used`,
  `stratus_postgres_connections_max`, `stratus_postgres_connection_saturation`.

Missing API credentials or an unavailable API/metrics endpoint do not abort
the report; those sections print as skipped/unavailable while the Kubernetes
inventory and math still work.

## Assumptions (all overridable)

Defaults live in the script so the number is reproducible; override them with
the matching flags to match a real cluster.

| Component | CPU | Memory | Pods | Storage | Flag(s) |
| --- | ---: | ---: | ---: | ---: | --- |
| Platform baseline (`--platform-*`) | 500m | 768Mi | 11 | 11Gi | `--platform-cpu`, `--platform-memory`, `--platform-pods`, `--platform-storage` |
| Environment (`--environment-*`) | 100m | 128Mi | 1 per replica | — | `--environment-cpu`, `--environment-memory`, `--environment-replicas` |
| Preview (`--preview-*`) | 100m | 128Mi | 1 per replica | — | `--preview-cpu`, `--preview-memory`, `--preview-replicas` |
| Preview branch DB (`--preview-database`) | 250m | 256Mi | 1 | 2Gi | `--preview-db-cpu`, `--preview-db-memory`, `--preview-db-storage` |
| Application | 0 | 0 | 0 | — | `--apps` counts metadata only |

The platform baseline is grounded in the chart defaults:

- control plane `100m`/`256Mi`, gateway `50m`/`64Mi`, operator `50m`/`128Mi`,
  bundled Valkey `50m`/`64Mi` = **200m / 512Mi / 4 pods**;
- a bundled Postgres planning reserve of **250m / 256Mi / 10Gi / 1 pod**;
- six pods of system/ingress/cert-manager reserve → **11 pods, 500m, 768Mi,
  11Gi storage** in total.

Not included in the platform baseline; add them explicitly or budget outside
the model:

- optional Zot registry (`10Gi`), BuildKit (`10Gi` storage, `100m`/`256Mi`
  request, `2`/`2Gi` limit), shared build-cache PVC (`10Gi`), bundled
  SeaweedFS (`100m`/`256Mi`), and cert-manager pods if not already covered.
- transient per-deploy build Jobs (`500m`/`1Gi` request, `2`/`4Gi` limit,
  `10Gi` ephemeral) and one-off command Jobs (`100m`/`128Mi` request,
  `1`/`1Gi` limit, `5Gi` ephemeral). Keep one build per environment and do
  not count these as steady-state.
- App/worker replicas beyond the environment unit: queue workers add `1`
  replica each, a scheduler adds a CronJob pod when it fires, a managed
  Reverb adds its own Deployment, and each managed database/cache adds a pod
  (and PVC).

Environment pods currently have **no default resource requests** unless the
environment sets `cpu_request`/`memory_limit` (or the API fields
`cpu_request`, `cpu_limit`, `memory_request`, `memory_limit`). Set requests
on real environments so the scheduler and this plan use the same numbers as
the workload; the default `100m`/`128Mi` is the planning baseline matching
the command-Job request.

`--preview-database` is off by default; enable it when previews branch their
database (2Gi branch PVC per preview). `--preview-database` requires the
preview's base database to exist; the base database is not counted by the
flag.

## Formulas

With `reserve = 20%` (default), usable capacity is `allocatable × 0.8`.

```
required.cpu    = platform.cpu    + environments × environment.cpu    + previews × (preview.cpu    + preview_db.cpu if enabled)
required.memory = platform.memory + environments × environment.memory + previews × (preview.memory + preview_db.memory if enabled)
required.pods   = platform.pods   + environments × environment.replicas + previews × (preview.replicas + 1 if preview_db)
required.storage= platform.storage + previews × preview_db.storage (if enabled)
```

`fits` is true when CPU, memory, and pods are all `<= usable`; storage is
checked when `--storage-capacity` is supplied. The live report also computes
`headroom = usable − current requests` and `max_additional = min(floor(headroom
/ unit) across dimensions)`, naming the limiting dimension.

Storage on kind is node-local: the default storage class provisions
hostPath PVs from the node's ephemeral-storage pool (`~22.25Gi` allocatable
in the dev cluster). On a real cluster compare the summed PVC requests against
the intended volume capacity, not the node root disk.

### Control-plane Postgres connections

Each request can open a connection; budget for control-plane replicas, not
per app. The metric and alert threshold (`0.8`) come from loops 762 and 763:

```
replica_budget = floor(max_connections × 0.8 / connections_per_replica)
```

Defaults are `max_connections = 100`, `--connections-per-replica 10`, so the
budget is **8 control-plane replicas** before the saturation alert threshold.
The chart's HPA max is `5` replicas by default, so a healthy single-node dev
cluster sits well below this (observed `11` used / `100` max / `0.11`
saturation in the loop-764 check). If saturation crosses `0.8`, raise
Postgres `max_connections`, add a connection pooler/sidecar, or reduce the HPA
maximum before adding control-plane replicas. Managed tenant databases are
separate Postgres/MySQL deployments and do not share the control-plane
`max_connections`.

Budget/rate admission is serialized per token in one transaction
(`services/token_admission.rs`), and usage metering upserts one
`(token, client, hour)` bucket. Many tokens scale across connections; a single
hot token serializes on its row and is bounded by its rate limit and lifetime
budget.

### API throughput

The loop-763 fleet rehearsal baseline on this single-node dev kind cluster is
**1,476 req/s**, p50 **7.3 ms**, p95 **8.6 ms**, p99 **8.8 ms** for 48
concurrent authenticated reads at concurrency 12 against
`GET /api/applications` (control plane as one host process, kind Postgres).
That is an API-side ceiling check, not a gateway or build benchmark.

- Default token rate limit: `600` requests/minute (`--token-rate-per-minute`).
  A target of `700 req/s` needs `ceil(700 × 60 / 600) = 70` tokens; pass
  `--target-rps 700` to print that number.
- Per-token overrides (`rate_limit_override`) or organization budgets change
  the token count; size tokens per worker/job rather than sharing one hot
  token across a fleet.
- Gateway defaults are `50` rps / burst `100` per gateway pod with a `64MiB`
  response cache; increase gateway replicas/settings before pushing more than
  a few thousand requests per minute through the edge, and benchmark the
  gateway separately from the control plane.

## Worked examples

Generated with `scripts/capacity-plan.py --plan-only` using the default
platform baseline, `20%` reserve, and one replica per environment/preview.

| Node shape | Usable after reserve | Max environments (no DB) | Max previews with branch DB | Limiting factor |
| --- | --- | ---: | ---: | --- |
| 2 vCPU / 4 GiB / 110 pods (v0.1 target) | 1.60 CPU / 3.20Gi / 88 pods | **11** | **3** | CPU |
| 4 vCPU / 8 GiB / 110 pods | 3.20 CPU / 6.40Gi / 88 pods | **27** | **7** | CPU |
| 10 vCPU / ~8 GiB / 110 pods (dev kind) | 8.00 CPU / 6.25Gi / 88 pods | **44** | **14** | Memory |

On the dev kind node with the live baseline (0.95 CPU / 290Mi / 18 active
pods) the headroom is 7.05 CPU / 5.97Gi / 70 pods, which fits **47 additional
environments** (memory-limited) or **47 additional previews** without branch
databases (15 with branch databases).

A v0.1 prose example: 4 apps, 4 environments, and 1 preview with a branch DB
fits the 2 vCPU / 4 GiB target at 1.25 CPU / 1.62Gi / 17 pods / 13Gi PVC.
A larger target of 4 apps, 6 environments, and 2 previews with branch DBs
requires 1.80 CPU against 1.60 usable and exits 1 with `exceeded: cpu`.

Live dev output (loop 764):

```
$ STRATUS_TOKEN=$(cat /tmp/stratus-token) python3 scripts/capacity-plan.py --base-url http://127.0.0.1:8000
Stratus capacity plan
allocatable: cpu=10.00 mem=7.82Gi pods=110 usable_after_reserve(cpu=8.00 mem=6.25Gi pods=88)
current: cpu=0.95 mem=290.00Mi pods=18 pvc=8.00Gi (3/3 bound)
counts: apps=1 environments=2 previews=1 databases=0 caches=0 queues=0
postgres: used=11.0 max=100 saturation=0.11 threshold=0.8 replica_budget=8
headroom: cpu=7.05 mem=5.97Gi pods=70
additional: environments=47 (limited_by=memory) previews=47 (limited_by=memory)
```

## Planning rules

1. **Reserve 20% headroom.** The alert threshold is 80% of
   `max_connections`; keeping the same reserve for CPU/memory/pods leaves room
   for rollout surges, builds, and reschedules. Treat a target as a ceiling,
   not a target to run at.
2. **Set explicit environment requests.** Without requests, Kubernetes
   cannot bin-pack environment pods and this plan falls back to your assumed
   unit. If you set `cpu_request`/`memory_request` on an environment, pass
   the same values to `--environment-cpu`/`--environment-memory`.
3. **Scale the control plane vertically first, then by replicas.** The default
   HPA allows 5 replicas, inside the 8-replica Postgres budget at 10
   connections per replica.
4. **Watch the four bottlenecks together:** node memory/CPU requests, pod
   slots, Postgres connection saturation, and PVC/node-storage usage. In the
   dev cluster and the 2 vCPU target, CPU or memory is the first limit; at
   larger shapes the Postgres alert and disk (images, backups, logs, build
   cache) become the next constraints.
5. **Keep transient tenants out of the steady-state math.** A build can
   consume 2 CPU / 4Gi and 10Gi ephemeral; schedule at most one per
   environment and leave enough slack for a build plus rollout pods.
6. **Reverb and workers are additional.** Each managed Reverb pod and each
   queue worker/scheduler pod adds one pod plus its own memory; count them as
   extra environments in the footprint (or raise the unit flags) when sizing
   an always-on app.
7. **Remote edges:** each cluster needs its own gateway; route traffic is
   served from the app's cluster, so size each cluster's capacity separately.
   `docs/14` §9 and the fleet rehearsal cover API-side token/approval load.

## Known gaps in the model

- Managed database/cache/queue Deployments from the operator do not declare
  default CPU/memory requests yet; the plan uses explicit platform/unit flags
  instead of claiming precise tenant DB footprints.
- The API throughput baseline is from a small catalog on kind; re-run
  `scripts/fleet-rehearsal.py` on the target base URL and compare latency,
  `budget_used`, and `/metrics` saturation before changing the numbers.
- Gateway, build, and multi-node distribution benchmarks are not part of this
  snapshot. Multi-node HA validation remains blocked on infrastructure.
