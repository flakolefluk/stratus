# Decision log

> Index of the ADRs in `docs/adr/`. Update the ADR (or supersede it) rather
> than contradicting it silently; a decision is a commitment, not a snapshot.

| ADR | Decision | Status |
| --- | --- | --- |
| 0001 | Control plane in Laravel (the original framework choice) | Superseded by 0005 |
| 0002 | Runtime provider abstraction: specs define build/deploy behavior | Accepted |
| 0003 | Build isolation: tenant code runs only in isolated pods/VMs | Accepted |
| 0004 | Kubernetes first (CRDs + operator as the data plane) | Accepted |
| 0005 | Control plane in Laravel Rust | Accepted |
| 0006 | Managed Reverb topology (one pod, pinned presence, fan-out) | Accepted |
| 0008 | Image and chart distribution to GHCR with keyless cosign signing | Accepted — publishes/signs `ghcr.io/flakolefluk/stratus/*` |
| 0009 | Terraform provider in Go (plugin protocol) | Accepted |
| 0010 | Agent-first interface and security model | Accepted, shipped through loop 729 |
| 0011 | Laravel PHP is the v0.3 second runtime; development enabled ahead of real-host install | Accepted |
| 0012 | Tenant app images: bundled Zot default for single-host, external registry/BuildKit supported | Accepted |

## How decisions map to code

- 0002: `packages/runtime-specs/`, build plan/Job code.
- 0003: deploy Jobs, operator pod specs, CI container builds.
- 0004/0005: `deploy/helm/`, CRDs, `services/operator/`, control plane.
- 0006: `services/operator` Reverb reconcile + control-plane broadcast.
- 0008: `deploy/images/`, `make install-local`, chart publish scripts.
- 0009: `packages/terraform-provider/`.
- 0010: `services/tokens`, `effects`, `approvals`, `api_usage`, MCP, docs 13/14/21/25.
- 0011: `packages/runtime-specs/php-laravel.yaml`, `deploy/images/php/`, docs/37.
- 0012: `deploy/helm/stratus/values.yaml` (`registry.*`, `buildkit.*`), `deploy/install/k3s.sh`, `docs/12`; loop 844 adds `registry.{credentials,apiUrl,insecure,caCert}`, build Job push auth + automatic `stratus-registry-pull`, installer external-mode flags, and chart/installer checks; loop 845 completes the live authenticated push/pull/pull-secret proof (pull-secret `string_data` and CR `imagePullSecrets` string-list fixes).

## Open decisions

- ~~Registry for published multi-arch images (ghcr vs self-hosted Zot).~~
  Decided: repository is public; official images and base images publish to
  GHCR under `ghcr.io/flakolefluk/stratus/*` via the `Images` workflow (loop
  826, ADR-0008). Operators can still override to a mirror.
- ~~Keyless cosign identity (OIDC issuer).~~ Decided and implemented
  (loop 827): the Images workflow signs every pushed image and the OCI chart
  keyless with GitHub Actions OIDC (Fulcio/Rekor), verifies with the exact
  workflow identity, and attaches/verifies keyless CycloneDX SBOM attestations
  for every published image and the OCI chart (loop 829);
  `scripts/cosign-release.sh` reproduces sign/verify and
  `attest-sbom`/`verify-sbom` for operators and local key signing remains
  supported.
- ~~Zot/BuildKit install path.~~ Decided (ADR-0012, 2026-12-18): bundled Zot +
  rootless BuildKit is the default for single-host/quickstart installs;
  external registry/BuildKit is a first-class configurable mode
  (`registry.enabled=false` + `registry.url`,
  `buildkit.enabled=false` + `buildkit.addr`). Hardening shipped in loop 844
  (chart credentials/CA/insecure wiring, build Job `DOCKER_CONFIG` push
  Secret, automatic `stratus-registry-pull` pull secret attachment, k3s
  installer external-mode flags, chart/installer tests); loop 845 verified
  the full live authenticated external-registry build/push/pull deploy proof
  on kind (docs/07).
- HA topology and Postgres HA operator choice.
- DNS-01 provider and credential model.
- Billing/invoice scope for v1.0 (usage attribution exists today).
- ~~Second runtime order (PHP/Laravel vs Node).~~ Decided: Laravel PHP first
  (ADR-0011; development enabled 2026-12-16, `docs/37`).

## Rules

1. Irreversible or cross-cutting changes need an ADR before code.
2. An ADR records context, decision, consequences, and alternatives.
3. Superseding an ADR updates the old one's status and links the new one.
4. Implementation status belongs in the ADR appendix and `docs/08`.
5. Security decisions (isolation, agent authority, secrets) are reviewed
   against ADR-0003 and ADR-0010.
