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
upgrades the current repository chart (`0.2.0`; override with
`STRATUS_UPGRADE_V02_VERSION`) with the published images retagged `v0.2`,
verifies the migrate init container (`No pending migrations found.`), keys,
and data, rolls back, then repeats with one simulated pending migration and
verifies that rollback leaves the migrated schema in place. It cleans up its
release, namespace, databases, and image tags on exit. v0.2.0 adds no new
migrations, so the no-op path is the expected production upgrade path.

Use `STRATUS_UPGRADE_V01_SOURCE=local` to install the repository chart with
kind `stratus/*:local` images instead (offline/local-image path).
`STRATUS_UPGRADE_VERIFY_SIGNATURES=0` skips cosign verification for pre-signing
probes. The rehearsal reuses the same image content for both chart revisions
and simulates one pending migration; build current Linux images before
rehearsing a full migration jump for a future release. Offline coverage:
`scripts/test-upgrade-rehearsal.py`.

## 6. Upgrading agents

- Re-run `stratus mcp-config <client>`; new tools/resources appear by profile.
- Update the CLI/MCP binaries together with the API client.
- Check `docs/16-interface-reference.md` for new operations/tools.
- If you use pinned clients, update `allowed_clients` patterns for new client
  versions (`stratus-mcp/0.2.0` etc.).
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
