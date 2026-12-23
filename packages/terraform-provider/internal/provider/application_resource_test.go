package provider

import (
	"fmt"
	"os"
	"testing"

	"github.com/hashicorp/terraform-plugin-testing/helper/resource"
)

// TestAccApplicationAndEnvironment exercises create, read, update, and destroy
// against a live control plane. Run with:
//
//	TF_ACC=1 STRATUS_ENDPOINT=http://127.0.0.1:8000 STRATUS_TOKEN=... \
//	  go test ./internal/provider -run TestAccApplicationAndEnvironment -v
func TestAccApplicationAndEnvironment(t *testing.T) {
	endpoint := os.Getenv("STRATUS_ENDPOINT")
	token := os.Getenv("STRATUS_TOKEN")
	if endpoint == "" {
		endpoint = "http://127.0.0.1:8000"
	}

	config := func(branch, eviction string, maxWorkers int, bucketRegion string) string {
		return fmt.Sprintf(`
provider "stratus" {
  endpoint = %q
  token    = %q
}

resource "stratus_application" "probe" {
  organization_id         = 1
  name                    = "Terraform Probe"
  slug                    = "tfprobe"
  region                  = "local"
  branch                  = %q
  build_commands          = "true"
  approval_webhook_url    = "https://hooks.example.com/%s"
  approval_webhook_secret = "probe-secret-%s"
  notifications_url       = "https://hooks.example.com/deploy-%s"
  notifications_email     = "ops@example.com"
  notifications_slack_url = "https://hooks.slack.com/services/probe"
  notifications_secret    = "notify-secret-%s"
  log_drain_url           = "https://logs.example.com/drain"
  root_directory          = "apps/api"
  preview_database_branch = true
  buildkit_addr           = "tcp://buildkit.example.com:1234"
  traffic_alert_5xx       = 25
  wake_alert_ms           = 4000
}

resource "stratus_environment" "probe" {
  application = stratus_application.probe.slug
  name        = "Production"
  slug        = "tfprobe-production"
  branch      = %q
  image       = "stratus/control-plane:local"
}

resource "stratus_reverb" "probe" {
  environment     = stratus_environment.probe.slug
  replicas        = 1
  allowed_origins = "app.example.com"
}

resource "stratus_database" "probe" {
  application       = stratus_application.probe.slug
  name              = "tfprobe-db"
  external          = true
  external_provider = "neon"
  url               = "postgres://probe:probe@127.0.0.1:5432/probe"
}

resource "stratus_cache" "probe" {
  application       = stratus_application.probe.slug
  name              = "tfprobe-cache"
  external          = true
  external_provider = "aws-elasticache"
  url               = "redis://127.0.0.1:6379"
  eviction_policy   = %q
}

resource "stratus_queue" "probe" {
  application = stratus_application.probe.slug
  name        = "tfprobe-worker"
  environment = stratus_environment.probe.slug
  max_workers = %d
  min_workers = 1
  keep_awake  = false
}

resource "stratus_bucket" "probe" {
  application       = stratus_application.probe.slug
  name              = "tfprobe-bucket"
  endpoint          = "http://127.0.0.1:8333"
  bucket_name       = "probe"
  region            = %q
  access_key_id     = "probe"
  secret_access_key = "probe123"
}

resource "stratus_domain" "probe" {
  environment = stratus_environment.probe.slug
  hostname    = "tfprobe.example.test"
}

resource "stratus_preview" "probe" {
  application          = stratus_application.probe.slug
  pull_request         = 99
  branch               = "preview-main"
  environment          = stratus_environment.probe.slug
  host                 = "pr-99.two.local"
  database_branch      = false
  replicas             = 1
  scale_to_zero        = true
  sleep_timeout_seconds = 60
}

resource "stratus_cluster" "probe" {
  name        = "tfprobe-cluster"
  api_url     = "https://127.0.0.1:6443"
  namespace   = "tfprobe-ns"
  kubeconfig  = file(pathexpand("~/.kube/config"))
}

resource "stratus_token" "probe" {
  name                 = "tfprobe-token-%s"
  scopes               = ["read"]
  actor                = "human"
  budget_requests      = 10
  require_approval     = false
  allowed_clients      = "stratus-cli/*"
  rate_limit_override  = 5
}

data "stratus_cluster" "probe" {
  name = stratus_cluster.probe.name
}

data "stratus_domain" "probe" {
  environment = stratus_environment.probe.slug
  hostname    = stratus_domain.probe.hostname
}

data "stratus_preview" "probe" {
  application  = stratus_application.probe.slug
  pull_request = stratus_preview.probe.pull_request
}

data "stratus_database" "probe" {
  application = stratus_application.probe.slug
  name        = stratus_database.probe.name
}

data "stratus_cache" "probe" {
  application = stratus_application.probe.slug
  name        = stratus_cache.probe.name
}

data "stratus_queue" "probe" {
  application = stratus_application.probe.slug
  name        = stratus_queue.probe.name
}

data "stratus_bucket" "probe" {
  application = stratus_application.probe.slug
  name        = stratus_bucket.probe.name
}

data "stratus_token" "probe" {
  name = stratus_token.probe.name
}

data "stratus_organization" "probe" {
  slug = stratus_organization.probe.slug
}

data "stratus_organization_secrets" "probe" {
  organization = stratus_organization_secret.probe.organization
}

data "stratus_environment_variables" "probe" {
  environment = stratus_environment.probe.slug
}

data "stratus_environment_secrets" "probe" {
  environment = stratus_environment.probe.slug
}

resource "stratus_organization" "probe" {
  name                  = "Terraform Org"
  slug                  = "tfprobe-org"
  max_applications      = %d
  notification_email    = "org@example.com"
  usage_alert_threshold = 70
  api_request_budget    = 100
}

resource "stratus_organization_secret" "probe" {
  organization = stratus_organization.probe.slug
  key          = "TF_SHARED_SECRET"
  value        = "shared-%s"
}
`, endpoint, token, branch, branch, branch, branch, branch, branch, eviction, maxWorkers, bucketRegion, branch, maxWorkers, branch)
	}

	resource.Test(t, resource.TestCase{
		ProtoV6ProviderFactories: testAccProtoV6ProviderFactories,
		Steps: []resource.TestStep{
			{
				Config: config("main", "allkeys-lru", 2, "us-east-1"),
				Check: resource.ComposeAggregateTestCheckFunc(
					resource.TestCheckResourceAttr("stratus_application.probe", "slug", "tfprobe"),
					resource.TestCheckResourceAttr("stratus_application.probe", "runtime", "laravel-rust"),
					resource.TestCheckResourceAttr("stratus_application.probe", "id", "tfprobe"),
					resource.TestCheckResourceAttr("stratus_application.probe", "approval_webhook_url", "https://hooks.example.com/main"),
					resource.TestCheckResourceAttr("stratus_application.probe", "approval_webhook_secret", "probe-secret-main"),
					resource.TestCheckResourceAttr("stratus_application.probe", "notifications_url", "https://hooks.example.com/deploy-main"),
					resource.TestCheckResourceAttr("stratus_application.probe", "notifications_email", "ops@example.com"),
					resource.TestCheckResourceAttr("stratus_application.probe", "notifications_slack_url", "https://hooks.slack.com/services/probe"),
					resource.TestCheckResourceAttr("stratus_application.probe", "notifications_secret", "notify-secret-main"),
					resource.TestCheckResourceAttr("stratus_application.probe", "log_drain_url", "https://logs.example.com/drain"),
					resource.TestCheckResourceAttr("stratus_application.probe", "root_directory", "apps/api"),
					resource.TestCheckResourceAttr("stratus_application.probe", "preview_database_branch", "true"),
					resource.TestCheckResourceAttr("stratus_application.probe", "buildkit_addr", "tcp://buildkit.example.com:1234"),
					resource.TestCheckResourceAttr("stratus_application.probe", "traffic_alert_5xx", "25"),
					resource.TestCheckResourceAttr("stratus_application.probe", "wake_alert_ms", "4000"),
					resource.TestCheckResourceAttr("stratus_environment.probe", "slug", "tfprobe-production"),
					resource.TestCheckResourceAttrSet("stratus_environment.probe", "host"),
					resource.TestCheckResourceAttr("stratus_reverb.probe", "enabled", "true"),
					resource.TestCheckResourceAttr("stratus_reverb.probe", "replicas", "1"),
					resource.TestCheckResourceAttrSet("stratus_reverb.probe", "host"),
					resource.TestCheckResourceAttr("stratus_database.probe", "version", "external"),
					resource.TestCheckResourceAttr("stratus_database.probe", "external_provider", "neon"),
					resource.TestCheckResourceAttr("stratus_database.probe", "host", "127.0.0.1"),
					resource.TestCheckResourceAttr("stratus_database.probe", "port", "5432"),
					resource.TestCheckResourceAttr("stratus_cache.probe", "external_provider", "aws-elasticache"),
					resource.TestCheckResourceAttr("stratus_cache.probe", "host", "127.0.0.1"),
					resource.TestCheckResourceAttr("stratus_cache.probe", "port", "6379"),
					resource.TestCheckResourceAttr("stratus_bucket.probe", "region", "us-east-1"),
					resource.TestCheckResourceAttr("stratus_bucket.probe", "bucket_name", "probe"),
					resource.TestCheckResourceAttr("stratus_queue.probe", "queue_name", "default"),
					resource.TestCheckResourceAttr("stratus_queue.probe", "max_workers", "2"),
					resource.TestCheckResourceAttr("stratus_queue.probe", "keep_awake", "false"),
					resource.TestCheckResourceAttr("stratus_domain.probe", "id", "tfprobe.example.test"),
					resource.TestCheckResourceAttr("stratus_domain.probe", "kind", "custom"),
					resource.TestCheckResourceAttr("stratus_domain.probe", "status", "active"),
					resource.TestCheckResourceAttr("stratus_token.probe", "name", "tfprobe-token-main"),
					resource.TestCheckResourceAttr("stratus_token.probe", "actor", "human"),
					resource.TestCheckResourceAttr("stratus_token.probe", "budget_requests", "10"),
					resource.TestCheckResourceAttr("stratus_token.probe", "allowed_clients", "stratus-cli/*"),
					resource.TestCheckResourceAttr("stratus_token.probe", "rate_limit_override", "5"),
					resource.TestCheckResourceAttr("stratus_token.probe", "scopes.#", "1"),
					resource.TestCheckResourceAttr("stratus_token.probe", "scopes.0", "read"),
					resource.TestCheckResourceAttrSet("stratus_token.probe", "token"),
					resource.TestCheckResourceAttrSet("stratus_preview.probe", "id"),
					resource.TestCheckResourceAttr("stratus_preview.probe", "pull_request", "99"),
					resource.TestCheckResourceAttr("stratus_preview.probe", "branch", "preview-main"),
					resource.TestCheckResourceAttr("stratus_preview.probe", "host", "pr-99.two.local"),
					resource.TestCheckResourceAttrSet("stratus_preview.probe", "status"),
					resource.TestCheckResourceAttr("stratus_cluster.probe", "name", "tfprobe-cluster"),
					resource.TestCheckResourceAttr("stratus_cluster.probe", "namespace", "tfprobe-ns"),
					resource.TestCheckResourceAttr("stratus_cluster.probe", "edge_namespace", "stratus-edge"),
					resource.TestCheckResourceAttr("stratus_organization.probe", "name", "Terraform Org"),
					resource.TestCheckResourceAttr("stratus_organization.probe", "max_applications", "2"),
					resource.TestCheckResourceAttr("stratus_organization.probe", "usage_alert_threshold", "70"),
					resource.TestCheckResourceAttr("stratus_organization.probe", "api_request_budget", "100"),
					resource.TestCheckResourceAttr("stratus_organization_secret.probe", "value", "shared-main"),
					resource.TestCheckResourceAttr("data.stratus_cluster.probe", "namespace", "tfprobe-ns"),
					resource.TestCheckResourceAttr("data.stratus_cluster.probe", "edge_namespace", "stratus-edge"),
					resource.TestCheckResourceAttr("data.stratus_domain.probe", "status", "active"),
					resource.TestCheckResourceAttr("data.stratus_preview.probe", "pull_request", "99"),
					resource.TestCheckResourceAttr("data.stratus_preview.probe", "host", "pr-99.two.local"),
					resource.TestCheckResourceAttr("data.stratus_database.probe", "version", "external"),
					resource.TestCheckResourceAttr("data.stratus_database.probe", "external_provider", "neon"),
					resource.TestCheckResourceAttr("data.stratus_database.probe", "host", "127.0.0.1"),
					resource.TestCheckResourceAttr("data.stratus_cache.probe", "external_provider", "aws-elasticache"),
					resource.TestCheckResourceAttr("data.stratus_cache.probe", "eviction_policy", "allkeys-lru"),
					resource.TestCheckResourceAttr("data.stratus_cache.probe", "port", "6379"),
					resource.TestCheckResourceAttr("data.stratus_queue.probe", "queue_name", "default"),
					resource.TestCheckResourceAttr("data.stratus_queue.probe", "max_workers", "2"),
					resource.TestCheckResourceAttr("data.stratus_bucket.probe", "region", "us-east-1"),
					resource.TestCheckResourceAttr("data.stratus_bucket.probe", "bucket_name", "probe"),
					resource.TestCheckResourceAttr("data.stratus_token.probe", "actor", "human"),
					resource.TestCheckResourceAttr("data.stratus_token.probe", "budget_requests", "10"),
					resource.TestCheckResourceAttr("data.stratus_token.probe", "scopes.0", "read"),
					resource.TestCheckResourceAttr("data.stratus_organization.probe", "name", "Terraform Org"),
					resource.TestCheckResourceAttr("data.stratus_organization.probe", "max_applications", "2"),
					resource.TestCheckResourceAttr("data.stratus_organization.probe", "api_request_budget", "100"),
					resource.TestCheckResourceAttr("data.stratus_organization_secrets.probe", "keys.#", "1"),
					resource.TestCheckResourceAttr("data.stratus_organization_secrets.probe", "keys.0", "TF_SHARED_SECRET"),
					resource.TestCheckResourceAttr("data.stratus_environment_variables.probe", "variables.%", "0"),
					resource.TestCheckResourceAttr("data.stratus_environment_secrets.probe", "keys.#", "0"),
				),
			},
			{
				Config: config("release", "allkeys-lru", 3, "eu-west-1"),
				Check: resource.ComposeAggregateTestCheckFunc(
					resource.TestCheckResourceAttr("stratus_application.probe", "branch", "release"),
					resource.TestCheckResourceAttr("stratus_application.probe", "approval_webhook_url", "https://hooks.example.com/release"),
					resource.TestCheckResourceAttr("stratus_application.probe", "approval_webhook_secret", "probe-secret-release"),
					resource.TestCheckResourceAttr("stratus_application.probe", "notifications_url", "https://hooks.example.com/deploy-release"),
					resource.TestCheckResourceAttr("stratus_application.probe", "notifications_secret", "notify-secret-release"),
					resource.TestCheckResourceAttr("stratus_environment.probe", "branch", "release"),
					resource.TestCheckResourceAttr("stratus_bucket.probe", "region", "eu-west-1"),
					resource.TestCheckResourceAttr("stratus_queue.probe", "max_workers", "3"),
					resource.TestCheckResourceAttr("stratus_token.probe", "name", "tfprobe-token-release"),
					resource.TestCheckResourceAttr("stratus_preview.probe", "branch", "preview-main"),
					resource.TestCheckResourceAttr("stratus_organization.probe", "max_applications", "3"),
					resource.TestCheckResourceAttr("stratus_organization_secret.probe", "value", "shared-release"),
				),
			},
			{
				ResourceName:      "stratus_application.probe",
				ImportState:       true,
				ImportStateId:     "tfprobe",
				ImportStateVerify: true,
				ImportStateVerifyIgnore: []string{
					"approval_webhook_secret",
					"notifications_secret",
				},
			},
			{
				ResourceName:      "stratus_environment.probe",
				ImportState:       true,
				ImportStateId:     "tfprobe/tfprobe-production",
				ImportStateVerify: true,
			},
			{
				ResourceName:            "stratus_cluster.probe",
				ImportState:             true,
				ImportStateId:           "tfprobe-cluster",
				ImportStateVerify:       true,
				ImportStateVerifyIgnore: []string{"kubeconfig"},
			},
			{
				ResourceName:      "stratus_organization.probe",
				ImportState:       true,
				ImportStateId:     "tfprobe-org",
				ImportStateVerify: true,
			},
			{
				ResourceName:            "stratus_organization_secret.probe",
				ImportState:             true,
				ImportStateId:           "tfprobe-org/TF_SHARED_SECRET",
				ImportStateVerify:       true,
				ImportStateVerifyIgnore: []string{"value"},
			},
			{
				ResourceName:            "stratus_database.probe",
				ImportState:             true,
				ImportStateId:           "tfprobe/tfprobe-db",
				ImportStateVerify:       true,
				ImportStateVerifyIgnore: []string{"url"},
			},
			{
				ResourceName:            "stratus_cache.probe",
				ImportState:             true,
				ImportStateId:           "tfprobe/tfprobe-cache",
				ImportStateVerify:       true,
				ImportStateVerifyIgnore: []string{"url"},
			},
			{
				ResourceName:      "stratus_queue.probe",
				ImportState:       true,
				ImportStateId:     "tfprobe/tfprobe-worker",
				ImportStateVerify: true,
			},
			{
				ResourceName:            "stratus_bucket.probe",
				ImportState:             true,
				ImportStateId:           "tfprobe/tfprobe-bucket",
				ImportStateVerify:       true,
				ImportStateVerifyIgnore: []string{"access_key_id", "secret_access_key"},
			},
			{
				ResourceName:      "stratus_domain.probe",
				ImportState:       true,
				ImportStateId:     "tfprobe-production/tfprobe.example.test",
				ImportStateVerify: true,
			},
		},
	})
}
