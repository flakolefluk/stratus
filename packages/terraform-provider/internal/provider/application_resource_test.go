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

	organizationID := 1
	config := fmt.Sprintf(`
provider "stratus" {
  endpoint = %q
  token    = %q
}

resource "stratus_application" "probe" {
  organization_id = %d
  name            = "Terraform Probe"
  slug            = "tfprobe"
  region          = "local"
  branch          = "main"
}

resource "stratus_environment" "probe" {
  application = stratus_application.probe.slug
  name        = "Production"
  slug        = "tfprobe-production"
  branch      = "main"
}
`, endpoint, token, organizationID)

	updated := fmt.Sprintf(`
provider "stratus" {
  endpoint = %q
  token    = %q
}

resource "stratus_application" "probe" {
  organization_id = %d
  name            = "Terraform Probe"
  slug            = "tfprobe"
  region          = "local"
  branch          = "release"
  build_commands  = "true"
}

resource "stratus_environment" "probe" {
  application = stratus_application.probe.slug
  name        = "Production"
  slug        = "tfprobe-production"
  branch      = "release"
}
`, endpoint, token, organizationID)

	resource.Test(t, resource.TestCase{
		ProtoV6ProviderFactories: testAccProtoV6ProviderFactories,
		Steps: []resource.TestStep{
			{
				Config: config,
				Check: resource.ComposeAggregateTestCheckFunc(
					resource.TestCheckResourceAttr("stratus_application.probe", "slug", "tfprobe"),
					resource.TestCheckResourceAttr("stratus_application.probe", "runtime", "laravel-rust"),
					resource.TestCheckResourceAttr("stratus_application.probe", "id", "tfprobe"),
					resource.TestCheckResourceAttr("stratus_environment.probe", "slug", "tfprobe-production"),
					resource.TestCheckResourceAttrSet("stratus_environment.probe", "host"),
				),
			},
			{
				Config: updated,
				Check: resource.ComposeAggregateTestCheckFunc(
					resource.TestCheckResourceAttr("stratus_application.probe", "branch", "release"),
					resource.TestCheckResourceAttr("stratus_application.probe", "build_commands", "true"),
					resource.TestCheckResourceAttr("stratus_environment.probe", "branch", "release"),
				),
			},
		},
	})
}
