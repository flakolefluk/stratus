# Operations runbook and rehearsals

> Rehearsed on the local kind cluster (`kind-stratus`) on 2026-12-15, loop 765.
> Each scenario below records what was observed, how to recover, and the
> verification that proves recovery. The commands assume the dev stack from
> `docs/08-current-state.md`: `kubectl` context `kind-stratus`, the control
> plane on `127.0.0.1:8000` (`/tmp/stratus-token`), the operator host process,
> and gateway port-forwards `18084`/`18443`.

## Before you start

```sh
kubectl config current-context                 # must be kind-stratus
export STRATUS_TOKEN=$(cat /tmp/stratus-token)
curl -s -H "authorization: Bearer $STRATUS_TOKEN" http://127.0.0.1:8000/api/health
kubectl get pods -n default
kubectl get jobs -A
pgrep -fl 'stratus-(control-plane|operator|mcp)'
df -h /
make doctor
```

`make doctor` is the fastest first-response check: it covers tools, the cluster
API, pod count, Jobs, port-forwards, control-plane health, Siren URLs,
disk headroom, the operator process, and the tree.

## 1. Postgres down (control-plane database)

**Impact.** The control plane cannot authenticate tokens or read its own data;
the API returns 500s. Tenant applications that use a database hosted in the
same Postgres instance fail as well. Existing tenant pods and the gateway stay
up; requests to Siren staging returned 500 because its `siren` database lives
in the same instance.

**Rehearsal (observed).**

- Scaled `deploy/stratus-postgres` to 0; the `55432` port-forward exited.
- `GET /api/health` with a bearer token returned **HTTP 500**
  `{"message":"Server Error"}` (auth middleware hits the database before the
  health handler), `GET /api/organizations` returned **500**, and
  `staging.siren.local` returned **500**.
- Scaled back to 1; `kubectl rollout status deploy/stratus-postgres` completed,
  the `55432` port-forward was restarted, and `/api/health` returned **200**
  `{"status":"ok","database":true,"organizations":1,"version":"0.1.0"}`.
- Organizations count stayed 1 and staging returned **200** again; no data was
  lost and no manual control-plane restart was needed.

**Recovery.**

```sh
kubectl get deploy,pods,pvc -n default | grep postgres
kubectl scale deploy stratus-postgres --replicas=1
kubectl rollout status deploy/stratus-postgres --timeout=180s
# re-establish the dev port-forward if it dropped
nohup kubectl port-forward svc/stratus-postgres 55432:5432 \
  >/tmp/postgres-forward.log 2>&1 &
for i in $(seq 1 30); do nc -z -w 1 127.0.0.1 55432 && break; sleep 1; done
curl -s -H "authorization: Bearer $STRATUS_TOKEN" \
  http://127.0.0.1:8000/api/health
curl -s -o /dev/null -w '%{http_code}\n' -H 'Host: staging.siren.local' \
  http://127.0.0.1:18084/siren
```

If the pod is crashlooping, check `kubectl logs deploy/stratus-postgres` and
the PVC. If the volume is lost, restore from the backup procedure in
`docs/27-data-retention-and-backups.md` with
`scripts/backup-control-plane.sh restore`, then verify migrations and the
health/organization counts. Alerting: `StratusHighErrorRate` covers the 5xx
ratio; `StratusControlPlaneDown` fires only when the control-plane process
itself is not scraped.

## 2. Operator down (control-plane host process)

**Impact.** Running Deployments, Services, pods, and gateway routes keep
working. Changes to `Environment` (and other Stratus CRs) are not reconciled:
new environments create no Deployment, and deploys can stall waiting for
rollout status. The control-plane API still responds unless its own process is
down.

**Rehearsal (observed).**

- Stopped `/tmp/stratus-operator`; `make doctor` reported
  `FAIL no operator process (environment CRs will not reconcile)`.
- Applied a throwaway `Environment` CR `runbook-op-probe`. After 6 seconds:
  `kubectl get deploy runbook-op-probe` → `NotFound`, CR `.status` empty.
- Started the operator detached:

  ```sh
  cd /Users/ignaciofalk/dev/personal/laravel-oc
  RUST_LOG=info STRATUS_SECRET_KEY_FILE=/tmp/stratus-key \
    nohup /tmp/stratus-operator >/tmp/stratus-operator.log 2>&1 &
  ```

  Within ~2 seconds it logged `environment reconciled
  environment=runbook-op-probe`, created `runbook-op-probe` Deployment
  (`1/1`) and pod (`1/1 Running`), and `make doctor` passed again.
- Deleting the CR removed the Deployment and pod; no orphan resources
  remained.

**Recovery.**

```sh
pgrep -fl stratus-operator
# if missing, make sure the sealing key file exists (dev machine: recover
# STRATUS_SECRET_KEY from .dev/env into /tmp/stratus-key, mode 0600), then:
RUST_LOG=info STRATUS_SECRET_KEY_FILE=/tmp/stratus-key \
  nohup /tmp/stratus-operator >/tmp/stratus-operator.log 2>&1 &
sleep 2
kubectl get environments -A
kubectl get pods -n default
make doctor
```

In a chart install the operator runs as a Deployment: restart it with
`kubectl rollout restart deploy/<release>-operator -n <namespace>` and check
its logs. A missing `STRATUS_SECRET_KEY_FILE` silently falls back to `APP_KEY`
for newly started processes; if sealed CR values were written with the key
file, restore the file before restarting the operator.

## 3. Gateway down (edge)

**Impact.** Every host routed through the gateway is unavailable
(`000`/`502`/`503`), including previews and WebSockets. The control-plane API
on `:8000` and tenant pods are unaffected; scaling a tenant workload while the
gateway is down is safe.

**Rehearsal (observed).**

- Scaled `deploy/stratus-gateway` to 0. The Deployment showed `0/0`, the
  Service had no endpoints, and `curl -H 'Host: staging.siren.local'
  http://127.0.0.1:18084/siren` returned `000` (the port-forward dropped).
- During the outage `/api/health` returned **200** and the staging pod stayed
  `1/1 Running`.
- Scaled back to 1, waited for `kubectl rollout status deploy/stratus-gateway`,
  restarted the `18084`/`18443` port-forwards detached, and verified staging
  returned **200** over both HTTP and HTTPS.

**Recovery.**

```sh
kubectl get deploy,pods,endpoints -n default | grep stratus-gateway
kubectl scale deploy stratus-gateway --replicas=1
kubectl rollout status deploy/stratus-gateway --timeout=120s
pkill -f 'kubectl port-forward svc/stratus-gateway' || true
nohup kubectl port-forward svc/stratus-gateway 18084:80 \
  >/tmp/gateway-18084.log 2>&1 &
nohup kubectl port-forward svc/stratus-gateway 18443:443 \
  >/tmp/gateway-18443.log 2>&1 &
curl -s -o /dev/null -w 'http %{http_code}\n' -H 'Host: staging.siren.local' \
  http://127.0.0.1:18084/siren
curl -sk -o /dev/null -w 'https %{http_code}\n' -H 'Host: staging.siren.local' \
  https://127.0.0.1:18443/siren
```

Certificate issuance/rotation restarts the gateway pod by design; re-establish
the `18443` port-forward after a rollout because a service port-forward can
remain bound to the terminating pod. Alerting: `StratusGatewayDown` and
`StratusGatewayHighErrorRate`.

## 4. Webhook endpoint down

**Impact.** Outbound webhook deliveries fail. Each delivery attempt retries 3
times total with 5-second request timeouts and 300 ms / 600 ms backoff, then
records a `failed` row in `notification_deliveries` (visible at
`GET /api/notifications` and the `/notifications` dashboard page). The caller
that triggered the event still gets its normal response.

**Rehearsal (observed).**

- Started a local HTTP 200 listener on `127.0.0.1:19099`, pointed the `local`
  organization's `notification_url` at it, and ran
  `POST /api/organizations/local/webhook-test` →
  `{"delivered":true,"status":200,"attempts":1,"delivery_id":84}`.
- Stopped the listener and ran the same test →
  `{"delivered":false,"status":null,"attempts":3,"delivery_id":85,
  "error":"... Connection refused (os error 61)"}`.
- Restarted the listener and ran the test again →
  `{"delivered":true,"status":200,"attempts":1,"delivery_id":86}`.
- Also rehearsed application-level retry: temporarily set Siren's
  `notifications_url` to the listener, stopped it, and called
  `POST /api/applications/siren/notifications/test` → failed delivery 87
  (`attempts=3`). Restarted the listener and called
  `POST /api/notification-deliveries/87/retry` → new delivery 88,
  `status=delivered, attempts=1, response_code=200`.
- Cleaned up: both URLs restored to `null`, probe delivery rows 84-88 and probe
  audit rows deleted, listener stopped.

**Known gap.** The retry endpoint resolves `delivery.application` as an
application slug, so organization-scoped deliveries (for example
`organization.test`, whose `application` field is the organization slug) return
**404 `application not found`** from `/notification-deliveries/{id}/retry`.
Until that is fixed, recover an organization webhook by restoring the endpoint
and running `stratus org-webhook-test <org>` again; application and approval
deliveries retry normally.

**Recovery.**

```sh
# inspect failures
curl -s -H "authorization: Bearer $STRATUS_TOKEN" \
  'http://127.0.0.1:8000/api/notifications?status=failed&limit=20'
# 1. fix or restart the receiving endpoint (DNS, TLS, listener)
# 2. application/approval delivery: retry the stored payload
curl -s -X POST -H "authorization: Bearer $STRATUS_TOKEN" \
  http://127.0.0.1:8000/api/notification-deliveries/<id>/retry
# 3. organization webhook: send a fresh test after the endpoint is back
curl -s -X POST -H "authorization: Bearer $STRATUS_TOKEN" \
  http://127.0.0.1:8000/api/organizations/<org>/webhook-test
```

Check the stored `error` and `response_code` first: a `failed` row with
connection-refused means the receiver is down; repeated `HTTP 500`s mean the
receiver is unhealthy. Secrets must match on both sides if signature
verification fails.

## 5. Disk full

**Impact.** On a node with a full root/data filesystem, writes fail with
`No space left on device`; kubelet reports `DiskPressure`, evicts pods, and
image pulls/builds fail. The control plane loses database writes if its
Postgres volume is full; builds and command Jobs fail at their ephemeral
storage limit.

**Rehearsal (observed).** To avoid filling the dev node's shared root
filesystem, an isolated 16 MiB tmpfs was mounted inside the kind node at
`/mnt/runbook-full` and filled to 100%:

```sh
docker exec stratus-control-plane sh -c '
  mkdir -p /mnt/runbook-full
  mount -t tmpfs -o size=16m tmpfs /mnt/runbook-full
  dd if=/dev/zero of=/mnt/runbook-full/fill bs=1M count=17
  dd if=/dev/zero of=/mnt/runbook-full/overflow bs=1M count=1
'
# second dd: "dd: error writing .../overflow: No space left on device"
```

`df -h /mnt/runbook-full` showed `16M 16M 0 100%`. Removing the files and
unmounting returned usage to `0%`; the node root stayed at 5.5 GiB available,
`DiskPressure` stayed `False`, and `/api/health`, staging HTTP, and staging
HTTPS all stayed **200** throughout. The cleanup path is the recovery: free the
files, verify `df`, then re-check pods and jobs.

**Detection and recovery on a real host.**

```sh
# node-level free space and pressure
df -h /
kubectl get nodes -o wide
kubectl describe node <node> | grep -A5 -i 'DiskPressure\|ephemeral'
# on the node (kind: docker exec <kind-node> sh):
du -xhd2 / | sort -rh | head -20
# containers/host dev machine (kind):
docker system df
docker image prune -a -f
docker builder prune -f
# pod-level storage limits
kubectl get pods -A -o wide
kubectl describe pod <pod> | grep -i evict
```

Free space in this order: stale cargo targets (`${TMPDIR}/opencode/*`), Docker
images/build cache (do not prune images a scale-to-zero app needs, e.g.
`siren:linux`), completed Job pods and temporary files, then log archives and
unreferenced PVCs. After space is restored, wait for kubelet eviction pressure
to clear (`DiskPressure=False`) and restart any evicted Deployments or Jobs;
for a full Postgres volume, verify the data directory and health after
cleanup, and restore from backup if the database refused writes during the
outage.

## Post-rehearsal state (loop 765)

After all five rehearsals: 6 pods in `default` (`smoke`, `staging`,
`staging-reverb`, gateway, Postgres, Valkey), production at 0, 0 Jobs, no
`runbook-op-probe` CR/Deployment/pod, no probe deliveries or audit rows,
staging and HTTPS **200**, `/api/health` **200**, operator restarted (pid
42073), port-forwards on `55432`/`56379`/`18084`/`18443` up, disk ~6.1 GiB
free.
