# Operations runbook and rehearsals

> Rehearsed on the local kind cluster (`kind-stratus`) on 2026-12-15: failure
> scenarios in loop 765, break-glass admin recovery and sealing key rotation in
> loop 767. Each section records what was observed, how to recover, and the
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
- Also rehearsed organization-level retry: stopped the listener, ran
  `POST /api/organizations/local/webhook-test` → failed delivery 89
  (`attempts=3`), restarted the listener, and called
  `POST /api/notification-deliveries/89/retry` → new delivery 94 with
  `application=local`, `event=organization.test`, `status=delivered`,
  `attempts=1`, `response_code=200`. Retried rows keep the original
  application/event metadata so owner checks and delivery filters still work.
- Cleaned up: both URLs restored to `null`, probe delivery rows 84-94 and probe
  audit rows deleted, listener stopped.

**Recovery.**

```sh
# inspect failures
curl -s -H "authorization: Bearer $STRATUS_TOKEN" \
  'http://127.0.0.1:8000/api/notifications?status=failed&limit=20'
# 1. fix or restart the receiving endpoint (DNS, TLS, listener)
# 2. retry the stored payload (application, approval, or organization delivery)
curl -s -X POST -H "authorization: Bearer $STRATUS_TOKEN" \
  http://127.0.0.1:8000/api/notification-deliveries/<id>/retry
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

## 6. Break-glass admin recovery

**When to use.** No one can sign in as an organization owner/admin (lost
password, lost 2FA device or mailbox, deleted admin account, or a broken SSO
setup), and you need to restore administrative access without losing data.

**Access model.** A dashboard user is a platform administrator when they hold
`organization:manage` in any organization (`owner`/`admin` or a custom role
with that permission). An **unbound** API token (no `user` binding) with the
`admin` capability (`scopes: ["read", "admin"]`; legacy `write` also ranks as
admin) is a platform credential and can manage users, memberships, and tokens
even when no human can sign in. The legacy shared dashboard password
(`STRATUS_DASHBOARD_PASSWORD`) creates an operator-wide session when signed in
with a blank email. Keep one unbound human admin token offline (password
manager or sealed secret), separate from the cluster, and rotate it after any
use in an incident.

Rehearsed on the dev stack with a throwaway user: member → 403 on `/users`;
promoted to `owner` → 200 on `/users`; password resets revoked existing
sessions; SQL promotion took effect without re-login.

### 6a. Primary path — offline platform admin token

Use the `stratus` CLI or equivalent `curl` calls with the break-glass token.
Note that an offline token with `admin` scope is unlimited by default; avoid
attaching it to an agent or an organization scope.

```sh
export STRATUS_TOKEN='<offline-break-glass-token>'
export STRATUS_API_URL='http://127.0.0.1:8000'   # chart: forwarded control-plane service

# inspect accounts and memberships
stratus users
stratus members <organization-slug>

# create a replacement human admin and make them an owner
stratus user-create --name 'Recovery Admin' --email admin@example.com \
  --password '<long-password>'
stratus member-add <organization-slug> --user admin@example.com --role owner

# or promote an existing user / reset their password
stratus member-role <organization-slug> --membership <membership-id> --role owner
stratus user-password <user-id> --password '<new-long-password>'
```

`stratus user-password` bumps the user's `session_version` and writes a
`user.password_updated` audit row, so every existing dashboard session is
revoked; the user then signs in with the new password. If the user also has
2FA enabled and their mailbox is unavailable, clear the flag as the final
administrative step (and audit the reason in your incident notes):

```sh
# dev stack; chart use: kubectl -n <ns> exec <release>-postgres-1 -- \
#   psql -U <postgres.username> -d <postgres.database>
kubectl -n default exec deploy/stratus-postgres -- \
  psql -U postgres -d stratus -c \
  "update users set two_factor_enabled=false where email='admin@example.com';"
```

If the user's password is unknown and mail delivery works, the normal
`/forgot-password` flow is enough (60-minute single-use link, logged to
`/tmp/stratus-control-plane.log` when `MAIL_MAILER=log`); a completed reset also
bumps `session_version` and writes `user.password_reset`.

### 6b. Secondary path — shared dashboard password

If the offline token is gone but the cluster is up, read the chart-managed
dashboard password from the release Secret and sign in with a **blank email**:

```sh
kubectl -n <namespace> get secret <release>-secrets \
  -o jsonpath='{.data.STRATUS_DASHBOARD_PASSWORD}' | base64 -d; echo
```

That legacy session has operator-wide access (no `user` binding). Use it to
create a real admin via `/users`, add an owner membership, then rotate
`secrets.dashboardPassword` and run `helm upgrade` so the pod rolls. In the dev
stack the password is `stratus-dev` (from `/tmp/start-cp-keyfile.sh`).

### 6c. Last resort — direct database recovery

Use only when both credentials above are lost and mail is unavailable. The
control-plane Postgres is reachable through `kubectl exec`; this is a cluster
admin action. Promote an existing user, disable their 2FA, and revoke sessions:

```sh
NS=default
PG="deploy/stratus-postgres"   # chart: <release>-postgres-1, user <postgres.username>
kubectl -n "$NS" exec "$PG" -- psql -U postgres -d stratus -Atc \
  "select u.id, u.email, m.id, m.role from users u
   join memberships m on m.user_id = u.id order by u.id;"

kubectl -n "$NS" exec "$PG" -- psql -U postgres -d stratus -c \
  "update users set two_factor_enabled=false,
     session_version=session_version+1 where email='admin@example.com';"
kubectl -n "$NS" exec "$PG" -- psql -U postgres -d stratus -c \
  "update memberships set role='owner'
   where user_id=(select id from users where email='admin@example.com')
     and organization_id=<organization-id>;"
```

Then reset the password through `/forgot-password` if mail works. If you also
need an API credential immediately, mint a temporary unbound platform token by
inserting its SHA-256 hash (the plaintext is never stored; delete the row after
use):

```sh
TOKEN="stratus_$(python3 -c 'import secrets,string; print("".join(secrets.choice(string.ascii_letters+string.digits) for _ in range(40)))')"
HASH=$(printf '%s' "$TOKEN" | shasum -a 256 | awk '{print $1}')
kubectl -n "$NS" exec "$PG" -- psql -U postgres -d stratus -c \
  "insert into api_tokens (name, token_hash, scopes, actor, created_at, updated_at)
   values ('break-glass', '$HASH', 'read,admin', 'human', now(), now());"
echo "export STRATUS_TOKEN='$TOKEN'"
# later: delete from api_tokens where name='break-glass';
```

Cleanup and follow-up: remove throwaway recovery accounts, rotate the
break-glass token and shared dashboard password, review
`GET /api/audit-logs?action=user.*` and `token.*` for the recovery window, and
confirm the new admin can sign in before ending the incident.

## 7. Sealing key rotation

The sealing key encrypts three surfaces with AES-256-GCM: staged `pending.env`
in Postgres (`environments.settings`), sensitive `env` values in every
`Environment`/`Preview`/`Reverb` CR, and release config snapshots in
`deployments.config`. The control plane and **every** operator (including
remote-cluster operators) must share the same current key. Resolution order for
the current key is `STRATUS_SECRET_KEY_FILE` → `STRATUS_SECRET_KEY` →
`APP_KEY`; retired keys are read from `STRATUS_SECRET_KEY_PREVIOUS_FILE`
(comma/newline), `STRATUS_SECRET_KEY_PREVIOUS` (comma), `APP_PREVIOUS_KEYS`,
and finally `APP_KEY`. Key material is `base64:<44-char>` or 64 hex chars.

`maintenance:reseal-secrets` (`POST /api/maintenance/secrets/reseal`) is
idempotent: plaintext sensitive values are sealed, previous-key values move to
the current key, current-key values are untouched, and unopenable values are
reported. Re-sealing changes ciphertext only; pods do not roll because the
decrypted plaintext is unchanged.

**Generate a key:**

```sh
openssl rand -base64 32 | sed 's/^/base64:/' > /tmp/stratus-key.new
chmod 600 /tmp/stratus-key.new
```

**Dev host stack (rehearsed).** Save the old key, install the new one, start
both processes with the old key as `STRATUS_SECRET_KEY_PREVIOUS`, and keep the
control plane and operator restart commands detached (`nohup`):

```sh
export STRATUS_TOKEN=$(cat /tmp/stratus-token)
OLD=$(cat /tmp/stratus-key)
cp /tmp/stratus-key.new /tmp/stratus-key

pkill -f '^/tmp/stratus-control-plane$' || true
pkill -f '^/tmp/stratus-operator$' || true
STRATUS_SECRET_KEY_PREVIOUS="$OLD" nohup /tmp/start-cp-keyfile.sh >/dev/null 2>&1 &
RUST_LOG=info STRATUS_SECRET_KEY_FILE=/tmp/stratus-key \
  STRATUS_SECRET_KEY_PREVIOUS="$OLD" \
  nohup /tmp/stratus-operator >/tmp/stratus-operator.log 2>&1 &
for i in $(seq 1 30); do
  curl -sf -H "authorization: Bearer $STRATUS_TOKEN" \
    http://127.0.0.1:8000/api/health && break
  sleep 1
done

# 1. preview, 2. apply, 3. confirm idempotent
for body in '{"dry_run":true}' '{"dry_run":false}' '{"dry_run":true}'; do
  curl -s -X POST -H "authorization: Bearer $STRATUS_TOKEN" \
    -H 'Content-Type: application/json' -d "$body" \
    http://127.0.0.1:8000/api/maintenance/secrets/reseal; echo
done
```

The first dry run lists `cr_values` and `snapshot_values` to move; the apply
moves them; the second dry run reports `0` (and `unopenable: []`). Verify
`/api/health`, `staging.siren.local` over HTTP/HTTPS, and that the operator log
has no decrypt errors. Then drop the retired key: restart both processes with
only `/tmp/stratus-key` (no `STRATUS_SECRET_KEY_PREVIOUS`), re-run the dry run
(expect `0`), and verify staging/HTTPS again. In the rehearsal, rotating
K0 → K1 moved **12 CR values + 6 snapshots**, the second dry run reported 0,
dropping K0 left staging **200** and reseal at 0; rotating K1 → K0 moved the
same 12 + 6 back and restored the original dev key.

**Chart install.** Both the control plane and operator read the
`<release>-secrets` Secret via `envFrom` (or the mounted key file when
`secrets.keyFile.secretName` is set). Patch the current key and add the retired
key temporarily, roll both Deployments, run the same reseal calls through a
port-forward to the control-plane Service, then remove the retired entry and
roll again:

```sh
NS=stratus-system
SEC=stratus-secrets              # <release>-secrets
OLD=$(kubectl -n "$NS" get secret "$SEC" \
  -o jsonpath='{.data.STRATUS_SECRET_KEY}' | base64 -d)
NEW=$(openssl rand -base64 32 | sed 's/^/base64:/')

kubectl -n "$NS" patch secret "$SEC" --type merge -p \
  "{\"stringData\":{\"STRATUS_SECRET_KEY\":\"$NEW\",\"STRATUS_SECRET_KEY_PREVIOUS\":\"$OLD\"}}"
kubectl -n "$NS" rollout restart deploy/stratus-control-plane deploy/stratus-operator
kubectl -n "$NS" rollout status deploy/stratus-control-plane --timeout=180s
kubectl -n "$NS" rollout status deploy/stratus-operator --timeout=180s

nohup kubectl -n "$NS" port-forward svc/stratus-control-plane 18000:80 \
  >/tmp/cp-forward.log 2>&1 &
for body in '{"dry_run":true}' '{"dry_run":false}' '{"dry_run":true}'; do
  curl -s -X POST -H "authorization: Bearer $STRATUS_TOKEN" \
    -H 'Content-Type: application/json' -d "$body" \
    http://127.0.0.1:18000/api/maintenance/secrets/reseal; echo
done

# after the apply and a clean dry run, drop the previous key and roll again
kubectl -n "$NS" patch secret "$SEC" --type json \
  -p '[{"op":"remove","path":"/data/STRATUS_SECRET_KEY_PREVIOUS"}]'
kubectl -n "$NS" rollout restart deploy/stratus-control-plane deploy/stratus-operator
kubectl -n "$NS" rollout status deploy/stratus-control-plane --timeout=180s
```

The next `helm upgrade` preserves the patched `STRATUS_SECRET_KEY` because the
chart's Secret template reads the existing value from the cluster. When
`secrets.keyFile.secretName` is used, patch that external Secret with the new
key and add `STRATUS_SECRET_KEY_PREVIOUS` to `<release>-secrets` for the
transition; the shared crate reads previous keys from the environment even
when the current key comes from the mounted file. For Vault Transit
(`vault:v1:` ciphertext), rotate/re-encrypt the ciphertext in Vault (or write
the new ciphertext to the key file/Secret) and keep the old ciphertext
reachable through `STRATUS_SECRET_KEY_PREVIOUS` while `STRATUS_KMS_URL`,
`STRATUS_KMS_TOKEN`, and `STRATUS_KMS_TRANSIT_KEY` can unwrap both; a failed
unwrap aborts boot. Back up the new key with the control-plane Postgres and
never drop the old key until the post-drop dry run reports no unopenable
values.

## Post-rehearsal state (loop 767)

Break-glass rehearsal: throwaway `bg-probe@example.test` (id 45) created via
the platform token, member → `/users` 403, promoted to owner → 200, sign-out-
everywhere and admin/self-service/email password resets revoked old sessions
(including the fixed password-login `session_version` path), SQL promotion
worked without re-login, and a temporary SQL-minted token returned 200. Probe
user, memberships, password resets, tokens, and probe audit rows were deleted.
Key rotation: K0 → K1 → K0 with previous keys moved 12 CR values + 6 snapshots
each way; every dry run after apply was 0, health/staging HTTP+HTTPS stayed
200, operator logs had 0 decrypt errors, and `/tmp/stratus-key` was restored to
K0 with temporary keys removed. Final: 6 pods, 0 Jobs, 0 probe users, disk
~5.9 GiB.

## Post-rehearsal state (loop 765)

After all five rehearsals: 6 pods in `default` (`smoke`, `staging`,
`staging-reverb`, gateway, Postgres, Valkey), production at 0, 0 Jobs, no
`runbook-op-probe` CR/Deployment/pod, no probe deliveries or audit rows,
staging and HTTPS **200**, `/api/health` **200**, operator restarted (pid
42073), port-forwards on `55432`/`56379`/`18084`/`18443` up, disk ~6.1 GiB
free.

## 8. Second-cluster disaster recovery drill

`make dr-rehearsal` (`scripts/rehearse-disaster-recovery.sh`) backs up the dev
control-plane Postgres, pushes the first-party images and a probe app to Zot,
creates a throwaway second kind cluster with standalone Postgres/Valkey,
restores the backup, restores the sealing/APP keys, verifies token auth and
sealed snapshot decryption, deploys the probe app from Zot, checks the DR
gateway, and cleans up on exit. It never changes the global kube context. See
`docs/27` for the drill details and `docs/07` loop 774 for the verified output.
