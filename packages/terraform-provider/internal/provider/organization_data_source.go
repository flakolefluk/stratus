package provider

import (
	"context"
	"fmt"

	"github.com/hashicorp/terraform-plugin-framework/datasource"
	"github.com/hashicorp/terraform-plugin-framework/datasource/schema"
	"github.com/hashicorp/terraform-plugin-framework/types"

	"github.com/flakolefluk/stratus/packages/terraform-provider/internal/client"
)

var _ datasource.DataSource = &organizationDataSource{}

// NewOrganizationDataSource returns the stratus_organization data source.
func NewOrganizationDataSource() datasource.DataSource {
	return &organizationDataSource{}
}

type organizationDataSource struct {
	client *client.Client
}

type organizationModel struct {
	ID                    types.Int64  `tfsdk:"id"`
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

func (d *organizationDataSource) Metadata(_ context.Context, _ datasource.MetadataRequest, resp *datasource.MetadataResponse) {
	resp.TypeName = "stratus_organization"
}

func (d *organizationDataSource) Schema(_ context.Context, _ datasource.SchemaRequest, resp *datasource.SchemaResponse) {
	resp.Schema = schema.Schema{
		Description: "Look up an organization by slug, for its numeric id.",
		Attributes: map[string]schema.Attribute{
			"id": schema.Int64Attribute{
				Description: "Numeric organization id used by stratus_application.",
				Computed:    true,
			},
			"name": schema.StringAttribute{
				Description: "Organization name.",
				Computed:    true,
			},
			"slug": schema.StringAttribute{
				Description: "Organization slug.",
				Required:    true,
			},
			"max_applications":         schema.Int64Attribute{Computed: true},
			"max_environments":         schema.Int64Attribute{Computed: true},
			"max_databases":            schema.Int64Attribute{Computed: true},
			"max_caches":               schema.Int64Attribute{Computed: true},
			"max_queues":               schema.Int64Attribute{Computed: true},
			"max_previews":             schema.Int64Attribute{Computed: true},
			"max_compute_seconds":      schema.Int64Attribute{Computed: true},
			"max_database_gib_seconds": schema.Int64Attribute{Computed: true},
			"max_cache_mib_seconds":    schema.Int64Attribute{Computed: true},
			"max_queue_worker_seconds": schema.Int64Attribute{Computed: true},
			"notification_url":         schema.StringAttribute{Computed: true},
			"notification_email":       schema.StringAttribute{Computed: true},
			"usage_alert_threshold":    schema.Int64Attribute{Computed: true},
			"export_bucket":            schema.StringAttribute{Computed: true},
			"audit_retention_days":     schema.Int64Attribute{Computed: true},
			"api_ip_allowlist":         schema.StringAttribute{Computed: true},
			"api_request_budget":       schema.Int64Attribute{Computed: true},
		},
	}
}

func (d *organizationDataSource) Configure(_ context.Context, req datasource.ConfigureRequest, resp *datasource.ConfigureResponse) {
	if req.ProviderData == nil {
		return
	}
	api, ok := apiClient(req.ProviderData)
	if !ok {
		resp.Diagnostics.AddError("Unexpected provider data", fmt.Sprintf("got %T", req.ProviderData))
		return
	}
	d.client = api
}

func (d *organizationDataSource) Read(ctx context.Context, req datasource.ReadRequest, resp *datasource.ReadResponse) {
	var config organizationModel
	resp.Diagnostics.Append(req.Config.Get(ctx, &config)...)
	if resp.Diagnostics.HasError() {
		return
	}

	organization, err := d.client.FindOrganization(ctx, config.Slug.ValueString())
	if err != nil {
		resp.Diagnostics.AddError("Could not list organizations", err.Error())
		return
	}
	if organization == nil {
		resp.Diagnostics.AddError("Organization not found", fmt.Sprintf("no organization with slug %q", config.Slug.ValueString()))
		return
	}

	config.ID = types.Int64Value(organization.ID)
	config.Name = types.StringValue(organization.Name)
	config.Slug = types.StringValue(organization.Slug)
	config.MaxApplications = int64Value(organization.MaxApplications)
	config.MaxEnvironments = int64Value(organization.MaxEnvironments)
	config.MaxDatabases = int64Value(organization.MaxDatabases)
	config.MaxCaches = int64Value(organization.MaxCaches)
	config.MaxQueues = int64Value(organization.MaxQueues)
	config.MaxPreviews = int64Value(organization.MaxPreviews)
	config.MaxComputeSeconds = int64Value(organization.MaxComputeSeconds)
	config.MaxDatabaseGiBSeconds = int64Value(organization.MaxDatabaseGiBSeconds)
	config.MaxCacheMiBSeconds = int64Value(organization.MaxCacheMiBSeconds)
	config.MaxQueueWorkerSeconds = int64Value(organization.MaxQueueWorkerSeconds)
	config.NotificationURL = stringValue(organization.NotificationURL)
	config.NotificationEmail = stringValue(organization.NotificationEmail)
	config.UsageAlertThreshold = types.Int64Value(organization.UsageAlertThreshold)
	config.ExportBucket = stringValue(organization.ExportBucket)
	config.AuditRetentionDays = int64Value(organization.AuditRetentionDays)
	config.APIIPAllowlist = stringValue(organization.APIIPAllowlist)
	config.APIRequestBudget = int64Value(organization.APIRequestBudget)
	resp.Diagnostics.Append(resp.State.Set(ctx, &config)...)
}
