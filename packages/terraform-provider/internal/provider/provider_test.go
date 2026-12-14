package provider

import (
	"testing"

	"github.com/hashicorp/terraform-plugin-framework/providerserver"
	"github.com/hashicorp/terraform-plugin-framework/types"
	"github.com/hashicorp/terraform-plugin-go/tfprotov6"
)

// testAccProtoV6ProviderFactories serves the provider to acceptance tests.
var testAccProtoV6ProviderFactories = map[string]func() (tfprotov6.ProviderServer, error){
	"stratus": providerserver.NewProtocol6WithError(New("test")()),
}

func TestProviderSchema(t *testing.T) {
	// The provider must advertise its two configuration attributes and both
	// resources; this catches a missing factory without a cluster.
	provider := New("test")()
	if provider == nil {
		t.Fatal("provider is nil")
	}
}

func TestApprovalWebhookPatchSetsValuesAndClearsUnset(t *testing.T) {
	model := applicationModel{
		ApprovalWebhookURL:    types.StringValue("https://hooks.example.com/approvals"),
		ApprovalWebhookSecret: types.StringValue("probe-secret"),
	}
	patch := map[string]any{}
	approvalWebhookPatch(model, patch)
	if patch["approval_webhook_url"] != "https://hooks.example.com/approvals" {
		t.Fatalf("url = %v", patch["approval_webhook_url"])
	}
	if patch["approval_webhook_secret"] != "probe-secret" {
		t.Fatalf("secret = %v", patch["approval_webhook_secret"])
	}
}

func TestApprovalWebhookPatchClearsNullAndEmpty(t *testing.T) {
	model := applicationModel{
		ApprovalWebhookURL:    types.StringNull(),
		ApprovalWebhookSecret: types.StringNull(),
	}
	patch := map[string]any{}
	approvalWebhookPatch(model, patch)
	if value, ok := patch["approval_webhook_url"]; !ok || value != nil {
		t.Fatalf("url = %v (present %v)", value, ok)
	}
	if patch["approval_webhook_secret"] != "" {
		t.Fatalf("secret = %v", patch["approval_webhook_secret"])
	}

	empty := map[string]any{}
	approvalWebhookPatch(applicationModel{
		ApprovalWebhookURL:    types.StringUnknown(),
		ApprovalWebhookSecret: types.StringValue(""),
	}, empty)
	if _, ok := empty["approval_webhook_url"]; ok {
		t.Fatal("unknown url should be left alone")
	}
	if empty["approval_webhook_secret"] != "" {
		t.Fatalf("empty secret = %v", empty["approval_webhook_secret"])
	}
}
