# ADR-0008: Images and charts are published to an operator-chosen OCI registry

- Status: Accepted — official publishing to GHCR chosen 2026-12-17; keyless signing and chart OCI publishing enabled 2026-12-18
- Date: 2026-12-11 (amended 2026-12-17)
- Deciders: project owner

## Context

Stratus ships four runtime images (control plane, operator, gateway, wake proxy)
and a Helm chart. The project is self-hosted: operators run their own clusters
and often their own registries (GHCR, ECR, Harbor, Zot). The development Mac
cannot reach Docker Hub reliably, and the project has no public registry
credentials today.

Two questions need a stable answer before the first real install:

1. Where do images and the chart live?
2. What does the install path assume about authentication and integrity?

## Decision

- The project publishes its official images from the public repository to
  **GitHub Container Registry** under `ghcr.io/flakolefluk/stratus/*` through
  the `Images` workflow on pushes to `main`: the four runtime images
  (`control-plane`, `operator`, `gateway`, `wake-proxy`) tagged with the
  moving dev alias `main` and immutable full-commit `sha-<40 hex>` tags, plus
  the base images `rust:1.100-bookworm` and
  `php:{8.5,8.6}-{fpm,octane}-bookworm`. Semantic version tags such as
  `0.1.0` are reserved for tagged release commits; no release tags are created
  yet. The Helm chart publishes unique `<chart-version>-dev.g<full SHA>`
  prereleases from `main`; versioned chart releases are reserved for tags.
- The chart still takes repository/tag/digest values for every image so
  operators can mirror or override to their own registry (ECR, Harbor, Zot,
  or a private mirror).
- The chart is **packaged and published as an OCI artifact** by the `Images`
  workflow's `chart` job (on chart/script changes or `workflow_dispatch`) to
  `ghcr.io/flakolefluk/stratus/charts` without changing the package version;
  it runs `scripts/chart-publish.sh` (default `ghcr.io/flakolefluk/stratus/charts`),
  which writes the pushed digest to `dist/chart-digest.txt`. Operators can
  still publish with `make chart-publish` and sign with `make chart-sign`
  (key or `STRATUS_COSIGN_KEYLESS=1`). Helm installs it with
  `helm upgrade --install ... oci://<registry>/stratus`.
- **CI generates a CycloneDX SBOM** for every image build, uploads SBOM and
  secret-scan artifacts, and attaches the same artifacts plus the chart
  package, versioned docs site, release manifest, checksums, and release
  bundle to the chart job's `release-chart` artifact.
- **Every pushed image and OCI chart is signed and verified keyless in CI**
  with cosign (`id-token: write`: GitHub Actions OIDC → Sigstore Fulcio,
  recorded in Rekor). Signing is by pushed manifest digest through
  `scripts/cosign-release.sh`; verification pins the exact workflow identity
  `https://github.com/flakolefluk/stratus/.github/workflows/images.yml@refs/heads/main`
  and issuer `https://token.actions.githubusercontent.com`. Operators verify
  with the same flags or `scripts/cosign-release.sh verify`; key-based local
  signing remains supported (`STRATUS_COSIGN_KEY`).
- **Every pushed image and chart also carries a CycloneDX SBOM attestation**
  attached by cosign (`attest-sbom` / `verify-sbom` in
  `scripts/cosign-release.sh`) from the job's `dist/sbom.cdx.json`, verified
  keyless in CI and inspectable with the same local-key flow (loop 829).
- **No registry credentials live in the chart.** Private pulls use Kubernetes
  image pull secrets, set through the environment registry API or the default
  ServiceAccount before install.
- Chart defaults point at `ghcr.io/flakolefluk/stratus/*` (the project's
  public GHCR namespace); a real install may override them for a mirror.

## Consequences

- The install runbook can pull official images from GHCR without a local build
  or push for a standard install.
- Operators can mirror images and charts into an air-gapped registry.
- Reproducibility is by tag for development; pin the published manifest digests
  in the chart (`*.digest`) for immutable releases.
- Public publishing to GHCR is decided; the repository is public and GitHub
  Actions OIDC provides the keyless signing identity. Images and the chart are
  signed keyless and verified in the workflow; local key signing remains
  available for offline registries.
- Admission-time verification can use the same cosign identity regexp; the
  chart's opt-in `isolation.imagePolicy` remains prefix/digest based.

## Alternatives considered

- **Bundle images in the chart.** Rejected: Helm is not an image transport and
  it bypasses registry scanning/retention.
- **Pin GHCR as the only registry.** Rejected: official images publish to GHCR
  as the default, but self-hosted operators still need mirrors and private
  registries.
- **Depend on Docker Hub for base images at install time.** Rejected: runtime
  nodes should pull only from the operator's registry; base images are a build
  concern.

## Addendum (2026-12-20)

The base-image tag suffix moved from `-bookworm` to `-trixie`
(`rust:1.100-trixie`, `php:{8.5,8.6}-{fpm,octane}-trixie`) when all images
moved to Debian trixie (loop 851). The distribution, signing, and digest-pin
decisions above are unchanged.
