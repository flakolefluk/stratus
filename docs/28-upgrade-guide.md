# Upgrade guide

> How to move a Stratus install between releases without breaking tenants or
> agents.

## 1. Before an upgrade

- Read `CHANGELOG.md` and `docs/18-release-notes.md` for compatibility breaks.
- Back up the control-plane Postgres **and** the sealing key
  (`STRATUS_SECRET_KEY_FILE`); sealed values are unreadable without the key.
  Rotate the sealing key with the two-key procedure in `docs/36` section 7.
  `./scripts/backup-control-plane.sh backup` writes a mode-0600 SQL dump and
  `.sha256` sidecar (`--url` for an external database); rehearse a restore with
  `restore <dump> --database stratus_restore_check` (see `docs/27`).
- Record the current image digests and chart values. Pin all four first-party
  images (`image.digest`, `operator.image.digest`, `gateway.image.digest`,
  `operator.wakeProxyImage.digest`; `sha256:<64 hex>`) in `my-values.yaml`;
  each digest takes precedence over its tag and renders `repository@digest`.
  `docs/12` and the chart README have copy-paste commands.
- Run `make doctor` and `make ci` on the current release; fix drift first.
- Announce agent token/approval impacts to fleet owners.

## 2. Order of operations

1. Back up Postgres and the sealing key (section 1); record current digests and
   values. Rehearse the restore into a scratch database before upgrading.
2. Apply CRD changes from the new chart **before** the rollout. `helm upgrade`
   does not update CRDs under `crds/`; run
   `kubectl apply --server-side --force-conflicts -f deploy/helm/stratus/crds/stratus.yaml`
   (server-side apply avoids the client-side annotation limit). Existing
   Environment CRs stay in place.
3. Drain/scale the control plane to one replica (avoid mixed migrations).
4. Run migrations with the new binary (`stratus migrate --force`; the chart's
   `migrate` init container does this on every rollout unless disabled). An
   upgrade with no new migrations logs `No pending migrations found.`; a
   migration logs `Migrating \`<name>\`...` and `N migration(s) ran.`.
5. Roll the control plane, then the operator(s), then the gateway. With the
   chart, `helm upgrade ... -f my-values.yaml --atomic --wait` (newer Helm:
   `--rollback-on-failure`) rolls the release and rolls back if a pod does not
   become ready. The chart reuses the existing `APP_KEY`/`STRATUS_SECRET_KEY`
   from the release Secret via `lookup`, so sealed values stay readable; do
   not rotate the key during the upgrade.
6. Roll MCP/CLI/clients; regenerate the API client if you use the Rust crate.
7. Verify `/up`, `/api/health`, `/llms.txt`, MCP `/healthz`, doctor, and a Siren
   deploy. Confirm existing organizations, applications, tokens, and org
   secrets survived and audit rows continue.
8. Restore replicas; monitor approvals, usage, webhooks, and error rates.

Migrations are forward-only. Keep the old binary available for a fast rollback
*only if no new migrations ran*; otherwise roll forward. The init container
runs on every pod start, so migrations must stay idempotent.

## 3. Compatibility notes (current)

- **External provider presets (v0.5.0).** External database/cache creation
  accepts a provider preset (databases: `generic`, `aws-rds`, `aws-aurora`,
  `neon`, `planetscale`, `azure-flexible-server`, `gcp-cloud-sql`,
  `digitalocean`; caches: `generic`, `aws-elasticache`, `upstash`,
  `azure-redis`, `gcp-memorystore`, `digitalocean`) that validates the
  engine/URL, applies TLS defaults, and persists `spec.externalProvider` on the
  CR. Re-apply the v0.5.0 CRDs before using the field; no new migrations.
  Deploy responses may include `warnings` (for example a prebuilt image
  without `deployCommand`). The build-cache PVC is now a
  `pre-install,pre-upgrade` hook with `resource-policy: keep` (existing claims
  survive upgrades; a missing PVC is recreated).
- **Laravel Go runtime (v0.4.0).** Go 1.27+ Laravel Go applications
  (`go.laravel.com v0.5.0`) are supported as the third runtime alongside
  Laravel Rust and Laravel PHP. The release adds the `go:1.27-trixie` base
  image to the release manifest; Go builds use `npm ci`/`npm run build` when
  present and `CGO_ENABLED=0 go build`. No new migrations or CRDs.
- **Laravel PHP runtime (v0.3.0).** PHP/Laravel applications (FPM/Octane,
  PHP 8.5/8.6) are supported; Laravel Rust remains supported.
- **Retention tiers (v0.3.0).** New organization fields `retention_tier`
  (`standard`/`extended`/`compliance`) and `usage_retention_days`; existing
  `audit_retention_days` overrides now validate against the platform maximum
  (`STRATUS_AUDIT_RETENTION_MAX_DAYS`, default 365). Defaults stay 90 days.
- **Cost model (v0.3.0).** New optional pricing env vars default to 0; reports
  gain `price_micros`/`cost_micros` fields and CSV columns.
- **Body-bound action approvals (loop 668).** Approvals created before this
  version are invalid; agents must request a new one.
- **Confirm no longer bypasses `require_approval` (loop 666).** Agents that
  relied on `X-Stratus-Confirm` must use approved requests.
- **Unknown application/environment slugs.** Usage returns 404; approval
  filters match nothing (previously both could be treated as "no filter").
- **Client/IP pins.** Tokens with `allowed_clients`/`allowed_ips` reject missing
  headers/addresses.
- **Scope ladder.** `write` is now admin; if you used it for a narrow agent,
  replace with `read`/`deploy`/`manage` as appropriate.
- **MCP profiles.** Default `admin`; set `STRATUS_MCP_PROFILE` for curated
  discovery.
- **Audit client column / usage environment.** Old rows have nulls; filters
  only match new rows.

## 4. Database migrations

List the pending ones before applying:

```sh
stratus migrate --status   # or the framework equivalent
```

Forward-only rules:

- Add columns with defaults/nullability; backfill in a job.
- Do not rename/drop columns in the same release that stops reading them.
- New indexes on large tables use concurrent creation where supported.
- Retention tasks assume the new columns exist; run migrations first.

## 5. Rollback

- Rolling back an application deployment: `stratus rollback <env>` (uses the
  last succeeded release).
- Rolling back the control plane **without new migrations**:
  `helm rollback <release> <revision> -n <namespace> --wait` restores the old
  pods and chart values; data, tokens, and sealed secrets stay intact.
- Rolling back **after a migration ran**: `helm rollback` still restores the
  old pods, but it does not undo the schema or data migration — the migrated
  column/index remains (verified live in loop 771). Roll forward with a fix
  instead. Only restore the pre-upgrade Postgres dump by stopping the control
  plane first and reinstalling the old chart revision; never restore underneath
  a running newer binary.
- Operator/gateway: old image + current CRs is usually safe; check CRD schema
  changes first.
- Agents: rotation overlap keeps old tokens valid for the grace window; update
  `STRATUS_TOKEN` before it ends.

### Upgrade rehearsal

`make upgrade-rehearsal` (`scripts/rehearse-upgrade.sh`) runs the throwaway
rehearsal on kind. By default it resolves the published `v0.1.0` OCI chart and
release images from GHCR, verifies their keyless release-workflow signatures,
and installs the chart digest-pinned in a probe namespace with auth disabled
only for the throwaway probe. It seeds an
organization/application/token/org secret, backs up and restores the database,
upgrades the current repository chart (`0.5.0`; override with
`STRATUS_UPGRADE_V02_VERSION`) with the published images retagged `v0.2`,
checks the migrate init container (a no-op for v0.4.0 and v0.5.0; applying
the v0.3.0 retention-tier migration when upgrading from v0.1/v0.2), keys, and data, rolls
back, then repeats with one simulated pending migration and verifies that
rollback leaves the migrated schema in place. It cleans up its release,
namespace, databases, and image tags on exit. v0.5.0 adds no new migrations,
so the no-op path is the expected production upgrade path from v0.3.0/v0.4.0.

Use `STRATUS_UPGRADE_V01_SOURCE=local` to install the repository chart with
kind `stratus/*:local` images instead (offline/local-image path).
`STRATUS_UPGRADE_VERIFY_SIGNATURES=0` skips cosign verification for pre-signing
probes. The rehearsal reuses the same image content for both chart revisions
and simulates one pending migration; build current Linux images before
rehearsing a full migration jump for a future release. Offline coverage:
`scripts/test-upgrade-rehearsal.py`.

For a real Linux host with k3s (fresh Ubuntu/Debian), run the host rehearsal:

```sh
./scripts/rehearse-upgrade-host.sh   # or: make upgrade-rehearsal-host
```

It downloads the published v0.1.0 release manifest, verifies the chart and all
five release images keyless with cosign, installs the published chart with
bundled CloudNativePG Postgres + Valkey, seeds an org/application/token/org
secret, backs up and restores the database, upgrades to the repository `0.5.0`
chart, checks the migrate init container path and rollback, then simulates one
pending migration and verifies forward-only rollback. By default the v0.2
phase reuses the v0.1.0 image digests; pass `STRATUS_UPGRADE_V02_CP_DIGEST`,
`STRATUS_UPGRADE_V02_GATEWAY_DIGEST`, and
`STRATUS_UPGRADE_V02_WAKE_PROXY_DIGEST` (signed by the `images.yml` main
workflow identity) to exercise newer images. The script installs CNPG and
cert-manager if missing and defaults `KUBECONFIG` to
`/etc/rancher/k3s/k3s.yaml` when present. Live-verified on a temporary Hetzner
cpx22 host in loop 865 (published v0.1.0 → repository 0.2.0 + main images,
backup 113,960 bytes, 100 migrations, both migration phases and rollbacks);
cleanup removes the release and namespace.

### High-availability upgrades

For a multi-node install (3+ nodes, bundled CNPG with `postgres.instances=3`,
`controlPlane.replicas=2`, `gateway.replicas=2`, `operator.replicas=2`):

- Keep `controlPlane.replicas=1` while applying new migrations, then scale out;
  the scheduler sidecar uses database cache locks (`on_one_runner` +
  `without_overlapping`) so tasks run once per minute across replicas.
- Keep `operator.leaderElection=true`; operator replicas coordinate through
  the `<release>-operator` Lease in the release namespace.
- For Postgres HA, run `postgres.instances=3` across three nodes and scale the
  CloudNativePG operator to 2 replicas (`kubectl -n cnpg-system scale
  deployment/cnpg-controller-manager --replicas=2`); CNPG uses its own
  `db9c8771.cnpg.io` leader Lease.
- Bundled Valkey is a single replica and Reverb presence is pinned to one pod;
  use external managed Redis/Valkey for cache HA.
- Live failover evidence is recorded in `docs/07` (loop 866).

## 6. Upgrading agents

- Re-run `stratus mcp-config <client>`; new tools/resources appear by profile.
- Update the CLI/MCP binaries together with the API client.
- Check `docs/16-interface-reference.md` for new operations/tools.
- If you use pinned clients, update `allowed_clients` patterns for new client
  versions (`stratus-mcp/0.5.0` etc.).
- Re-test an approval retry (`--approval`/`_approval`) after upgrading.

## 7. Post-upgrade checks

- `make doctor`; health/`/llms.txt`/MCP 200.
- Deploy Siren to staging; confirm URL 200.
- `stratus fleet` and `/api/usage/api` report the new requests.
- `org-webhook-test` succeeds with a valid signature.
- Approvals expire/remind on schedule; usage/notification prune jobs run.
- No stuck queued deployment or pending approval from the upgrade.

## 8. Versioning policy

See [`docs/38-releasing-and-publishing.md`](38-releasing-and-publishing.md) for
the full release and publishing procedure.

- `v0.x`: schema/behavior may change with release notes and migrations.
- `v1.0`: stable API/CLI/MCP surface; breaking changes require a major version
  and an ADR.
- Chart and images share a version; pin both.
- Keep the last two minor versions' upgrade paths tested. Run
  `make upgrade-rehearsal` before cutting a chart release; the loop record is
  in `docs/07` (loop 771).
