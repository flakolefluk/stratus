package provider

import (
	"context"
	"fmt"

	"github.com/hashicorp/terraform-plugin-framework/datasource"
	"github.com/hashicorp/terraform-plugin-framework/datasource/schema"
	"github.com/hashicorp/terraform-plugin-framework/types"

	"github.com/flakolefluk/stratus/packages/terraform-provider/internal/client"
)

var _ datasource.DataSource = &applicationDataSource{}

// NewApplicationDataSource returns the stratus_application data source.
func NewApplicationDataSource() datasource.DataSource {
	return &applicationDataSource{}
}

type applicationDataSource struct {
	client *client.Client
}

type applicationDataSourceModel struct {
	ID                 types.String `tfsdk:"id"`
	OrganizationID     types.Int64  `tfsdk:"organization_id"`
	Name               types.String `tfsdk:"name"`
	Slug               types.String `tfsdk:"slug"`
	Region             types.String `tfsdk:"region"`
	Repository         types.String `tfsdk:"repository"`
	Branch             types.String `tfsdk:"branch"`
	Framework          types.String `tfsdk:"framework"`
	BuildCommands      types.String `tfsdk:"build_commands"`
	ApprovalWebhookURL types.String `tfsdk:"approval_webhook_url"`
	NotificationsURL   types.String `tfsdk:"notifications_url"`
	NotificationsEmail types.String `tfsdk:"notifications_email"`
	NotificationsSlack types.String `tfsdk:"notifications_slack_url"`
	LogDrainURL        types.String `tfsdk:"log_drain_url"`
	RootDirectory      types.String `tfsdk:"root_directory"`
	PreviewDBBranch    types.Bool   `tfsdk:"preview_database_branch"`
	BuildkitAddr       types.String `tfsdk:"buildkit_addr"`
	TrafficAlert5xx    types.Int64  `tfsdk:"traffic_alert_5xx"`
	WakeAlertMs        types.Int64  `tfsdk:"wake_alert_ms"`
	Runtime            types.String `tfsdk:"runtime"`
}

func (d *applicationDataSource) Metadata(_ context.Context, _ datasource.MetadataRequest, resp *datasource.MetadataResponse) {
	resp.TypeName = "stratus_application"
}

func (d *applicationDataSource) Schema(_ context.Context, _ datasource.SchemaRequest, resp *datasource.SchemaResponse) {
	resp.Schema = schema.Schema{
		Description: "Look up an existing application by slug.",
		Attributes: map[string]schema.Attribute{
			"id": schema.StringAttribute{Computed: true},
			"organization_id": schema.Int64Attribute{
				Description: "Numeric organization id.",
				Computed:    true,
			},
			"name":   schema.StringAttribute{Computed: true},
			"region": schema.StringAttribute{Computed: true},
			"repository": schema.StringAttribute{
				Computed: true,
			},
			"branch":         schema.StringAttribute{Computed: true},
			"framework":      schema.StringAttribute{Computed: true},
			"build_commands": schema.StringAttribute{Computed: true},
			"approval_webhook_url": schema.StringAttribute{
				Computed: true,
			},
			"notifications_url":       schema.StringAttribute{Computed: true},
			"notifications_email":     schema.StringAttribute{Computed: true},
			"notifications_slack_url": schema.StringAttribute{Computed: true},
			"log_drain_url":           schema.StringAttribute{Computed: true},
			"root_directory":          schema.StringAttribute{Computed: true},
			"preview_database_branch": schema.BoolAttribute{Computed: true},
			"buildkit_addr":           schema.StringAttribute{Computed: true},
			"traffic_alert_5xx":       schema.Int64Attribute{Computed: true},
			"wake_alert_ms":           schema.Int64Attribute{Computed: true},
			"runtime":                 schema.StringAttribute{Computed: true},
			"slug": schema.StringAttribute{
				Description: "Application slug.",
				Required:    true,
			},
		},
	}
}

func (d *applicationDataSource) Configure(_ context.Context, req datasource.ConfigureRequest, resp *datasource.ConfigureResponse) {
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

func (d *applicationDataSource) Read(ctx context.Context, req datasource.ReadRequest, resp *datasource.ReadResponse) {
	var config applicationDataSourceModel
	resp.Diagnostics.Append(req.Config.Get(ctx, &config)...)
	if resp.Diagnostics.HasError() {
		return
	}

	application, err := d.client.FindApplication(ctx, config.Slug.ValueString())
	if err != nil {
		resp.Diagnostics.AddError("Could not list applications", err.Error())
		return
	}
	if application == nil {
		resp.Diagnostics.AddError("Application not found", fmt.Sprintf("no application with slug %q", config.Slug.ValueString()))
		return
	}

	config.ID = types.StringValue(application.Slug)
	config.OrganizationID = types.Int64Value(application.OrganizationID)
	config.Name = types.StringValue(application.Name)
	config.Slug = types.StringValue(application.Slug)
	config.Region = types.StringValue(application.Region)
	config.Repository = stringValue(application.Repository)
	config.Branch = stringValue(application.Branch)
	config.Framework = stringValue(application.Framework)
	config.BuildCommands = stringValue(application.BuildCommands)
	config.ApprovalWebhookURL = stringValue(application.ApprovalWebhookURL)
	config.NotificationsURL = stringValue(application.NotificationsURL)
	config.NotificationsEmail = stringValue(application.NotificationsEmail)
	config.NotificationsSlack = stringValue(application.NotificationsSlack)
	config.LogDrainURL = stringValue(application.LogDrainURL)
	config.RootDirectory = stringValue(application.RootDirectory)
	config.PreviewDBBranch = types.BoolValue(application.PreviewDBBranch)
	config.BuildkitAddr = stringValue(application.BuildkitAddr)
	config.TrafficAlert5xx = int64Value(application.TrafficAlert5xx)
	config.WakeAlertMs = int64Value(application.WakeAlertMs)
	config.Runtime = types.StringValue(application.Runtime)

	resp.Diagnostics.Append(resp.State.Set(ctx, &config)...)
}
