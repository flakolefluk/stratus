# Security checklist

> Operational security for a Stratus install. Pair with
> `docs/15-architecture-and-threat-model.md` and ADR-0010.

## 1. Credentials

- [ ] Change the dashboard password and `APP_KEY` from dev defaults.
- [ ] Keep `/tmp/stratus-key` (or `STRATUS_SECRET_KEY_FILE`) out of images and
  git; back it up with the control-plane Postgres.
- [ ] Keep one unbound human `admin` token offline (not an agent token, no
  organization scope) and use `docs/36` section 6 to recover admin access.
- [ ] Rotate the sealing key with `maintenance:reseal-secrets` after a leak;
  old snapshots re-encrypt in place (`docs/36` section 7).
- [ ] Store agent tokens in the agent's secret manager, never in prompts or
  shell history (`STRATUS_TOKEN` via environment).
- [ ] Use short expiries for agents; rotate before
  `STRATUS_TOKEN_EXPIRY_ALERT_DAYS`.
- [ ] Keep `require_approval` on for any admin-scope agent.

## 2. Tokens and principals

- [ ] One token per fleet; bind organization/application/environment.
- [ ] Set `allowed_clients` and `allowed_ips` for CI/agent tokens.
- [ ] Set lifetime and rate budgets; watch `stratus fleet` and spikes.
- [ ] Revoke unused tokens (`stratus tokens`, `token-delete`); review
  `days_since_used` and request counts.
- [ ] Never hand an agent a human token; agents cannot decide approvals.
- [ ] Review audit `token.*` and `approval.*` events weekly.

## 3. Approvals

- [ ] Protected environments use `requireApproval`.
- [ ] Destructive agent actions use `require_approval` + body-bound approvals.
- [ ] Decisions come from a human (dashboard, CLI, or signed link).
- [ ] Signed links are forwarded only to the intended approver; they expire.
- [ ] Do not paste approval ids/digests into public channels without context.

## 4. Network and edge

- [ ] Terminate TLS with a trusted issuer (ACME or your CA); keep the local CA
  out of production.
- [ ] Restrict admin/api access (VPN, IP allowlist, or Zero Trust) where
  possible.
- [ ] Set organization `api_ip_allowlist` for human/API traffic.
- [ ] Keep gateway body limits, blocked paths, rate limits, and security
  headers on.
- [ ] Review egress policies for tenant workloads (Calico/Cilium); no implicit
  egress to the control plane.

## 5. Secrets and data

- [ ] Env/org secrets in Kubernetes Secrets; staged config/snapshots sealed.
- [ ] Never print secret values; reveal is audited.
- [ ] Encrypt etcd at rest if the cluster supports it.
- [ ] Backups: control-plane Postgres + sealing key; tenant DB backups with
  retention and verify.
- [ ] Test a restore before relying on it.
- [ ] Apply retention (`usage:prune`, `notifications:prune`, `prune:audit`) and
  legal-hold exceptions where needed.

## 6. Webhooks

- [ ] Set a per-organization `webhook_secret`; verify
  `X-Stratus-Signature` in the receiver.
- [ ] Use HTTPS endpoints only; reject unsigned events if a secret is set.
- [ ] Monitor `/api/notifications?status=failed`; redeliver after fixing.
- [ ] Do not put secrets in payloads: approval links are capabilities, treat
  them as sensitive.

## 7. Supply chain

- [ ] Pin image digests in installed values (recommended; the chart renders
  `repository@sha256:...`).
- [x] Sign and verify published images and the OCI chart: the `Images`
  workflow signs keyless with GitHub Actions OIDC and verifies with the exact
  workflow identity; `scripts/cosign-release.sh` verifies published artifacts
  (loop 827).
- [x] Run SBOM/secret scans from `make ci` on every release: `make sbom` and
  `make secret-scan` run in `make ci`, and `scripts/release-artifacts.py`
  attaches both (with a manifest, `SHA256SUMS`, and a bundle) to chart and
  provider releases (loop 770).
- [ ] Build only in isolated pods/Jobs; no tenant code on the control plane.
- [ ] Keep Rust/framework dependencies patched; review `cargo deny`/audit where
  available.

## 8. Audit and incident response

- [x] Credential lifecycle events are audited without secret values:
  `token.*` (create/update/rotate/delete/expiry rejection/rotation prune),
  `database.user_*`, user password/reset/2FA/session events, invitations,
  provider connections, org/env/webhook secrets, cluster kubeconfigs, deploy
  hooks, bucket credentials, audit-subscription secrets, and `secrets.resealed`
  (loop 768).
- [ ] Ship audit logs to an append-only sink (CSV bucket or audit
  subscription).
- [ ] Enable audit integrity checkpoints and verify them after pruning.
- [ ] Define who can decide approvals and who can rotate tokens.
- [ ] On suspected token leak: rotate (grace window), tighten
  clients/IPs/scopes, review usage/audit, revoke if needed.
- [ ] On suspected webhook forgery: rotate the org secret, inspect deliveries.
- [ ] On control-plane compromise: rotate the sealing key, all tokens, and
  cluster credentials; assume sealed data was readable.

## 9. Pre-launch minimum

- [ ] Real host/cluster with TLS, backups, and monitoring.
- [ ] Admin token stored offline; agent tokens scoped and expiring.
- [ ] Organization webhook tested and signed.
- [ ] Approval policy documented; L3 agents require human decisions.
- [ ] Restore drill and incident contacts recorded.
