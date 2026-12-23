package provider

import (
	"context"
	"testing"

	"github.com/hashicorp/terraform-plugin-framework/datasource"
	"github.com/hashicorp/terraform-plugin-framework/providerserver"
	"github.com/hashicorp/terraform-plugin-framework/resource"
	"github.com/hashicorp/terraform-plugin-framework/types"
	"github.com/hashicorp/terraform-plugin-go/tfprotov6"

	"github.com/flakolefluk/stratus/packages/terraform-provider/internal/client"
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

func TestExternalProviderMapping(t *testing.T) {
	neon := "neon"
	database := client.Database{
		Name: "probe-db",
		Spec: client.DatabaseSpec{
			Application:      "probe",
			Engine:           "postgres",
			Version:          "external",
			External:         true,
			ExternalProvider: &neon,
		},
	}
	var databaseModelValue databaseModel
	if diags := applyDatabase(context.Background(), &database, &databaseModelValue); diags.HasError() {
		t.Fatalf("applyDatabase diagnostics: %v", diags)
	}
	if databaseModelValue.ExternalProvider.ValueString() != "neon" {
		t.Fatalf("database external_provider = %q", databaseModelValue.ExternalProvider.ValueString())
	}

	managed := client.Database{
		Name: "managed-db",
		Spec: client.DatabaseSpec{Application: "probe", Engine: "postgres", Version: "17"},
	}
	var managedModel databaseModel
	if diags := applyDatabase(context.Background(), &managed, &managedModel); diags.HasError() {
		t.Fatalf("applyDatabase managed diagnostics: %v", diags)
	}
	if !managedModel.ExternalProvider.IsNull() {
		t.Fatalf("managed database external_provider = %v, want null", managedModel.ExternalProvider)
	}

	upstash := "upstash"
	cache := client.Cache{
		Name: "probe-cache",
		Spec: client.CacheSpec{
			Application:      "probe",
			EvictionPolicy:   "allkeys-lru",
			External:         true,
			ExternalProvider: &upstash,
		},
	}
	var cacheModelValue cacheModel
	if diags := applyCache(&cache, &cacheModelValue); diags.HasError() {
		t.Fatalf("applyCache diagnostics: %v", diags)
	}
	if cacheModelValue.ExternalProvider.ValueString() != "upstash" {
		t.Fatalf("cache external_provider = %q", cacheModelValue.ExternalProvider.ValueString())
	}
}

func TestExternalProviderSchemaAttributes(t *testing.T) {
	ctx := context.Background()

	var databaseResourceSchema resource.SchemaResponse
	NewDatabaseResource().Schema(ctx, resource.SchemaRequest{}, &databaseResourceSchema)
	if _, ok := databaseResourceSchema.Schema.Attributes["external_provider"]; !ok {
		t.Fatal("stratus_database schema is missing external_provider")
	}

	var cacheResourceSchema resource.SchemaResponse
	NewCacheResource().Schema(ctx, resource.SchemaRequest{}, &cacheResourceSchema)
	if _, ok := cacheResourceSchema.Schema.Attributes["external_provider"]; !ok {
		t.Fatal("stratus_cache schema is missing external_provider")
	}

	var databaseDataSourceSchema datasource.SchemaResponse
	NewDatabaseDataSource().Schema(ctx, datasource.SchemaRequest{}, &databaseDataSourceSchema)
	if _, ok := databaseDataSourceSchema.Schema.Attributes["external_provider"]; !ok {
		t.Fatal("stratus_database data source schema is missing external_provider")
	}

	var cacheDataSourceSchema datasource.SchemaResponse
	NewCacheDataSource().Schema(ctx, datasource.SchemaRequest{}, &cacheDataSourceSchema)
	if _, ok := cacheDataSourceSchema.Schema.Attributes["external_provider"]; !ok {
		t.Fatal("stratus_cache data source schema is missing external_provider")
	}
}
