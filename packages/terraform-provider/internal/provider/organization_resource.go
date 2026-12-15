package provider

import (
	"context"
	"errors"
	"fmt"

	"github.com/hashicorp/terraform-plugin-framework/path"
	"github.com/hashicorp/terraform-plugin-framework/resource"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/planmodifier"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/stringplanmodifier"
	"github.com/hashicorp/terraform-plugin-framework/types"

	"github.com/flakolefluk/stratus/packages/terraform-provider/internal/client"
)

var (
	_ resource.Resource                = &organizationResource{}
	_ resource.ResourceWithImportState = &organizationResource{}
)

// NewOrganizationResource returns the stratus_organization resource.
func NewOrganizationResource() resource.Resource {
	return &organizationResource{}
}

type organizationResource struct {
	client *client.Client
}

type organizationResourceModel struct {
	ID                    types.String `tfsdk:"id"`
	Name                  types.String `tfsdk:"name"`
	Slug                  types.String `tfsdk:"slug"`
	MaxApplications       types.Int64  `tfsdk:"max_applications"`
	MaxEnvironments       types.Int64  `tfsdk:"max_environments"`
	MaxDatabases          types.Int64  `tfsdk:"max_databases"`
	MaxCaches             types.Int64  `tfsdk:"max_caches"`
	MaxQueues             types.Int64  `tfsdk:"max_queues"`
	MaxPreviews           types.Int64  `tfsdk:"max_previews"`
	MaxComputeSeconds     types.Int64  `tfsdk:"max_compute_seconds"`
	MaxDatabaseGiBSeconds types.Int64  `tfsdk:"max_database_gib_seconds"`
	MaxCacheMiBSeconds    types.Int64  `tfsdk:"max_cache_mib_seconds"`
	MaxQueueWorkerSeconds types.Int64  `tfsdk:"max_queue_worker_seconds"`
	NotificationURL       types.String `tfsdk:"notification_url"`
	NotificationEmail     types.String `tfsdk:"notification_email"`
	UsageAlertThreshold   types.Int64  `tfsdk:"usage_alert_threshold"`
	ExportBucket          types.String `tfsdk:"export_bucket"`
	AuditRetentionDays    types.Int64  `tfsdk:"audit_retention_days"`
	APIIPAllowlist        types.String `tfsdk:"api_ip_allowlist"`
	APIRequestBudget      types.Int64  `tfsdk:"api_request_budget"`
}

func (r *organizationResource) Metadata(_ context.Context, _ resource.MetadataRequest, resp *resource.MetadataResponse) {
	resp.TypeName = "stratus_organization"
}

func (r *organizationResource) Schema(_ context.Context, _ resource.SchemaRequest, resp *resource.SchemaResponse) {
	computed := func(description string) schema.Int64Attribute {
		return schema.Int64Attribute{Description: description, Optional: true, Computed: true}
	}
	text := func(description string) schema.StringAttribute {
		return schema.StringAttribute{Description: description, Optional: true, Computed: true}
	}
	resp.Schema = schema.Schema{
		Description: "A Stratus tenant with quotas, alerting, and API policy.",
		Attributes: map[string]schema.Attribute{
			"id": schema.StringAttribute{
				Description: "Organization slug.",
				Computed:    true,
				PlanModifiers: []planmodifier.String{
					stringplanmodifier.UseStateForUnknown(),
				},
			},
			"name": schema.StringAttribute{
				Description: "Human-readable organization name.",
				Required:    true,
			},
			"slug": schema.StringAttribute{
				Description:   "Globally unique organization slug.",
				Required:      true,
				PlanModifiers: []planmodifier.String{stringplanmodifier.RequiresReplace()},
			},
			"max_applications":         computed("Maximum applications; unset is unlimited."),
			"max_environments":         computed("Maximum environments; unset is unlimited."),
			"max_databases":            computed("Maximum databases; unset is unlimited."),
			"max_caches":               computed("Maximum caches; unset is unlimited."),
			"max_queues":               computed("Maximum queues; unset is unlimited."),
			"max_previews":             computed("Maximum previews; unset is unlimited."),
			"max_compute_seconds":      computed("Rolling 30-day compute seconds cap."),
			"max_database_gib_seconds": computed("Rolling 30-day database GiB-seconds cap."),
			"max_cache_mib_seconds":    computed("Rolling 30-day cache MiB-seconds cap."),
			"max_queue_worker_seconds": computed("Rolling 30-day queue worker-seconds cap."),
			"notification_url":         text("Webhook URL for usage threshold alerts."),
			"notification_email":       text("Email for usage threshold alerts."),
			"usage_alert_threshold":    computed("Percent of a quota that triggers an alert."),
			"export_bucket":            text("Bucket CR that receives the daily usage CSV."),
			"audit_retention_days":     computed("Organization audit retention override."),
			"api_ip_allowlist":         text("Comma-separated IP/CIDR allowed to use the API."),
			"api_request_budget":       computed("Requests allowed per rolling 30-day window."),
		},
	}
}

func (r *organizationResource) Configure(_ context.Context, req resource.ConfigureRequest, resp *resource.ConfigureResponse) {
	if req.ProviderData == nil {
		return
	}
	api, ok := apiClient(req.ProviderData)
	if !ok {
		resp.Diagnostics.AddError("Unexpected provider data", fmt.Sprintf("got %T", req.ProviderData))
		return
	}
	r.client = api
}

func (r *organizationResource) Create(ctx context.Context, req resource.CreateRequest, resp *resource.CreateResponse) {
	var plan organizationResourceModel
	resp.Diagnostics.Append(req.Plan.Get(ctx, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}

	input := client.CreateOrganizationInput{
		Name:                  plan.Name.ValueString(),
		Slug:                  plan.Slug.ValueString(),
		MaxApplications:       int64Pointer(plan.MaxApplications),
		MaxEnvironments:       int64Pointer(plan.MaxEnvironments),
		MaxDatabases:          int64Pointer(plan.MaxDatabases),
		MaxCaches:             int64Pointer(plan.MaxCaches),
		MaxQueues:             int64Pointer(plan.MaxQueues),
		MaxPreviews:           int64Pointer(plan.MaxPreviews),
		MaxComputeSeconds:     int64Pointer(plan.MaxComputeSeconds),
		MaxDatabaseGiBSeconds: int64Pointer(plan.MaxDatabaseGiBSeconds),
		MaxCacheMiBSeconds:    int64Pointer(plan.MaxCacheMiBSeconds),
		MaxQueueWorkerSeconds: int64Pointer(plan.MaxQueueWorkerSeconds),
		NotificationURL:       stringPointer(plan.NotificationURL),
		NotificationEmail:     stringPointer(plan.NotificationEmail),
		UsageAlertThreshold:   int64Pointer(plan.UsageAlertThreshold),
		ExportBucket:          stringPointer(plan.ExportBucket),
		APIIPAllowlist:        stringPointer(plan.APIIPAllowlist),
		APIRequestBudget:      int64Pointer(plan.APIRequestBudget),
	}
	organization, err := r.client.CreateOrganization(ctx, input)
	if err != nil {
		resp.Diagnostics.AddError("Could not create organization", err.Error())
		return
	}
	applyOrganization(organization, &plan)
	resp.Diagnostics.Append(resp.State.Set(ctx, &plan)...)
}

func (r *organizationResource) Read(ctx context.Context, req resource.ReadRequest, resp *resource.ReadResponse) {
	var state organizationResourceModel
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}
	organization, err := r.client.FindOrganization(ctx, state.Slug.ValueString())
	if err != nil {
		resp.Diagnostics.AddError("Could not read organization", err.Error())
		return
	}
	if organization == nil {
		resp.State.RemoveResource(ctx)
		return
	}
	applyOrganization(organization, &state)
	resp.Diagnostics.Append(resp.State.Set(ctx, &state)...)
}

func (r *organizationResource) Update(ctx context.Context, req resource.UpdateRequest, resp *resource.UpdateResponse) {
	var plan organizationResourceModel
	resp.Diagnostics.Append(req.Plan.Get(ctx, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}

	patch := map[string]any{"name": plan.Name.ValueString()}
	for key, value := range map[string]types.Int64{
		"max_applications":         plan.MaxApplications,
		"max_environments":         plan.MaxEnvironments,
		"max_databases":            plan.MaxDatabases,
		"max_caches":               plan.MaxCaches,
		"max_queues":               plan.MaxQueues,
		"max_previews":             plan.MaxPreviews,
		"max_compute_seconds":      plan.MaxComputeSeconds,
		"max_database_gib_seconds": plan.MaxDatabaseGiBSeconds,
		"max_cache_mib_seconds":    plan.MaxCacheMiBSeconds,
		"max_queue_worker_seconds": plan.MaxQueueWorkerSeconds,
		"usage_alert_threshold":    plan.UsageAlertThreshold,
		"audit_retention_days":     plan.AuditRetentionDays,
		"api_request_budget":       plan.APIRequestBudget,
	} {
		if !value.IsUnknown() {
			patch[key] = nullableInt64(value)
		}
	}
	for key, value := range map[string]types.String{
		"notification_url":   plan.NotificationURL,
		"notification_email": plan.NotificationEmail,
		"export_bucket":      plan.ExportBucket,
		"api_ip_allowlist":   plan.APIIPAllowlist,
	} {
		if !value.IsUnknown() {
			patch[key] = nullableString(value)
		}
	}

	if err := r.client.UpdateOrganization(ctx, plan.Slug.ValueString(), patch); err != nil {
		resp.Diagnostics.AddError("Could not update organization", err.Error())
		return
	}
	organization, err := r.client.FindOrganization(ctx, plan.Slug.ValueString())
	if err != nil || organization == nil {
		resp.Diagnostics.AddError("Could not read organization after update", errorOrNil(err, "organization not found"))
		return
	}
	applyOrganization(organization, &plan)
	resp.Diagnostics.Append(resp.State.Set(ctx, &plan)...)
}

func (r *organizationResource) Delete(ctx context.Context, req resource.DeleteRequest, resp *resource.DeleteResponse) {
	var state organizationResourceModel
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}
	if err := r.client.DeleteOrganization(ctx, state.Slug.ValueString()); err != nil {
		var apiErr *client.APIError
		if errors.As(err, &apiErr) && apiErr.NotFound() {
			return
		}
		resp.Diagnostics.AddError("Could not delete organization", err.Error())
	}
}

func (r *organizationResource) ImportState(ctx context.Context, req resource.ImportStateRequest, resp *resource.ImportStateResponse) {
	resp.Diagnostics.Append(resp.State.SetAttribute(ctx, path.Root("id"), req.ID)...)
	resp.Diagnostics.Append(resp.State.SetAttribute(ctx, path.Root("slug"), req.ID)...)
}

func applyOrganization(organization *client.Organization, model *organizationResourceModel) {
	model.ID = types.StringValue(organization.Slug)
	model.Name = types.StringValue(organization.Name)
	model.Slug = types.StringValue(organization.Slug)
	model.MaxApplications = int64Value(organization.MaxApplications)
	model.MaxEnvironments = int64Value(organization.MaxEnvironments)
	model.MaxDatabases = int64Value(organization.MaxDatabases)
	model.MaxCaches = int64Value(organization.MaxCaches)
	model.MaxQueues = int64Value(organization.MaxQueues)
	model.MaxPreviews = int64Value(organization.MaxPreviews)
	model.MaxComputeSeconds = int64Value(organization.MaxComputeSeconds)
	model.MaxDatabaseGiBSeconds = int64Value(organization.MaxDatabaseGiBSeconds)
	model.MaxCacheMiBSeconds = int64Value(organization.MaxCacheMiBSeconds)
	model.MaxQueueWorkerSeconds = int64Value(organization.MaxQueueWorkerSeconds)
	model.NotificationURL = stringValue(organization.NotificationURL)
	model.NotificationEmail = stringValue(organization.NotificationEmail)
	model.UsageAlertThreshold = types.Int64Value(organization.UsageAlertThreshold)
	model.ExportBucket = stringValue(organization.ExportBucket)
	model.AuditRetentionDays = int64Value(organization.AuditRetentionDays)
	model.APIIPAllowlist = stringValue(organization.APIIPAllowlist)
	model.APIRequestBudget = int64Value(organization.APIRequestBudget)
}
