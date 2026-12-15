package provider

import (
	"fmt"
	"os"
	"testing"

	"github.com/hashicorp/terraform-plugin-testing/helper/resource"
)

// TestAccDataSources reads the existing `siren` application and `staging`
// environment; it creates nothing, so it is safe to run anytime.
func TestAccDataSources(t *testing.T) {
	endpoint := os.Getenv("STRATUS_ENDPOINT")
	token := os.Getenv("STRATUS_TOKEN")
	if endpoint == "" {
		endpoint = "http://127.0.0.1:8000"
	}

	config := fmt.Sprintf(`
provider "stratus" {
  endpoint = %q
  token    = %q
}

data "stratus_organization" "local" {
  slug = "local"
}

data "stratus_application" "siren" {
  slug = "siren"
}

data "stratus_environment" "staging" {
  application = "siren"
  slug        = "staging"
}

data "stratus_deployment" "staging" {
  id = 249
}

data "stratus_environment_doctor" "staging" {
  environment = "staging"
}
`, endpoint, token)

	resource.Test(t, resource.TestCase{
		ProtoV6ProviderFactories: testAccProtoV6ProviderFactories,
		Steps: []resource.TestStep{
			{
				Config: config,
				Check: resource.ComposeAggregateTestCheckFunc(
					resource.TestCheckResourceAttr("data.stratus_organization.local", "id", "1"),
					resource.TestCheckResourceAttr("data.stratus_organization.local", "name", "Local"),
					resource.TestCheckResourceAttr("data.stratus_application.siren", "id", "siren"),
					resource.TestCheckResourceAttr("data.stratus_application.siren", "runtime", "laravel-rust"),
					resource.TestCheckResourceAttr("data.stratus_application.siren", "organization_id", "1"),
					resource.TestCheckResourceAttr("data.stratus_environment.staging", "slug", "staging"),
					resource.TestCheckResourceAttr("data.stratus_environment.staging", "branch", "main"),
					resource.TestCheckResourceAttrSet("data.stratus_environment.staging", "host"),
					resource.TestCheckResourceAttr("data.stratus_deployment.staging", "status", "succeeded"),
					resource.TestCheckResourceAttrSet("data.stratus_deployment.staging", "image"),
					resource.TestCheckResourceAttr("data.stratus_environment_doctor.staging", "environment", "staging"),
					resource.TestCheckResourceAttrSet("data.stratus_environment_doctor.staging", "status"),
				),
			},
		},
	})
}
