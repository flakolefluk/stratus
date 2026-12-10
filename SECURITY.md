# Security policy

## Supported versions

Stratus is pre-1.0. Security fixes land on `main`; there are no maintained
release branches yet. Pin to a commit and follow `main` until a release
process exists.

## Reporting a vulnerability

Do not open a public issue, discussion, or pull request for a vulnerability.

- Use GitHub's private vulnerability reporting on the repository
  (**Security → Report a vulnerability**), or
- contact the maintainers through the private channel you already use with
  them.

Include the affected component (control plane, operator, gateway, CLI, MCP,
charts), a reproduction, the impact, and any suggested fix. You will get an
acknowledgement as soon as possible; please allow time for a fix and a
coordinated disclosure before publishing details.

## Scope and threat model

- **No untrusted code on the control plane.** Builds and tenant workloads run
  in isolated pods/VMs (ADR-0003). A report that tenant code can execute on the
  control plane is in scope and high severity.
- **Tenant isolation.** Cross-organization or cross-application access through
  the API, gateway, CLI, or MCP is in scope.
- **Secrets.** Secrets live in Kubernetes Secrets. Sensitive environment
  values (`*_KEY`, `*_SECRET`, tokens, passwords) are sealed in the
  `Environment` CR and opened by the operator with `STRATUS_SECRET_KEY`; other
  variables remain visible to cluster readers. Release snapshots and the
  sensitive CR values are sealed at rest, but the Postgres copy of environment
  settings is plaintext and etcd is not encrypted. The platform masks values in
  the API and dashboard and audits reveals. Reports about the
  masking/audit/encryption surface are in scope; etcd encryption is a
  cluster-operator responsibility.
- **Host-level issues.** The dev cluster runs on a single kind node; its
  configuration is not a supported production topology.

## Hardening checklist for operators

- Enable encryption at rest for the Kubernetes datastore (k3s/secrets
  encryption configuration).
- Give the control plane a unique `APP_KEY` and rotate it deliberately; a new
  key invalidates encrypted sessions and tokens.
- Keep `STRATUS_AUTH_REQUIRED=true`, use scoped API tokens, and rotate the
  dashboard password.
- Restrict network access to the registry, the database, and the gateway.
- Treat `STRATUS_GITHUB_TOKEN`, webhook secrets, and registry credentials as
  production secrets; store them in a Secret, not in values files.
