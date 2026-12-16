# Data retention and backups

> What Stratus keeps, for how long, and what you must back up yourself.

## 1. Control-plane data

| Data | Table(s) | Default retention | Mechanism |
| --- | --- | --- | --- |
| Audit events | `audit_logs` | 90 days (`STRATUS_AUDIT_RETENTION_DAYS`) | `prune:audit` daily, checkpoints |
| Resource usage buckets | `usage_records` | 90 days (`STRATUS_USAGE_RETENTION_DAYS`) | `usage:prune` daily 04:10 |
| API usage buckets | `api_usage_records` | 90 days | `usage:prune` |
| Notification deliveries | `notification_deliveries` | 30 days (`STRATUS_NOTIFICATION_RETENTION_DAYS`) | `notifications:prune` daily 04:15 |
| Preview rows | `previews` | TTL (`STRATUS_PREVIEW_TTL_DAYS`, 7) + prune | preview cleanup |
| Deployment history | `deployments` | retention task | `prune_deployments` |
| Approvals | `approvals` | expire via `approvals:expire` (5 min) | TTL, single use |
| Idempotency keys | `resource_idempotency_keys` | 30 days (`STRATUS_IDEMPOTENCY_RETENTION_DAYS`) | daily prune |
| Login attempts | `dashboard_login_attempts` | 15 minutes | rolling cleanup |
| Rotation overlap | `api_tokens.previous_*` | grace window (`STRATUS_TOKEN_ROTATION_GRACE_HOURS`) | `tokens:prune-rotations` daily |

Durability: the control-plane Postgres is the source of truth. **Back it up
with the sealing key**; sealed secrets, snapshots, kubeconfigs, and webhook
secrets are unreadable without that key.

Use `scripts/backup-control-plane.sh` (or `make backup-control-plane`) for the
database:

```sh
./scripts/backup-control-plane.sh backup
# backups/control-plane-stratus-<timestamp>.sql and .sha256, mode 0600

# Rehearse the restore into a throwaway database and verify the table count:
./scripts/backup-control-plane.sh restore backups/control-plane-stratus-*.sql \
  --database stratus_restore_check
```

The default path runs `pg_dump`/`psql` through `kubectl exec` in the local
Postgres (`deploy/stratus-postgres` in `default`, or a CNPG pod). For a
bundled CNPG release or another namespace pass `--namespace` and `--pod`; for
an external database pass `--url`/`STRATUS_CONTROL_PLANE_DATABASE_URL` and use
a host with `pg_dump`/`psql` installed. Restores create a missing database,
refuse to overwrite an existing one without `--force`, and stop on the first
SQL error (`ON_ERROR_STOP=1`). Drop the scratch database when the drill is
done. Back up the sealing key separately; the dump alone cannot unseal data.

### Disaster recovery drill (second cluster with a real registry)

Rehearse the full restore path before relying on a backup:

```sh
make dr-rehearsal   # scripts/rehearse-disaster-recovery.sh
```

The script backs up the dev control-plane Postgres (checksum verified), pushes
the first-party images and a tiny probe app to the dev Zot registry, creates a
throwaway kind cluster with its own standalone Postgres/Valkey, restores the
backup, and installs the chart pulling every image from Zot. It restores the
same `APP_KEY` and sealing key into the release Secret, restarts the control
plane/operator, verifies row counts, token auth, and a dry-run reseal with zero
unopenable snapshots, then creates an environment on the restored `siren` app,
deploys the probe image from Zot, checks a sealed env value was decrypted into
the pod, and confirms the DR gateway serves it. The second cluster, pushed
registry tags, temporary backup, and local probe images are removed on exit;
the global kube context stays on the dev cluster.

The database dump does not contain Kubernetes Secrets or Environment CRs; the
drill recreates workload resources through the API/deploy path (and operators
with the restored key), which is the supported recovery order. Images for the
Postgres/Valkey services are pulled on demand if missing (Docker Hub can be
slow; the first run may take a few minutes).

## 2. Tenant data

- **Databases**: CNPG/MySQL backups (scheduled + manual), verify, restore,
  clone, retention per resource. Backups live in the configured bucket/PVC.
- **Caches/queues**: ephemeral; persistence is best-effort, not a backup.
- **Buckets**: object storage is the customer's; Stratus does not snapshot it.
- **Environment logs**: retained archives with capture/prune; default window
  in settings.
- **Release snapshots**: config snapshots are stored with each deployment for
  rollback; pruned with deployment retention.
- **Preview databases**: branch copies; removed with the preview.

## 3. Backups you must own

- Control-plane Postgres (daily + before upgrades).
- Sealing key file (`STRATUS_SECRET_KEY_FILE`).
- Chart values/secrets and cluster kubeconfigs.
- Registry credentials and image digests for the release.
- DNS zone state and ACME account keys if self-managed.

## 4. Restore order

1. Provision Kubernetes + the Postgres/valkey dependencies.
2. Restore the control-plane Postgres.
3. Restore the sealing key first; then start the control plane.
4. Start the operator(s) with the same key.
5. Reconcile CRs; verify environments and managed resources.
6. Restore tenant databases from their backups if needed.
7. Point DNS/edge at the new gateway; verify TLS.
8. Run `make doctor`, health checks, and a Siren deploy.

## 5. Retention policy decisions

- Audit: keep at least 90 days for investigations; export to an append-only
  bucket for longer.
- Usage: 90 days supports monthly reports and 30-day budgets; extend if
  billing needs history.
- Deliveries: 30 days is enough to debug most webhook outages; extend for
  critical integrations.
- Approvals: do not extend TTL beyond a few days; re-request when stale.
- Tokens: rotate at least as often as the expiry alert window.

## 6. Legal/operational notes

- Deletion is hard delete after retention; export before pruning if records
  are needed.
- Audit integrity checkpoints cover pruned history; do not delete checkpoints
  independently.
- Backups of sealed data are only as safe as the sealing key; store it in a
  separate secret manager.
- Test a restore before relying on the schedule; the launch checklist requires
  one.
