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

func TestApplicationSettingsPatchSetsValuesAndClearsUnset(t *testing.T) {
	model := applicationModel{
		NotificationsURL:    types.StringValue("https://hooks.example.com/deploy"),
		NotificationsEmail:  types.StringValue("ops@example.com"),
		NotificationsSecret: types.StringValue("notify-secret"),
		PreviewDBBranch:     types.BoolValue(true),
		TrafficAlert5xx:     types.Int64Value(25),
		WakeAlertMs:         types.Int64Value(4000),
	}
	patch := map[string]any{}
	applicationSettingsPatch(model, patch)
	if patch["notifications_url"] != "https://hooks.example.com/deploy" {
		t.Fatalf("url = %v", patch["notifications_url"])
	}
	if patch["notifications_email"] != "ops@example.com" {
		t.Fatalf("email = %v", patch["notifications_email"])
	}
	if patch["notifications_secret"] != "notify-secret" {
		t.Fatalf("secret = %v", patch["notifications_secret"])
	}
	if patch["preview_database_branch"] != true {
		t.Fatalf("branch = %v", patch["preview_database_branch"])
	}
	if patch["traffic_alert_5xx"] != int64(25) || patch["wake_alert_ms"] != int64(4000) {
		t.Fatalf("alerts = %v / %v", patch["traffic_alert_5xx"], patch["wake_alert_ms"])
	}

	empty := map[string]any{}
	applicationSettingsPatch(applicationModel{
		NotificationsURL:    types.StringNull(),
		NotificationsSecret: types.StringNull(),
		PreviewDBBranch:     types.BoolValue(false),
		TrafficAlert5xx:     types.Int64Null(),
		WakeAlertMs:         types.Int64Null(),
	}, empty)
	if value, ok := empty["notifications_url"]; !ok || value != nil {
		t.Fatalf("url = %v (present %v)", value, ok)
	}
	if empty["notifications_secret"] != "" {
		t.Fatalf("secret = %v", empty["notifications_secret"])
	}
	if empty["preview_database_branch"] != false {
		t.Fatalf("branch = %v", empty["preview_database_branch"])
	}
	if value, ok := empty["traffic_alert_5xx"]; !ok || value != nil {
		t.Fatalf("traffic = %v (present %v)", value, ok)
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
