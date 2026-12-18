# Releasing and publishing

> **Status: pre-release.** No git tags and no GitHub Releases exist yet.
> `main` publishes development artifacts to GHCR; semantic version tags are
> reserved for future tagged releases. This document records how publishing
> works today, how to consume and verify artifacts, and the release procedure
> to follow once release automation is added.

Related docs: [`docs/12-first-install.md`](12-first-install.md) for installing
a cluster, [`docs/18-release-notes.md`](18-release-notes.md) for release
notes, [`docs/23-launch-checklist.md`](23-launch-checklist.md) for launch
gates, [`docs/28-upgrade-guide.md`](28-upgrade-guide.md) for upgrades, and
[`docs/adr/0008-image-and-chart-distribution.md`](adr/0008-image-and-chart-distribution.md)
for the registry decision.

## 1. Terminology: dev builds vs releases

| Artifact | Current dev publishing (`main`) | Release publishing (planned) |
|---|---|---|
| Runtime images (`control-plane`, `operator`, `gateway`, `wake-proxy`) | `:main` moving alias + `:sha-<full 40-char commit SHA>` immutable tag | `:X.Y.Z` immutable version tag from a `vX.Y.Z` git tag, plus `sha-<full SHA>` |
| Helm chart | `oci://ghcr.io/flakolefluk/stratus/charts/stratus:<chart-version>-dev.g<full SHA>` | `oci://ghcr.io/flakolefluk/stratus/charts/stratus:<version>` |
| Base images (`rust:1.100-bookworm`, `php:*-bookworm`) | Toolchain tags rebuilt on base-image changes | Same toolchain tags; record digests in the release manifest |
| GitHub Release / git tag | None | Annotated tag `vX.Y.Z` + GitHub Release with artifacts and checksums |

**`0.1.0` is not a release yet.** Tags such as `ghcr.io/flakolefluk/stratus/control-plane:0.1.0`
and `charts/stratus:0.1.0` that exist in GHCR were created before the
pre-release tag policy and are legacy dev artifacts; they are not immutable
release artifacts. New dev pushes never publish a chart-version tag.

## 2. How publishing works today

### 2.1 Workflows

- **`.github/workflows/ci.yml`** runs on every
  push to `main` and on pull requests. It runs local CI checks (domain, YAML,
  shell, CLI/MCP/gateway, Terraform provider, SBOM/secret scan, control plane +
  operator). It does not publish. Workflow-level concurrency on
  `ci-${{ github.ref }}` with `cancel-in-progress: true` cancels superseded CI
  runs for the same ref.
- **`.github/workflows/images.yml`** runs on
  pushes to `main` touching build inputs, and on `workflow_dispatch`. It builds
  and publishes runtime images, base images, and the Helm chart.
- **`.github/workflows/provider-release.yml`**
  runs on tags `terraform-provider/v*` and creates a draft GitHub Release with
  Terraform provider archives, SBOM, secret scan, manifest, and checksums. No
  such tag has been pushed yet.
- **`.github/workflows/release.yml`** does
  **not exist yet**. The tag-triggered Stratus release workflow described in
  section 5 is still to be implemented.

### 2.2 Changed-image detection

The `changes` job in `images.yml` diffs `before..head` on push (ignoring
Markdown files) and selects only affected jobs:

| Component | Inputs that trigger a rebuild |
|---|---|
| `control-plane` | `apps/control-plane/**`, `crates/domain/**`, `crates/secrets/**`, `packages/api/openapi.yaml`, `Cargo.toml`, `Cargo.lock` |
| `operator` | `services/operator/**`, `crates/domain/**`, `crates/secrets/**`, `Cargo.toml`, `Cargo.lock` |
| `gateway` | `services/gateway/**`, `crates/domain/**`, `Cargo.toml`, `Cargo.lock` |
| `wake-proxy` | `services/wake-proxy/**` |
| `rust-base` | `deploy/images/rust/Dockerfile` |
| `php-base` | `deploy/images/php/Dockerfile`/nginx/php-fpm/php.ini/entrypoint (FPM tags) or `Dockerfile.octane`/php.ini/entrypoint (Octane tags) |
| `chart` | `deploy/helm/**` and chart/release/signing/SBOM/docs/release-script inputs |

Markdown-only changes do not trigger `images.yml`. `workflow_dispatch` forces
**all** images and the chart (useful for recovery or verification; slow because
it rebuilds every multi-arch image under QEMU, so prefer normal pushes).
`workflow_dispatch` also bypasses path filters.

### 2.3 Publishing order and concurrency

- **CI:** newer commits cancel older CI on the same ref (safe — CI publishes
  nothing).
- **Images:** each publishing job has a job-level concurrency group with
  `cancel-in-progress: false`:
  - `image-<name>-${{ github.ref }}` for first-party runtime images
  - `image-rust-base-${{ github.ref }}`
  - `image-php-<tag>-${{ github.ref }}`
  - `chart-${{ github.ref }}`
  
  This serializes publishes for the same image/tag so an older run cannot
  finish last and overwrite `main` or another mutable tag. Do not cancel a
  publishing run while it is pushing; let it finish or wait for the queued run.
- **Atomicity caveat:** images and chart published from `main` are independent
  snapshots. If one merge changes `control-plane` and another changes
  `operator`, their `sha-*` tags are different commits and there is no single
  release snapshot. Use the same-commit `sha-*` tags or wait for a tagged
  release for reproducible combinations.

### 2.4 What each run publishes

**Runtime images** (`ghcr.io/flakolefluk/stratus/<name>`):

- `main` — moving development alias
- `sha-<full 40-char commit SHA>` — immutable per-commit tag

Each build is multi-arch (`linux/amd64,linux/arm64`), has OCI source labels,
records its manifest digest in `dist/build-<name>.json`, and publishes the
following supply-chain artifacts:

- keyless cosign signature over the image digest (GitHub Actions OIDC →
  Sigstore Fulcio/Rekor), verified in CI
- keyless CycloneDX SBOM attestation from `dist/sbom.cdx.json`, verified in CI
- SBOM and secret-scan report uploaded as workflow artifacts

**Base images:**

- `ghcr.io/flakolefluk/stratus/rust:1.100-bookworm`
- `ghcr.io/flakolefluk/stratus/php:{8.5,8.6}-{fpm,octane}-bookworm`

These keep semantic toolchain tags (they are build/runtime infrastructure, not
per-commit app releases), are signed/attested the same way, and are rebuilt
only when their Dockerfiles/config inputs change. Runtime specs reference them
by tag today; a future release manifest should record the exact base-image
digests used.

**Helm chart:**

- Dev version: `<Chart.yaml version>-dev.g<full commit SHA>`, for example
  `0.1.0-dev.g<40 hex>`
- Pushed to `oci://ghcr.io/flakolefluk/stratus/charts/stratus:<dev version>`
  by `scripts/chart-publish.sh` with `STRATUS_CHART_VERSION` set by the workflow
- Packaged with SBOM, secret scan, `release-manifest.json`, `SHA256SUMS`,
  versioned docs archive, release tarball, and keyless signature + SBOM
  attestation; `dist/chart-digest.txt` holds the pushed manifest digest and the
  `release-chart` artifact uploads the bundle

Main pushes never publish `0.1.0` for runtime images or the chart. Version
`0.1.0` is reserved for the first tagged release.

### 2.5 Local equivalents

- `make ci` — full local release gate (fmt, clippy, tests, chart, docs,
  secret scan, shell/YAML); Git source of truth for what must pass before a
  release. `make docs-check` verifies links and docs-site determinism.
- `make ghcr-rehearsal` (`scripts/rehearse-ghcr-install.sh`) — resolves chart
  and image digests from GHCR, verifies keyless signatures, installs the
  digest-pinned signed chart in a throwaway kind namespace, smoke-checks `/up`,
  `/api/health`, gateway, operator and wake-proxy, then cleans up. For a dev
  chart/image pair pass `STRATUS_CHART_VERSION=0.1.0-dev.g<sha>` and
  `STRATUS_IMAGE_TAG=sha-<full sha>`; for releases both default to the
  `Chart.yaml` version.
- `make chart-publish` (`scripts/chart-publish.sh`) — packages the chart with
  release artifacts and pushes to GHCR (`STRATUS_CHART_VERSION` overrides the
  version; `helm registry login ghcr.io` with `packages:write` is required).
- `scripts/cosign-release.sh` — keyless sign/verify and SBOM attest/verify;
  local key mode available with `STRATUS_COSIGN_KEY`.

## 3. Consuming and verifying published artifacts

GHCR packages are public (`github.com/flakolefluk/stratus`, Apache-2.0).
Use a digest wherever reproducibility matters; tags are for discovery.

```sh
# Resolve immutable dev tags to digests
docker buildx imagetools inspect ghcr.io/flakolefluk/stratus/control-plane:main
docker buildx imagetools inspect ghcr.io/flakolefluk/stratus/control-plane:sha-<full-sha>

# Verify keyless signature and SBOM attestation by digest
scripts/cosign-release.sh verify ghcr.io/flakolefluk/stratus/control-plane@sha256:<digest>
scripts/cosign-release.sh verify-sbom ghcr.io/flakolefluk/stratus/control-plane@sha256:<digest>

# Chart (dev version)
docker buildx imagetools inspect ghcr.io/flakolefluk/stratus/charts/stratus:0.1.0-dev.g<full-sha>
scripts/cosign-release.sh verify ghcr.io/flakolefluk/stratus/charts/stratus@sha256:<chart-digest>
scripts/cosign-release.sh verify-sbom ghcr.io/flakolefluk/stratus/charts/stratus@sha256:<chart-digest>
```

`scripts/cosign-release.sh` defaults to verifying the keyless identity
`https://github.com/flakolefluk/stratus/.github/workflows/images.yml@refs/heads/main`.
Release-tag artifacts will be signed by the same workflow at
`@refs/tags/vX.Y.Z`; when verifying a release, override
`STRATUS_COSIGN_IDENTITY_REGEXP` with the tag ref (the future release workflow
must sign and verify with its own tag identity).

Pin installs with chart values `image.digest`, `operator.image.digest`,
`gateway.image.digest`, and `operator.wakeProxyImage.digest` (and
`operator.wakeProxyImage.repository` etc. for a mirror). Tags fall back to
`*.tag`, but digest pinning is the recommended production form. See
`docs/12` for the full `helm upgrade --install` example and
`make ghcr-rehearsal` for a local rehearsal.

## 4. Legacy GHCR tags

Before the pre-release tag policy, `main` builds published `0.1.0`, `main`, and
`sha-<short>` tags, and the chart published `0.1.0`. Those legacy tags are
still in GHCR (for example `control-plane:0.1.0`, `charts/stratus:0.1.0`,
short `sha-9346012`/`sha-9fa66d7`). They are **not releases** and can be left
for provenance or cleaned up via GitHub Packages UI/API with
`write:packages`/`delete:packages` scope. Do not delete toolchain base-image
tags (`rust:1.100-bookworm`, `php:*-bookworm`) or signed image versions that a
release manifest references. Before the first `0.1.0` release, remove any
legacy `0.1.0` tags so the release tag is the only `0.1.0` artifact.

## 5. Cutting a release (planned procedure)

> **Not yet automated; no releases exist.** Do not push a `v*` tag until the
> release workflow is implemented and agreed. The planned process:

1. **Prepare the release commit on `main`**
   - Update `deploy/helm/stratus/Chart.yaml` `version` and `appVersion` to
     `X.Y.Z`.
   - Update `docs/18-release-notes.md` with the release summary and regenerate
     `CHANGELOG.md`.
   - Ensure chart default image tag matches `X.Y.Z` (or update docs to pin
     release digests).
   - Run `make ci` and `make doctor`; fix drift.
   - Complete the cold-install acceptance on a real host (when available) and
     record it in `docs/07` and `docs/23`.
2. **Tag** the release commit with an annotated tag `vX.Y.Z`.
   Protect `v*` tags from force-move; release tags are immutable.
3. **Release workflow on `v*`** (to add as `.github/workflows/release.yml`):
   - Verify `vX.Y.Z` matches `Chart.yaml` `version`; fail on mismatch.
   - Build and publish **all four runtime images** from the tagged commit with
     immutable tag `X.Y.Z` (plus `sha-<full SHA>`); do not publish `main` from
     a tag. Use a per-image concurrency group that does not include the ref so
     a release serializes with any in-flight `main` build of the same image.
   - Build/publish the Helm chart version `X.Y.Z`, attesting/signing it
     keyless. Sign/verify images and chart with the tag workflow identity
     (`@refs/tags/vX.Y.Z`).
   - Publish a GitHub Release with the chart `.tgz`, versioned docs archive,
     SBOM, secret scan, `release-manifest.json` (must list image and chart
     digests, commit SHA, base-image digests), `SHA256SUMS`, and release
     bundle. The provider uses its own tag namespace
     (`terraform-provider/vX.Y.Z`).
   - Run `make ghcr-rehearsal` against the released chart and digests before
     announcing the release; record the verification in `docs/07`.
4. **After release**
   - Update `docs/12` with the released version/digests if needed.
   - Keep `main` publishing `main` + `sha-<full>` only; future version tags
     are cut only from the next release commit.

### Release versioning policy

- Semantic versioning `vX.Y.Z`; `v0.x` may break with release notes and
  migrations, `v1.0` freezes API/CLI/MCP contracts (delete/rename only with a
  major bump).
- Chart version and first-party image version match for a release.
- Never overwrite a published version tag; re-run the release workflow only
  with a new version/tag.
- Keep the last two minor upgrade paths tested with `make upgrade-rehearsal`.

## 6. Manual publishing and recovery

If GitHub Actions is unavailable, reproduce the workflow locally:

```sh
# Images (example: one runtime image; use GHCR credentials with packages:write)
docker buildx build --platform linux/amd64,linux/arm64 \
  -f apps/control-plane/Dockerfile \
  -t ghcr.io/flakolefluk/stratus/control-plane:sha-<full-sha> \
  --push .

# Chart + artifacts (version override for dev)
STRATUS_CHART_VERSION=0.1.0-dev.g<full-sha> make chart-publish

# Sign/attest/verify
scripts/cosign-release.sh sign   ghcr.io/flakolefluk/stratus/control-plane@sha256:<digest>
scripts/cosign-release.sh attest-sbom ghcr.io/flakolefluk/stratus/control-plane@sha256:<digest> dist/sbom.cdx.json
scripts/cosign-release.sh verify ghcr.io/flakolefluk/stratus/control-plane@sha256:<digest>
scripts/cosign-release.sh verify-sbom ghcr.io/flakolefluk/stratus/control-plane@sha256:<digest>
```

- Local GHCR login: `docker login ghcr.io` / `helm registry login ghcr.io`
  with a token that has `write:packages` (and `delete:packages` only for
  maintenance).
- Re-run workflow manually: `gh workflow run images.yml --ref main`, then
  `gh run list --workflow Images` and `gh run view <id>`. Manual dispatch
  forces all builds and is expected to take a long time (QEMU multiarch).
- Never cancel an in-flight publishing job; wait for it or cancel only the
  queued successor. CI runs are safe to cancel because they publish nothing.
- If a run fails after pushing some tags, fix the failure and let the next run
  republish; verify the final digest with `docker buildx imagetools inspect`
  and `scripts/cosign-release.sh verify` before using it.

## 7. Checklist (current state)

- [x] Public repository under Apache-2.0; GitHub Actions CI works.
- [x] Keyless cosign signatures + CycloneDX SBOM attestations for published
  images and charts.
- [x] Main dev channel uses `main` + full-commit `sha-<40>` tags; chart dev
  builds use unique `<version>-dev.g<sha>` prereleases.
- [x] GHCR install rehearsal (`make ghcr-rehearsal`) with digest pinning and
  cosign verification.
- [ ] Tag-triggered release workflow (`release.yml`) and immutable `vX.Y.Z`
  images/chart/release manifest — **not implemented; no releases yet**.
- [ ] Real-host cold-install acceptance recorded in `docs/07`.
- [ ] Clean legacy mutable `0.1.0` GHCR tags before the first release.
