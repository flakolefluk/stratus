# Stratus Helm chart

Installs the Stratus control plane, operator, gateway, Postgres (CloudNativePG),
Valkey, Zot registry, and rootless BuildKit.

## Prerequisites

- Kubernetes 1.30+ (k3s, EKS, GKE, AKS, on-prem)
- [CloudNativePG](https://cloudnative-pg.io/) operator (for bundled Postgres)
- [cert-manager](https://cert-manager.io/) (for console TLS)
- A default StorageClass
- An ingress controller (Traefik is bundled with k3s)

## Install

```sh
helm upgrade --install stratus deploy/helm/stratus \
  --namespace stratus-system \
  --create-namespace \
  --set domain=apps.example.com \
  --set ingress.host=console.apps.example.com
```

## External dependencies

Every bundled stateful dependency can be replaced:

```sh
helm upgrade --install stratus deploy/helm/stratus \
  --set postgres.mode=external \
  --set postgres.host=my-postgres.example.com \
  --set valkey.enabled=false
```

Object storage is always external (S3/R2) in v0.1.

## Values

| Key | Default | Notes |
|---|---|---|
| `domain` | `apps.example.com` | Base domain for platform hostnames |
| `namespace` | `stratus-system` | Install namespace |
| `postgres.mode` | `bundled` | `bundled` or `external` |
| `postgres.storage` | `10Gi` | CNPG volume size |
| `valkey.enabled` | `true` | Bundled Valkey |
| `secrets.keyFile.secretName` | `""` | Mount a pre-existing Secret and read the sealing key from `secrets.keyFile.path` (KMS/CSI or external-secrets) |
| `scim.enabled` | `false` | SCIM 2.0 user/group provisioning at `/scim/v2` |
| `saml.enabled` | `false` | SAML 2.0 SP login at `/auth/saml` |
| `registry.enabled` | `true` | Bundled Zot registry |
| `buildkit.enabled` | `true` | Bundled rootless BuildKit |
| `ingress.enabled` | `true` | Console ingress |
| `ingress.className` | `traefik` | Ingress class |
| `ingress.host` | `console.apps.example.com` | Console hostname |
