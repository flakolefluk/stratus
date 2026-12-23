# Stratus Terraform provider

A small Terraform provider for the Stratus control-plane API. It is written in
Go because Terraform providers speak the HashiCorp plugin protocol through the
Go SDK; it is a client of the HTTP API, not a second backend (see ADR-0009).

## Build

```sh
cd packages/terraform-provider
go build -o /tmp/terraform-provider-stratus .
```

Terraform discovers a local build through a dev override:

```hcl
# ~/.terraformrc
provider_installation {
  dev_overrides {
    "flakolefluk/stratus" = "/tmp"
  }
  direct {}
}
```

Build the binary as `terraform-provider-stratus` in `/tmp` so the override
finds it.

## Configure

```hcl
terraform {
  required_providers {
    stratus = { source = "flakolefluk/stratus" }
  }
}

provider "stratus" {
  endpoint = "http://127.0.0.1:8000" # or STRATUS_ENDPOINT
  token    = var.stratus_token       # or STRATUS_TOKEN
}
```

## Resources

### `stratus_application`

```hcl
resource "stratus_application" "web" {
  organization_id = 1
  name            = "My App"
  slug            = "my-app"
  region          = "local"
  repository      = "owner/repo" # optional; a bare name uses the local source
  branch          = "main"
  build_commands  = "cargo build --release"
  cluster         = "alt" # optional registered cluster; unset means local
  approval_webhook_url    = "https://hooks.example.com/approvals" # optional
  approval_webhook_secret = var.approval_webhook_secret          # optional, write-only
  notifications_url       = "https://hooks.example.com/deploy"   # optional
  notifications_email     = "ops@example.com"                     # optional
  notifications_secret    = var.notifications_secret              # optional, write-only
  log_drain_url           = "https://logs.example.com/drain"      # optional
  root_directory          = "apps/api"                            # optional
  preview_database_branch = true                                  # optional
  buildkit_addr           = "tcp://buildkit.example.com:1234"     # optional
  traffic_alert_5xx       = 25                                    # optional
  wake_alert_ms           = 4000                                  # optional
}
```

`slug`, `name`, `region`, and `organization_id` replace the application when
changed (the API has no rename or move). The settings fields, including
`repository`, `branch`, `framework`, `build_commands`, `cluster`,
`approval_webhook_url`, `approval_webhook_secret`, `notifications_url`,
`notifications_email`, `notifications_slack_url`, `notifications_secret`,
`log_drain_url`, `root_directory`, `preview_database_branch`, `buildkit_addr`,
`traffic_alert_5xx`, and `wake_alert_ms`, update in place. `runtime` is
assigned by the control plane. The cluster must already be registered
(`stratus cluster-add`); removing `cluster` returns the application to the
local cluster, and features that are not cluster-scoped yet still reject a
routed application with 422. `approval_webhook_url` unset falls back to the
organization notification URL; `approval_webhook_secret` and
`notifications_secret` are write-only (never returned by the API) and removing
them clears the stored secret.

### `stratus_environment`

```hcl
resource "stratus_environment" "production" {
  application = stratus_application.web.slug
  name        = "Production"
  slug        = "my-app-production"
  branch      = "main"
  image       = "host.docker.internal:5050/my-app:1" # optional
}
```

`application` and `slug` replace the environment. `branch`, `host`, and `image`
update in place. `host` is derived by the control plane when omitted and
reported back.

### `stratus_domain`

```hcl
resource "stratus_domain" "app" {
  environment = stratus_environment.production.slug
  hostname    = "app.example.com"
}
```

`environment` and `hostname` replace the domain when changed. `kind` and
`status` are reported by the control plane; removing the resource removes the
hostname from the environment.

### `stratus_token`

```hcl
resource "stratus_token" "ci" {
  name                = "ci-deploy"
  scopes              = ["deploy"]
  actor               = "agent"
  budget_requests     = 500
  require_approval    = true
  allowed_clients     = "stratus-cli/*"
  rate_limit_override = 60
}
```

`name`, `scopes`, budget, approval policy, allowed clients/IPs, and the rate
limit update in place; `actor`, organization/application/environment scopes
replace the token. The plaintext `token` is returned only at creation, is
sensitive, and stays in Terraform state. Tokens cannot be imported because the
API never returns the plaintext again; destroy revokes the token.

### `stratus_environment_variable` and `stratus_environment_secret`

```hcl
resource "stratus_environment_variable" "app_url" {
  environment = stratus_environment.production.slug
  key         = "APP_URL"
  value       = "https://app.example.com"
}

resource "stratus_environment_secret" "stripe_key" {
  environment = stratus_environment.production.slug
  key         = "STRIPE_SECRET"
  value       = var.stripe_secret # write-only, sensitive
}
```

`environment` and `key` replace the value; changing `value` stages/merges the
new value. Variable values are read back through the reveal endpoint (which
requires manage access and is audited); secret values are never returned, so
they stay in Terraform state and removing the resource deletes the key.
Variables import as `<environment>/<key>`; secrets cannot be imported because
the API never returns their value.

### `stratus_preview`

```hcl
resource "stratus_preview" "pr99" {
  application          = stratus_application.web.slug
  pull_request         = 99
  branch               = "feature/checkout"
  environment          = stratus_environment.production.slug
  host                 = "pr-99.apps.example.com"
  database_branch      = false
  replicas             = 1
  scale_to_zero        = true
  sleep_timeout_seconds = 900
}
```

`application` and `pull_request` replace the preview; `branch`, `host`, `image`,
replicas, scale-to-zero, and sleep timeout update in place. `database_branch`
replaces the preview (and requires the base environment to have a
`DATABASE_URL`). `id` and `status` are reported by the control plane.

### `stratus_organization`

```hcl
resource "stratus_organization" "team" {
  name                  = "Team"
  slug                  = "team"
  max_applications      = 20
  max_environments      = 40
  max_previews          = 10
  notification_email    = "ops@example.com"
  usage_alert_threshold = 80
  api_request_budget    = 100000
}
```

`name` and quotas/alert/API policy fields update in place; `slug` replaces the
organization. Import by slug. Destroy is refused while applications remain, so
remove or migrate them first. Quota values left unset remain unlimited (or the
platform default for the alert threshold).

### `stratus_organization_secret`

```hcl
resource "stratus_organization_secret" "shared_token" {
  organization = stratus_organization.team.slug
  key          = "SHARED_API_TOKEN"
  value        = var.shared_token # write-only, sensitive
}
```

The value is write-only; reads verify the key exists without returning it.
`organization`/`key` replace the value, changes merge through the retrying
organization-secret path, and destroy removes the key. Import as
`<organization>/<key>`; the value must be supplied again in configuration.
Deleting an organization now also removes its shared-secret Secret.

### `stratus_cluster`

```hcl
resource "stratus_cluster" "alt" {
  name          = "alt"
  api_url       = "https://alt.example.com:6443"
  namespace     = "stratus-workloads"
  gateway_url   = "https://edge.alt.example.com"
  edge_namespace = "stratus-edge"
  kubeconfig    = file(pathexpand("~/.kube/alt.yaml"))
}
```

All fields replace the registration; the kubeconfig is sensitive and sealed at
rest by the control plane. The resource reports `id`/name, API URL, namespace,
edge URL, and edge namespace. Import by cluster name (kubeconfig is not
returned by the API).

### `stratus_reverb`

```hcl
resource "stratus_reverb" "socket" {
  environment     = stratus_environment.production.slug
  host            = "ws.app.example.com" # optional; derived when omitted
  replicas        = 2
  allowed_origins = "app.example.com"
}
```

The environment must have an image before Reverb can attach. Replica count and
origin hosts update in place; destroy detaches the Reverb CR and removes its
injected variables. `enabled`, `host`, `ready_replicas`, `url`, and `image` are
reported by the control plane.

### `stratus_database`

```hcl
resource "stratus_database" "main" {
  application = stratus_application.web.slug
  name        = "my-app-db"
  engine      = "postgres"      # default
  storage_gb  = 10
}

resource "stratus_database" "external" {
  application       = stratus_application.web.slug
  name              = "shared-db"
  external          = true
  external_provider = "neon" # default: generic
  url               = var.database_url # write-only, sensitive
}
```

Managed databases update `storage_gb`, `extensions`, `retention`,
`backup_schedule`, `sleep_after_seconds`, `pool_size`, and `read_replicas` in
place. External databases are attach-only: the API rejects updates and
backup settings for them, and the provider blocks `backup_schedule` at plan
time. `external_provider` accepts `generic`, `aws-rds`, `aws-aurora`, `neon`,
`planetscale`, `azure-flexible-server`, `gcp-cloud-sql`, or `digitalocean`;
non-generic presets validate the engine and apply safe TLS defaults. Changing `url` or `external_provider` replaces the attachment.
`host` and `port` come from the database status.

### `stratus_cache`

```hcl
resource "stratus_cache" "main" {
  application = stratus_application.web.slug
  name        = "my-app-cache"
  size_mb     = 256
}

resource "stratus_cache" "external" {
  application       = stratus_application.web.slug
  name              = "shared-redis"
  external          = true
  external_provider = "upstash" # default: generic
  url               = var.redis_url # write-only, sensitive
}
```

Managed caches update `size_mb`, `eviction_policy`, and
`sleep_after_seconds`. External caches are attach-only. `external_provider`
accepts `generic`, `aws-elasticache`, `upstash`, `azure-redis`,
`gcp-memorystore`, or `digitalocean`; Upstash and Azure Cache for Redis require
a `rediss://` URL. Changing `url` or `external_provider` replaces the attachment.

### `stratus_bucket`

```hcl
resource "stratus_bucket" "assets" {
  application       = stratus_application.web.slug
  name              = "assets"
  endpoint          = "https://s3.example.com"
  bucket_name       = "my-app-assets"
  region            = "us-east-1"
  access_key_id     = var.s3_access_key
  secret_access_key = var.s3_secret_key
}
```

`endpoint` falls back to the platform default (bundled object storage).
Credentials rotate through an in-place update.

### `stratus_queue`

```hcl
resource "stratus_queue" "worker" {
  application = stratus_application.web.slug
  name        = "web-worker"
  environment = stratus_environment.production.slug
  queue_name  = "default" # also the default
  max_workers = 4
  min_workers = 1
  keep_awake  = true
  command     = ["/usr/local/bin/siren", "queue:work"]
}
```

Workers autoscale between `min_workers` and `max_workers`; `queue_name`,
worker bounds, `fifo`, `keep_awake`, `alert_depth`, and `command` update in
place. `environment` and `name` replace the queue.

## Data sources

Read existing records without managing them:

```hcl
data "stratus_organization" "local" {
  slug = "local"
}

data "stratus_application" "web" {
  slug = "my-app"
}

data "stratus_environment" "production" {
  application = "my-app"
  slug        = "my-app-production"
}

data "stratus_cluster" "alt" {
  name = "alt"
}

data "stratus_domain" "app" {
  environment = "production"
  hostname    = "app.example.com"
}

data "stratus_preview" "pr99" {
  application  = "my-app"
  pull_request = 99
}

data "stratus_database" "main" {
  application = "my-app"
  name        = "my-app-db"
}

data "stratus_cache" "main" {
  application = "my-app"
  name        = "my-app-cache"
}

data "stratus_queue" "worker" {
  application = "my-app"
  name        = "web-worker"
}

data "stratus_bucket" "assets" {
  application = "my-app"
  name        = "assets"
}

data "stratus_token" "ci" {
  name = "ci-deploy"
}

data "stratus_environment_variables" "production" {
  environment = "production"
}

data "stratus_environment_secrets" "production" {
  environment = "production"
}

data "stratus_organization_secrets" "team" {
  organization = "team"
}

data "stratus_deployment" "release" {
  id = 249
}

data "stratus_environment_doctor" "production" {
  environment = "production"
}
```

`stratus_organization` exposes the numeric `id` that `stratus_application`
needs; `stratus_application` exposes organization, runtime, branch, framework,
build commands, notification/log/build settings, and approval webhook URL;
`stratus_environment` exposes name, branch, status, host, and image;
`stratus_cluster`, `stratus_domain`, and `stratus_preview` expose their
registered/attached metadata and status; `stratus_database`, `stratus_cache`,
`stratus_queue`, and `stratus_bucket` expose their specs, endpoints, readiness,
and policy fields (including `external_provider` for attached resources)
without managing them; `stratus_token` exposes a token
summary (never the plaintext), the expanded `stratus_organization` data source
exposes quotas, alerts, retention, and API policy, the variables/secrets data
sources expose non-secret values or key names only, and the deployment/doctor
data sources expose release status and configuration check counts.

## Import

Environments are listed per application, so their import id is a pair:

```sh
terraform import stratus_environment.production siren/staging
```

Applications and environments import with a pair, and so do the managed
resources:

```sh
terraform import stratus_application.web my-app
terraform import stratus_environment.production siren/staging
terraform import stratus_domain.app production/app.example.com
terraform import stratus_cluster.alt alt
terraform import stratus_organization.team team
terraform import stratus_organization_secret.shared_token team/SHARED_API_TOKEN
terraform import stratus_database.main siren/siren-db
terraform import stratus_cache.main siren/siren-cache
terraform import stratus_queue.worker siren/siren-worker
terraform import stratus_bucket.assets siren/assets
```

Applications import with their slug; the importer seeds both the id and slug
so the first read can resolve the application. Write-only attributes (`url`,
bucket credentials, notification/approval secrets) are not returned by the
API, so use `ImportStateVerifyIgnore` in tests for them.

## Release

`scripts/provider-release.py` builds the registry artifacts for every target
platform (darwin/linux, amd64/arm64):

```sh
python3 scripts/provider-release.py --version 0.1.0
```

It writes to `dist/provider/`:

- `terraform-provider-stratus_<version>_<os>_<arch>.zip`
- `terraform-provider-stratus_<version>_SHA256SUMS`
- `terraform-provider-stratus_<version>_manifest.json` (protocol 6.0, `h1:`
  hashes computed like `dirhash.HashZip`)

The `Provider release` workflow runs the same script on a
`terraform-provider/v*` tag and opens a draft GitHub release. To install
without `dev_overrides` before the registry listing exists, use a filesystem
mirror with the unpacked layout:

```
/tmp/mirror/registry.terraform.io/flakolefluk/stratus/0.1.0/darwin_arm64/terraform-provider-stratus_v0.1.0
```

```hcl
# .terraformrc
provider_installation {
  filesystem_mirror {
    path    = "/tmp/mirror"
    include = ["registry.terraform.io/flakolefluk/stratus"]
  }
  direct {}
}
```

Verified locally: `terraform init` + `apply` with this mirror (no dev
override) read the `siren` application and returned `organization_id = 1`,
and the manifest hashes matched `golang.org/x/mod/sumdb/dirhash`.

## Tests

Unit tests (client request shape and provider schema) need nothing running:

```sh
go test ./...
```

The acceptance test drives real `terraform plan/apply/destroy` against a live
control plane and cleans up after itself:

```sh
TF_ACC=1 STRATUS_ENDPOINT=http://127.0.0.1:8000 \
  STRATUS_TOKEN=$(cat /tmp/stratus-token) \
  go test ./internal/provider -run TestAccApplicationAndEnvironment -v
```

It requires `terraform` on `PATH` (1.6+). The dev environment installed 1.17.3
in `~/.local/bin`.

## Scope

v0.1 covers organizations (including shared secrets), applications,
environments, domains, previews, tokens, clusters, managed Reverb, environment
variables/secrets, databases, caches, queues, and buckets. The client
(`internal/client`) is the only place that talks HTTP.
