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

1. Drain/scale the control plane to one replica (avoid mixed migrations).
2. Run migrations with the new binary (`stratus migrate --force`; the chart's
   `migrate` init container does this on rollout unless disabled).
3. Roll the control plane, then the operator(s), then the gateway. With the
   chart, `helm upgrade ... -f my-values.yaml --atomic` does the rollout and
   rolls back the release if a pod does not become ready.
4. Roll MCP/CLI/clients; regenerate the API client if you use the Rust crate.
5. Verify health, `/llms.txt`, MCP `/healthz`, doctor, and a Siren deploy.
6. Restore replicas; monitor approvals, usage, webhooks, and error rates.

Migrations are forward-only. Keep the old binary available for a fast rollback
*only if no new migrations ran*; otherwise roll forward.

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
- Rolling back the control plane: restore the pre-upgrade Postgres + old image
  (or previous digest-pinned chart values) only if no migrations ran;
  otherwise roll forward with a fix. `helm rollback` does not undo migrations,
  so stop the control plane before restoring a pre-upgrade dump.
- Operator/gateway: old image + current CRs is usually safe; check CRD schema
  changes first.
- Agents: rotation overlap keeps old tokens valid for the grace window; update
  `STRATUS_TOKEN` before it ends.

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

- `v0.x`: schema/behavior may change with release notes and migrations.
- `v1.0`: stable API/CLI/MCP surface; breaking changes require a major version
  and an ADR.
- Chart and images share a version; pin both.
- Keep the last two minor versions' upgrade paths tested.
