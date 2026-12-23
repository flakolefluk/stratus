# Releasing and publishing

> **Status:** v0.1.0 was the first tagged release (2026-12-22); v0.2.0 was
> published on 2026-12-22 (annotated tag `v0.2.0` on `9157f9d2`, Release
> workflow `51055278907` success); v0.3.0 was published on 2026-12-22
> (annotated tag `v0.3.0` on `43803db8`, Release workflow `51100214893`
> success, GitHub Release with 7 assets; bundle verified offline, GHCR digests
> match, and the acceptance host upgraded to v0.3.0); **v0.4.0 was published
> on 2026-12-22** (annotated tag `v0.4.0` on `d1753a01`, Release workflow
> `51160932887` success, GitHub Release with 7 assets; bundle verified
> offline, GHCR digests match, and the acceptance host upgraded to v0.4.0);
> **v0.5.0 was published on 2026-12-23** (annotated tag `v0.5.0` on
> `6204cbca`, Release workflow `51389866324` success, GitHub Release with 7
> assets; bundle verified offline, GHCR digests match, keyless release
> signatures + SBOM attestation verified, and the acceptance host upgraded
> from v0.4.0 with data preserved). `main`
> publishes development artifacts to GHCR; semantic version tags are immutable
> release artifacts. `.github/workflows/release.yml` implements the
> tag-triggered release workflow. This document records how publishing works,
> how to consume and verify artifacts, and the release procedure.

Related docs: [`docs/12-first-install.md`](12-first-install.md) for installing
a cluster, [`docs/18-release-notes.md`](18-release-notes.md) for release
notes, [`docs/23-launch-checklist.md`](23-launch-checklist.md) for launch
gates, [`docs/28-upgrade-guide.md`](28-upgrade-guide.md) for upgrades,
[`docs/adr/0008-image-and-chart-distribution.md`](adr/0008-image-and-chart-distribution.md)
for the platform image/chart registry decision, and
[`docs/adr/0012-application-registry-bundled-or-external.md`](adr/0012-application-registry-bundled-or-external.md)
for the tenant application registry choice (bundled Zot default vs external
registry).

## 1. Terminology: dev builds vs releases

| Artifact | Current dev publishing (`main`) | Release publishing (planned) |
|---|---|---|
| Runtime images (`control-plane`, `operator`, `gateway`, `wake-proxy`, `mcp`) | `:main` moving alias + `:sha-<full 40-char commit SHA>` immutable tag | `:X.Y.Z` immutable version tag from a `vX.Y.Z` git tag, plus `sha-<full SHA>` |
| Helm chart | `oci://ghcr.io/flakolefluk/stratus/charts/stratus:<chart-version>-dev.g<full SHA>` | `oci://ghcr.io/flakolefluk/stratus/charts/stratus:<version>` |
| Base images (`rust:1.100-trixie`, `php:*-trixie`, `go:1.27-trixie`) | Toolchain tags rebuilt on base-image changes | Same toolchain tags; record digests in the release manifest |
| GitHub Release / git tag | None | Annotated tag `vX.Y.Z` + GitHub Release with artifacts and checksums |

**`v0.1.0` is the first tagged release.** Legacy pre-policy runtime/chart
`0.1.0` tags were retired (see section 4); new dev pushes never publish a
chart-version tag or a `0.1.0` runtime tag.

## 2. How publishing works today

### 2.1 Workflows

- **`.github/workflows/ci.yml`** runs on every
  push to `main` and on pull requests. It runs local CI checks (domain, YAML,
  shell, CLI/MCP/gateway, Terraform provider, SBOM/secret scan, vulnerability
  policy gate with a Trivy filesystem scan, control plane + operator). It does
  not publish. Workflow-level concurrency on
  `ci-${{ github.ref }}` with `cancel-in-progress: true` cancels superseded CI
  runs for the same ref.
- **`.github/workflows/images.yml`** runs on
  pushes to `main` touching build inputs, and on `workflow_dispatch` (with
  optional `images` and `force_all` inputs). It builds
  and publishes runtime images, base images, and the Helm chart, and scans
  every pushed image digest with Trivy before the job can succeed.
- **`.github/workflows/provider-release.yml`**
  runs on tags `terraform-provider/v*` and creates a draft GitHub Release with
  Terraform provider archives, SBOM, secret scan, manifest, and checksums. No
  such tag has been pushed yet.
- **`.github/workflows/release.yml`** runs on `v*` tags. It validates the tag
  against `deploy/helm/stratus/Chart.yaml`, builds and publishes all five
  runtime images with immutable `X.Y.Z` and `sha-<full SHA>` tags, scans every
  published image digest with Trivy before the image job succeeds, publishes
  the chart at `X.Y.Z`, signs and attests every artifact keyless with the
  tag workflow identity, verifies the main-published base images, assembles a
  release manifest with pinned image/chart/base-image digests, and publishes
  a GitHub Release. See section 5.
- **`.github/workflows/ghcr-cleanup.yml`** is a manually dispatched,
  confirmation-guarded job that runs `scripts/ghcr-legacy-cleanup.py`; the
  `target` input selects `runtime-legacy` or `bookworm-base-tags`, the default
  dispatch is a read-only plan, and deletion requires both `apply=true` and
  the target's typed confirmation (`delete-legacy-ghcr-tags` or
  `retire-bookworm-base-tags`). See section 4.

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
| `go-base` | `deploy/images/go/Dockerfile` |
| `chart` | `deploy/helm/**` and chart/release/signing/SBOM/docs/release-script inputs |

Markdown-only changes do not trigger `images.yml`. `workflow_dispatch` also
bypasses path filters and offers two inputs:

- `images` — comma/space-separated target selection: `all`, `control-plane`,
  `operator`, `gateway`, `wake-proxy`, `rust-base`, `php-base`,
  `php:8.5-fpm`, `php:8.5-octane`, `php:8.6-fpm`, `php:8.6-octane`,
  `go-base`, `go:1.27`, or `chart`. Unknown selectors fail the `changes` job
  before anything builds.
  When set, this bypasses diff detection and builds exactly the selection.
- `force_all` — boolean (default `false`); when `images` is empty and
  `force_all=true`, rebuild every image and the chart (the old dispatch
  behavior, slow under QEMU multi-arch builds).

When both inputs are empty, a manual dispatch diffs `HEAD^..HEAD` (ignoring
Markdown) just like a push, so re-dispatching a commit only rebuilds its
changed targets; a root commit with no parent falls back to all targets.
Examples: `gh workflow run images.yml -f images=gateway,chart` or
`gh workflow run images.yml -f force_all=true`.

### 2.3 Publishing order and concurrency

- **CI:** newer commits cancel older CI on the same ref (safe — CI publishes
  nothing).
- **Images and Release:** each publishing job has a ref-independent job-level
  concurrency group with `cancel-in-progress: false`:
  - `image-<name>-publish` for first-party runtime images
  - `image-rust-base-publish`
  - `image-php-<tag>-publish`
  - `image-go-<tag>-publish`
  - `chart-publish`
  
  This serializes publishes for the same image/tag across `main` and release
  tags so an older run cannot finish last and overwrite a tag. Do not cancel a
  publishing run while it is pushing; let it finish or wait for the queued run.
  A release run's image jobs also target `X.Y.Z` and `sha-<full SHA>`; never
  reuse a version tag.
- **Atomicity caveat:** images and chart published from `main` are independent
  snapshots. If one merge changes `control-plane` and another changes
  `operator`, their `sha-*` tags are different commits and there is no single
  release snapshot. Use the same-commit `sha-*` tags or wait for a tagged
  release for reproducible combinations.

### 2.4 What each run publishes

**Runtime images** (`ghcr.io/flakolefluk/stratus/<name>`):

- `main` — moving development alias (never published by a release tag run)
- `sha-<full 40-char commit SHA>` — immutable per-commit tag
- `X.Y.Z` — immutable release tag, published only by `release.yml` from a
  `vX.Y.Z` tag

Each build is multi-arch (`linux/amd64,linux/arm64`), has OCI source labels,
records its manifest digest in `dist/build-<name>.json`, and publishes the
following supply-chain artifacts:

- keyless cosign signature over the image digest (GitHub Actions OIDC →
  Sigstore Fulcio/Rekor), verified in CI
- keyless CycloneDX SBOM attestation from `dist/sbom.cdx.json`, verified in CI
- Trivy vulnerability scan of the pushed image digest, enforced by
  `scripts/vuln-gate.py` against `scripts/vulnerability-policy.json`
- SBOM and secret-scan report uploaded as workflow artifacts

**Base images:**

- `ghcr.io/flakolefluk/stratus/rust:1.100-trixie`
- `ghcr.io/flakolefluk/stratus/php:{8.5,8.6}-{fpm,octane}-trixie`
- `ghcr.io/flakolefluk/stratus/go:1.27-trixie`

These keep semantic toolchain tags (they are build/runtime infrastructure, not
per-commit app releases), are signed/attested the same way, and are rebuilt
only when their Dockerfiles/config inputs change. Runtime specs reference them
by tag and declare their `base_image_manifest_key` (`rust`,
`php-{php_version}-{server}`, or `go`).

The control plane can pin build base images to the digests in a release
manifest. Point `STRATUS_BASE_IMAGE_MANIFEST` at a downloaded
`release-manifest.json` (or a mounted copy): build plans look up
`release.base_images` for the runtime, render
`FROM <reference>@sha256:<digest>`, and expose the resolved reference as
`base_image` on the build-plan API alongside the Dockerfile. The manifest must
be a schema-1 `scripts/release-artifacts.py` manifest with exactly the six
base-image entries and matching toolchain suffixes; a malformed or unreadable
manifest fails build plans and deploys (422) instead of silently falling back
to tags. For local/private registries the explicit
`STRATUS_BUILD_BASE_IMAGE` / `STRATUS_BUILD_BASE_IMAGE_PHP` /
`STRATUS_BUILD_BASE_IMAGE_GO` override still wins over the manifest, and may
itself be a `@sha256:` reference.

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
  version, `STRATUS_CHART_OUTPUT` overrides the `dist/` output directory;
  `helm registry login ghcr.io` with `packages:write` is required).
- `make release-dry-run` (`scripts/release-dry-run.sh`) — rehearses the whole
  tagged-release path against a throwaway local Zot repository without pushing
  a git tag: validates the tag with `scripts/verify-release-tag.py`, publishes
  the chart at an explicit `X.Y.Z` version with `scripts/chart-publish.sh`,
  pushes minimal stub manifests for the five runtime and six base images,
  signs and attests every artifact with a throwaway local cosign key, runs
  `scripts/assemble-release.sh` against the real registry, validates
  `release-manifest.json`, `SHA256SUMS`, and the release bundle, and removes
  the throwaway repository. Configure the registry with
  `STRATUS_RELEASE_DRY_RUN_REGISTRY` (default `127.0.0.1:5050`) and
  `STRATUS_RELEASE_DRY_RUN_PREFIX` (default `release-dry-run`); set
  `STRATUS_COSIGN` if cosign is not on `PATH`, and `STRATUS_ZOT_STORAGE` to
  remove the empty local Zot repository directory too.
- `scripts/verify-release.py` — offline release-artifact verifier. Accepts a
  downloaded `stratus-X.Y.Z-release.tar.gz` bundle or an extracted release
  directory and checks `release-manifest.json`, `SHA256SUMS`, and the bundle
  file list without network access. The release dry run uses it to validate
  the assembled bundle.
- `scripts/cosign-release.sh` — keyless sign/verify and SBOM attest/verify;
  local key mode available with `STRATUS_COSIGN_KEY`.

### 2.6 Pinned GitHub Actions and update procedure

Every remote `uses:` reference in `.github/workflows/*.yml` (and any composite
action under `.github/actions/`) is pinned to a full 40-character lowercase
commit SHA with a trailing version comment, for example:

```yaml
- uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7
```

Local actions (`./.github/actions/...`) are exempt. The same action must use
the same SHA and comment in every workflow. `scripts/check-action-pins.py`
enforces this offline and runs in `make ci` and the CI `shell` job;
`scripts/test-release-publishing.py` also holds a workflow snapshot of the
expected pins and exercises the checker's failure cases. Current pins:

| Action | Version | Commit SHA |
|---|---|---|
| `actions/checkout` | `v7` | `3d3c42e5aac5ba805825da76410c181273ba90b1` |
| `actions/upload-artifact` | `v7` | `cf430e030ddbb5b0abf93d22962f4752f3646cd9` |
| `actions/download-artifact` | `v8` | `9000827ccba6bdab643e8b6fd33ac0654aef8333` |
| `actions/setup-go` | `v7` | `d8cbb8045d7f43706b9177cceb36c1f91a6644d5` |
| `azure/setup-helm` | `v5` | `2f5e7bc67f1f9972ab16657bb795f36d8f04de0e` |
| `docker/setup-qemu-action` | `v4` | `99012661954931238ded8c8b007157a8430204e1` |
| `docker/setup-buildx-action` | `v4` | `f87e5991a6d7451dcb8d9637bfbc97413f497069` |
| `docker/login-action` | `v4` | `8aa5831fb8d48d8f76594c7ddde61ae58019f550` |
| `sigstore/cosign-installer` | `v4.1.4` | `881c63bd87e38389154debd8331404ce7ca8a3ab` |
| `dtolnay/rust-toolchain` | `1.100` (branch) | `be52e43a62bf64eb2a436df752ae83cd2f34e88b` |
| `aquasecurity/trivy-action` | `v0.36.0` | `ed142fd0673e97e23eac54620cfb913e5ce36c25` |

Update procedure:

1. Choose the target release/tag for the action.
2. Resolve it to the commit SHA. For an annotated tag, peel it with
   `git ls-remote https://github.com/<owner>/<repo>.git 'refs/tags/<tag>^{}'`
   (or `refs/heads/<ref>` for a branch such as `dtolnay/rust-toolchain@1.100`).
   Use the peeled commit SHA, never the tag object SHA.
3. Replace the `uses:` SHA and version comment everywhere the action appears.
4. Update the expected constants/assertions in
   `scripts/test-release-publishing.py` if the pin snapshot changes.
5. Run `python3 scripts/check-action-pins.py`,
   `python3 scripts/test-release-publishing.py`, and `actionlint
   .github/workflows/*.yml` if `actionlint` is installed; then let CI or
   `make ci` validate the full gate. Never reintroduce floating major tags.
   Automation that updates pins must keep the version comment.

### 2.7 Vulnerability scanning gate (CVE/SCA)

Trivy runs with `format: json`, `scanners: vuln`, `exit-code: "0"`, and
`ignore-unfixed: false` so every finding reaches the policy gate rather than
letting the scanner's own defaults decide:

- **CI:** the `vulnerability` job scans repository dependencies with Trivy
  filesystem mode (`scan-type: fs`, skipping `target`, `node_modules`, `dist`,
  and `.git`) and enforces the policy.
- **Images:** each runtime image (matrix job) and the Rust/PHP/Go base-image
  jobs scan the pushed image **by digest** (`@${{ steps.sign.outputs.digest }}`)
  and enforce the policy before the job succeeds.
- **Release:** the five runtime-image jobs scan each published digest the
  same way; the `publish` job depends on `images`, so a blocking vulnerability
  stops the GitHub Release before anything is uploaded. The Helm chart is
  configuration, not a container image; it is covered by the repository scan,
  SBOM, and secret scan.

The policy lives in `scripts/vulnerability-policy.json` and is enforced by
`scripts/vuln-gate.py` (`--check-policy` validates it, `--report` enforces a
Trivy JSON report and writes a `dist/vuln-gate-*.json` summary):

| Rule | Default |
|---|---|
| Blocking severities with a fixed version available | `CRITICAL`, `HIGH` |
| Blocking severities even without a fixed version | `CRITICAL` |
| Reported but non-blocking | `MEDIUM`, `LOW`, `UNKNOWN`, and unfixed `HIGH` |
| Exceptions | require `id`, `package`, `justification`, and an `expires` date within 90 days (`max_exception_days`); expired, overlong, duplicate, or unjustified entries fail closed |
| Malformed policy/report, or non-vulnerability Trivy findings | fail closed |

`python3 scripts/vuln-gate.py --check-policy`,
`python3 scripts/test-vuln-gate.py`, `scripts/ci-local.sh`, the CI `shell`
job, and `scripts/test-release-publishing.py` validate the policy, the gate's
pass/fail/exception/error behavior, and the workflow wiring offline. To
temporarily accept a finding, add an exception to the policy JSON with a
short justification and expiry **no more than 90 days out**, then remove it
once a fixed package/image is rebuilt.

**Active exceptions (2026-12-20, all expire 2027-03-18):** all Debian-based
runtime Dockerfiles use Debian trixie and run
`apt-get upgrade -y --no-install-recommends` before installing extras so
rebuilt images pick up security updates. `scripts/vulnerability-policy.json`
documents 24 90-day exceptions:

- `CVE-2026-143060` `linux-libc-dev` and `CVE-2026-6653` `libxml2` (Debian
  trixie no-fix; kernel-header build metadata required by the toolchain, plus
  PHP's linked libxml2);
- 22 `tar` advisories at `7.5.22` bundled inside npm 12.2.3 in the Rust/PHP
  build-base images (fixed only in tar 8.x, not yet accepted by npm's
  `^7.5.22` dependency range).

The move from bookworm to trixie (loop 851) removed the former `zlib1g`,
`zlib1g-dev`, `libsqlite3-0`, and `libaom3` no-fix exceptions. The Rust/PHP
base images run `npm install -g npm@12.2.3` after installing Node, which
clears the remaining bundled npm advisories (`brace-expansion`, `cross-spawn`,
`picomatch`, `sigstore`, `ip-address`, `pacote`). Remove the exceptions when
Debian publishes fixes or npm picks up a fixed tar.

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
`https://github.com/flakolefluk/stratus/.github/workflows/images.yml@refs/heads/main`
for main-published dev images, base images, and dev charts. Release-tag
artifacts are signed by `release.yml` with identity
`https://github.com/flakolefluk/stratus/.github/workflows/release.yml@refs/tags/vX.Y.Z`;
when verifying a release, override `STRATUS_COSIGN_IDENTITY_REGEXP` with the
tag ref. Base images keep their main identity because they are toolchain tags
published from `main`.

### 3.1 Verifying a downloaded release bundle

Check a GitHub Release download before installing it with the offline verifier
(no network access or registry credentials needed):

```sh
gh release download vX.Y.Z --repo flakolefluk/stratus
python3 scripts/verify-release.py stratus-X.Y.Z-release.tar.gz
python3 scripts/verify-release.py --expect-version X.Y.Z --expect-tag vX.Y.Z \
  --expect-commit <40-hex> dist/release
```

The verifier accepts the release tarball or an extracted release directory and
checks:

- `release-manifest.json`: schema, version/tag match, 40-hex commit, required
  release metadata, digest-pinned runtime images (`control-plane`, `operator`,
  `gateway`, `wake-proxy`), chart (`charts/stratus`), and the six base images
  (`rust`, `php-{8.5,8.6}-{fpm,octane}-trixie`, and `go`);
- every manifest artifact: file present, exact size, and matching SHA-256,
  including the `chart` and `docs` artifacts;
- `sbom.cdx.json` (CycloneDX, spec version and component count match the
  manifest) and `secret-scan.json` (clean, zero findings, matching scanned file
  count);
- `SHA256SUMS`: exact expected file set, no duplicate/extra/missing entries, and
  every file hash matches;
- the release bundle: exact member list (manifest, checksums, SBOM, scan,
  chart, docs), matching member bytes, no duplicate/non-regular/symlink
  members, and no path traversal or absolute paths; stray files in a release
  directory are rejected.

`--expect-version`, `--expect-tag`, and `--expect-commit` fail if the manifest
does not match the expected release. The verifier proves the bundle's internal
consistency only; use `scripts/cosign-release.sh verify` and `verify-sbom`
against the manifest's pinned digests to verify GitHub OIDC signatures and
SBOM attestations.

Pin installs with chart values `image.digest`, `operator.image.digest`,
`gateway.image.digest`, and `operator.wakeProxyImage.digest` (and
`operator.wakeProxyImage.repository` etc. for a mirror). Tags fall back to
`*.tag`, but digest pinning is the recommended production form. See
`docs/12` for the full `helm upgrade --install` example and
`make ghcr-rehearsal` for a local rehearsal.

## 4. Legacy GHCR tags

Before the pre-release tag policy, `main` builds published `0.1.0`, `main`, and
`sha-<short>` tags, and the chart published `0.1.0`. Those legacy runtime tags
were retired in loops 850/852; no legacy runtime `0.1.0` or short-`sha` tags
remain. The move from Debian bookworm to trixie (loop 851) also left
superseded bookworm base-image and buildcache tags, retired in loop 852.
Cleanup is tooled in `scripts/ghcr-legacy-cleanup.py` (offline-tested by
`scripts/test-ghcr-cleanup.py`, wired into `make ci`/CI) with two targets:

- **Runtime legacy plan/apply:** `plan` uses `GH_TOKEN`/`GITHUB_TOKEN`
  (`read:packages`) to list versions of the five runtime packages and
  `stratus/charts/stratus`, printing which versions would be deleted and why
  each other version is kept. `apply --confirm-delete-legacy` deletes only
  versions whose tags are **all** removable legacy tags — short lowercase
  `sha-<1..39 hex>` tags and `0.1.0` unless a `v0.1.0` git tag exists.
  Base-image packages `stratus/rust` and `stratus/php` are never queried or
  deleted; `main`, full 40-char `sha-*` tags, untagged versions, unknown tags,
  and versions carrying any protected tag (for example a digest also tagged
  `main`) are kept. Release tags are discovered from `git tag -l 'v*'` (or
  passed with `--release-tag vX.Y.Z`); if `v0.1.0` exists, `0.1.0` is protected
  too.
- **Bookworm base plan/apply:** `plan-base` queries only `stratus/rust` and
  `stratus/php` and lists versions whose every tag is an explicit superseded
  bookworm allowlist tag — `X.Y-bookworm`, `X.Y-{fpm,octane}-bookworm`, or
  `buildcache-*-bookworm-{amd64,arm64}`. `apply-base
  --confirm-retire-bookworm-base-tags` deletes those versions only. Current
  trixie tags, shared buildcache tags (`buildcache-amd64`/`-arm64`), signatures
  and attestations (`sha256-*.sig`/`.att`), untagged versions, and unknown tags
  are kept. A version carrying any protected tag is kept entirely.
- **Workflow dispatch:** `.github/workflows/ghcr-cleanup.yml` takes `target`
  (`runtime-legacy` default or `bookworm-base-tags`) plus `apply` and
  `confirm`. It runs the read-only plan by default (`apply=false`). Applying
  requires `apply=true` and the target's phrase: `delete-legacy-ghcr-tags`
  (runtime) or `retire-bookworm-base-tags` (base). The job uses the pinned
  checkout with `fetch-depth: 0` so release tags are visible and only
  `packages: write` + `contents: read` permissions. Any deletion run must be
  reviewed by the owner first; API errors abort non-zero.
- **Execution record — runtime (owner-approved, 2026-12-18):** plan run
  **50319525485** found 6 removable versions; guarded apply run
  **50319640187** deleted them: `control-plane`, `operator`, `gateway`, and
  `wake-proxy` short-tag versions `sha-9346012`, `wake-proxy`
  `sha-5a0a7a2`, and the legacy chart version `charts/stratus:0.1.0`
  (6 versions across 5 packages, 55 kept).
- **Execution record — runtime follow-up (2026-12-20, loop 850):** after
  Images moved `main`, plan run **50648771140** found 3 removable versions
  (`stratus/control-plane`, `stratus/operator`, `stratus/gateway` tagged
  `sha-9fa66d7, 0.1.0`; 143 kept); apply run **50648866148** deleted them
  (3 versions across 6 packages; `wake-proxy:0.1.0` shares its version digest
  with `main` and stays protected; base images and signatures untouched).
- **Execution record — bookworm base tags (2026-12-20, loop 852):** plan run
  **50687141265** (`target=bookworm-base-tags`, `apply=false`) found **7
  versions to delete, 206 kept**: `stratus/rust:1.100-bookworm` and
  `stratus/php` `8.5-fpm-bookworm`, `8.6-fpm-bookworm`, `8.5-octane-bookworm`,
  `8.6-octane-bookworm`, `buildcache-8.5-octane-bookworm-amd64`, and
  `buildcache-8.5-octane-bookworm-arm64`; all current trixie tags, shared
  buildcache tags, signatures/attestations, untagged versions, and unknown
  tags were kept. Apply run **50687218413** (`apply=true`,
  `confirm=retire-bookworm-base-tags`) deleted those 7 versions across 2
  packages (206 kept). Verified on GHCR afterwards: `stratus/rust` has only
  `1.100-trixie`, `buildcache-amd64`, `buildcache-arm64` plus 9 sig/att tags;
  `stratus/php` has the four `*-trixie` tags, eight
  `buildcache-*-trixie-{amd64,arm64}` tags, plus 30 sig/att tags; no
  `-bookworm` base/buildcache tags remain.

Do not delete toolchain base-image tags (`rust:1.100-trixie`,
`php:*-trixie`) or signed image versions that a release manifest references.
Before the first `0.1.0` release, remove any legacy `0.1.0` tags so the release
tag is the only `0.1.0` artifact.

## 5. Cutting a release

> **v0.1.0 is the first tagged release.** Do not push a `v*` tag until the
> release commit is ready and the legacy `0.1.0` tags are cleaned up.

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
3. **Release workflow on `v*`** (`.github/workflows/release.yml`):
   - **Validate:** `scripts/verify-release-tag.py` requires the tag to be
     `vX.Y.Z` and to match `Chart.yaml` `version`; a mismatch fails the run
     before anything is published.
   - **Images:** the `images` matrix builds and publishes all five runtime
     images from the tagged commit with immutable `X.Y.Z` and
     `sha-<full SHA>` tags (never `main`), signs and verifies each image and
     attests/verifies its CycloneDX SBOM keyless with the
     `release.yml@refs/tags/vX.Y.Z` identity, then scans the published digest
     with Trivy and fails the job if `scripts/vuln-gate.py` reports blocking
     findings. Per-image concurrency group
     `image-<name>-publish` matches the `Images` workflow so a release
     serializes with any in-flight `main` build of the same image.
   - **Chart:** `scripts/chart-publish.sh` with `STRATUS_CHART_VERSION=X.Y.Z`
     packages and pushes the chart, docs archive, SBOM, secret scan, manifest,
     checksums, and bundle; the job signs/verifies and attests/verifies the
     chart SBOM keyless with the tag identity.
   - **Publish:** `scripts/assemble-release.sh` verifies the five image
     digests, the chart digest, and the five pinned base-image digests
     (`rust:1.100-trixie` and `php:{8.5,8.6}-{fpm,octane}-trixie`,
     verified against the main `images.yml` identity). It runs
     `scripts/release-artifacts.py` with `--tag`, `--commit`, `--chart`,
     `--image`, and `--base-image` to write `release-manifest.json` containing
     the image/chart/base-image digests and commit SHA, plus fresh SBOM, secret
     scan, `SHA256SUMS`, and `stratus-X.Y.Z-release.tar.gz`. The job uploads
     the bundle and creates the GitHub Release with
     `gh release create "$TAG" dist/release/* --verify-tag --generate-notes`.
     The provider uses its own tag namespace (`terraform-provider/vX.Y.Z`).
     Before uploading or creating the release, the job runs
     `scripts/verify-release.py dist/release --expect-version X.Y.Z
     --expect-tag vX.Y.Z --expect-commit <40-hex>` so a malformed manifest,
     checksum, SBOM, secret scan, or bundle member fails the run before
     anything is published.
   - **After the run:** resolve the published chart and image digests, download
     the release bundle and run
     `python3 scripts/verify-release.py --expect-tag vX.Y.Z --expect-commit <40-hex> stratus-X.Y.Z-release.tar.gz`,
     run `STRATUS_CHART_VERSION=X.Y.Z STRATUS_IMAGE_TAG=X.Y.Z make ghcr-rehearsal`,
     and record the verification in `docs/07`.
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
# Validate a tag against Chart.yaml
python3 scripts/verify-release-tag.py --tag vX.Y.Z --chart deploy/helm/stratus/Chart.yaml

# Images (example: one runtime image; use GHCR credentials with packages:write)
docker buildx build --platform linux/amd64,linux/arm64 \
  -f apps/control-plane/Dockerfile \
  -t ghcr.io/flakolefluk/stratus/control-plane:X.Y.Z \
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
  `gh run list --workflow Images` and `gh run view <id>`. A default dispatch
  rebuilds only the images changed by the HEAD commit; select targets with
  `-f images=gateway,chart` (or `all`) or opt into the full rebuild with
  `-f force_all=true`. Full builds are slow under QEMU multiarch.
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
- [x] Tag-triggered release workflow (`release.yml`) with immutable `vX.Y.Z`
  images/chart and a digest-pinned release manifest (`scripts/verify-release-tag.py`,
  `scripts/assemble-release.sh`, `scripts/release-artifacts.py`). First real
  release: `v0.1.0` on `82a0acf`, workflow run `50945452319` success; release
  bundle verified offline and `make ghcr-rehearsal` passed with the release
  chart/images (see `docs/07`).
- [x] Local release drill (`make release-dry-run`) against a throwaway local
  Zot repository with local-key cosign signing/attestation, stubbed image
  manifests, and manifest/bundle validation (loop 834).
- [x] Offline release-artifact verifier (`scripts/verify-release.py` + test)
  validating manifests, digest pins, SBOM/secret-scan metadata, `SHA256SUMS`,
  and bundle members for downloaded releases; wired into the release dry run,
  CI, and the `release.yml` publish job before `gh release create` (loops
  836/837).
- [x] All GitHub Actions pinned to full commit SHAs with version comments
  (`scripts/check-action-pins.py` in `make ci`/CI; loop 839).
- [x] Dependency and image vulnerability scanning gate: Trivy scans repository
  dependencies in CI and every pushed runtime/base image digest in Images and
  Release, enforced by `scripts/vuln-gate.py` and
  `scripts/vulnerability-policy.json` (CRITICAL always blocks; HIGH blocks
  with a fix; exceptions need a package, justification, and <=90-day expiry;
  offline tests + workflow assertions; loop 840).
- [x] Legacy GHCR cleanup tooling: plan-first `scripts/ghcr-legacy-cleanup.py`
  for runtime legacy tags (protects base images, `main`, full SHAs, and
  release tags; deletes only all-legacy versions) and for superseded bookworm
  base/buildcache tags (`plan-base`/`apply-base`, allowlist-only; current
  trixie tags, shared buildcache tags, and signatures/attestations
  protected), plus target-selector confirmation-guarded `ghcr-cleanup.yml`
  workflow_dispatch job, offline-tested in `scripts/test-ghcr-cleanup.py`
  (loops 841/852). Runtime follow-up and bookworm base cleanup were executed
  in loops 850 and 852 (3 + 7 versions deleted; 143 + 206 kept).
- [x] Images workflow dispatch ergonomics: `workflow_dispatch` accepts
  `images=<targets>` (`all` or individual runtime/base/PHP-tag/chart targets)
  and `force_all=true`; an empty dispatch diffs the HEAD commit instead of
  rebuilding everything, invalid selectors fail closed, and the selection
  logic is covered in `scripts/test-release-publishing.py` (loop 842).
- [x] Optional base-image digest pinning from a release manifest: runtime specs
  declare `base_image_manifest_key`, the control plane resolves
  `STRATUS_BASE_IMAGE_MANIFEST` (all six `release.base_images` entries,
  fail-closed) into `FROM ...@sha256:...`, explicit registry overrides still
  win, and build plans expose `base_image` (loop 843).
- [ ] First release run on a real `vX.Y.Z` tag and GHCR rehearsal of its
  published digests recorded in `docs/07`.
- [ ] Real-host cold-install acceptance recorded in `docs/07`.
- [x] Run the legacy `0.1.0` GHCR cleanup fully before the first release:
  owner-approved apply run **50319640187** deleted 6 legacy versions (short
  `sha-9346012`/`sha-5a0a7a2` snapshots and chart `0.1.0`); follow-up plan
  **50648771140** / apply **50648866148** deleted the remaining 3 legacy
  `control-plane`/`operator`/`gateway` versions (`sha-9fa66d7, 0.1.0`), and
  base cleanup plan **50687141265** / apply **50687218413** deleted the 7
  superseded bookworm base/buildcache versions. `wake-proxy:0.1.0` shares its
  digest with `main` and stays protected; no legacy runtime or bookworm base
  tags remain.

## Application registry vs platform images

Published Stratus platform images and the OCI chart always come from GHCR.
Tenant application images built from Git use the application registry chosen
at install time (ADR-0012): bundled Zot (single-host default) or an external
registry (`registry.enabled=false`, `registry.url`, optional
`registry.credentials.*`, `registry.apiUrl`, `registry.insecure`,
`registry.caCert`; external BuildKit via `buildkit.enabled=false` +
`buildkit.addr`). The control plane writes per-Job BuildKit push credentials
(`DOCKER_CONFIG` Secret), generates and attaches `stratus-registry-pull` for
environment pulls, and the k3s installer exposes
`STRATUS_REGISTRY_MODE=external` plus `STRATUS_BUILDKIT_ADDR`. Switching
registries does not copy images; rebuild/redeploy existing environments. See
docs/12 for the operator runbook and docs/08 for live verification status.

### 2.8 Native multi-arch builds and registry build cache (2026-12-20)

`Images` and `Release` build `linux/amd64` natively on `ubuntu-24.04` and
`linux/arm64` natively on `ubuntu-24.04-arm` (free standard GitHub-hosted
runners for public repositories), instead of QEMU on one runner. Each arch
build pushes by digest and uploads its buildx metadata; the publish job merges
both digests with `docker buildx imagetools create`, then signs, attests the
SBOM, and scans the merged manifest by digest. Both workflows use scoped GHCR
registry cache tags (`<image>:buildcache-<arch>`, PHP
`php:buildcache-<tag>-<arch>`, `mode=max`); cache tags are not signed or
scanned and are protected by the GHCR cleanup classification (unknown tags
are kept). Build and publish jobs serialize per image/arch
(`image-<name>-<arch>-build` / `image-<name>-publish`).

### 2.9 Debian trixie base images (2026-12-20, loop 851)

All base images (`rust:1.100-trixie`,
`php:{8.5,8.6}-{fpm,octane}-trixie`), first-party service images
(`control-plane`, `operator`, `gateway`, `wake-proxy`, `mcp`), and local
install Dockerfiles now build on Debian trixie instead of bookworm. The
trixie package set removes four documented bookworm no-fix exceptions
(`zlib1g`, `zlib1g-dev`, `libsqlite3-0`, `libaom3`); 24 exceptions remain
(two trixie-unfixed packages and 22 npm-bundled `tar` advisories). The
published image tag suffix changed from `-bookworm` to `-trixie`; runtime
specs, release assembly/verification, chart defaults, and scripts use the new
tags. The superseded `-bookworm` GHCR base/buildcache tags were retired in
loop 852 (only trixie tags, shared buildcache tags, and signatures/
attestations remain).
