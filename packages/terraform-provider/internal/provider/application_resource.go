package provider

import (
	"context"
	"errors"
	"fmt"

	"github.com/hashicorp/terraform-plugin-framework/path"
	"github.com/hashicorp/terraform-plugin-framework/resource"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/booldefault"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/int64planmodifier"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/planmodifier"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/stringdefault"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/stringplanmodifier"
	"github.com/hashicorp/terraform-plugin-framework/types"

	"github.com/flakolefluk/stratus/packages/terraform-provider/internal/client"
)

var (
	_ resource.Resource                = &applicationResource{}
	_ resource.ResourceWithImportState = &applicationResource{}
)

// NewApplicationResource returns the stratus_application resource.
func NewApplicationResource() resource.Resource {
	return &applicationResource{}
}

type applicationResource struct {
	client *client.Client
}

type applicationModel struct {
	ID                    types.String `tfsdk:"id"`
	OrganizationID        types.Int64  `tfsdk:"organization_id"`
	Name                  types.String `tfsdk:"name"`
	Slug                  types.String `tfsdk:"slug"`
	Region                types.String `tfsdk:"region"`
	Repository            types.String `tfsdk:"repository"`
	Branch                types.String `tfsdk:"branch"`
	Framework             types.String `tfsdk:"framework"`
	BuildCommands         types.String `tfsdk:"build_commands"`
	Cluster               types.String `tfsdk:"cluster"`
	ApprovalWebhookURL    types.String `tfsdk:"approval_webhook_url"`
	ApprovalWebhookSecret types.String `tfsdk:"approval_webhook_secret"`
	NotificationsURL      types.String `tfsdk:"notifications_url"`
	NotificationsEmail    types.String `tfsdk:"notifications_email"`
	NotificationsSlack    types.String `tfsdk:"notifications_slack_url"`
	NotificationsSecret   types.String `tfsdk:"notifications_secret"`
	LogDrainURL           types.String `tfsdk:"log_drain_url"`
	RootDirectory         types.String `tfsdk:"root_directory"`
	PreviewDBBranch       types.Bool   `tfsdk:"preview_database_branch"`
	BuildkitAddr          types.String `tfsdk:"buildkit_addr"`
	TrafficAlert5xx       types.Int64  `tfsdk:"traffic_alert_5xx"`
	WakeAlertMs           types.Int64  `tfsdk:"wake_alert_ms"`
	Runtime               types.String `tfsdk:"runtime"`
}

func (r *applicationResource) Metadata(_ context.Context, _ resource.MetadataRequest, resp *resource.MetadataResponse) {
	resp.TypeName = "stratus_application"
}

func (r *applicationResource) Schema(_ context.Context, _ resource.SchemaRequest, resp *resource.SchemaResponse) {
	resp.Schema = schema.Schema{
		Description: "A Stratus application: the unit that owns environments, builds, and deploys.",
		Attributes: map[string]schema.Attribute{
			"id": schema.StringAttribute{
				Description: "Application slug (the same value as `slug`).",
				Computed:    true,
				PlanModifiers: []planmodifier.String{
					stringplanmodifier.UseStateForUnknown(),
				},
			},
			"organization_id": schema.Int64Attribute{
				Description: "Numeric organization id that owns the application.",
				Required:    true,
				PlanModifiers: []planmodifier.Int64{
					// Organization membership is not editable after creation.
					int64planmodifier.RequiresReplace(),
				},
			},
			"name": schema.StringAttribute{
				Description: "Human-readable application name. Renaming replaces the application.",
				Required:    true,
				PlanModifiers: []planmodifier.String{
					stringplanmodifier.RequiresReplace(),
				},
			},
			"slug": schema.StringAttribute{
				Description: "Globally unique slug; also the API path and Kubernetes name.",
				Required:    true,
				PlanModifiers: []planmodifier.String{
					stringplanmodifier.RequiresReplace(),
				},
			},
			"region": schema.StringAttribute{
				Description: "Region label for the application.",
				Optional:    true,
				Computed:    true,
				Default:     stringdefault.StaticString("local"),
				PlanModifiers: []planmodifier.String{
					stringplanmodifier.RequiresReplace(),
				},
			},
			"repository": schema.StringAttribute{
				Description: "Git repository (`owner/name`, URL, or the local-source placeholder).",
				Optional:    true,
			},
			"branch": schema.StringAttribute{
				Description: "Default branch.",
				Optional:    true,
				Computed:    true,
				Default:     stringdefault.StaticString("main"),
			},
			"framework": schema.StringAttribute{
				Description: "Detected or configured framework, e.g. `laravel-rust`.",
				Optional:    true,
			},
			"build_commands": schema.StringAttribute{
				Description: "Newline-separated build commands that replace the runtime defaults.",
				Optional:    true,
			},
			"cluster": schema.StringAttribute{
				Description: "Registered cluster to deploy into; unset deploys to the local cluster.",
				Optional:    true,
				PlanModifiers: []planmodifier.String{
					stringplanmodifier.UseStateForUnknown(),
				},
			},
			"approval_webhook_url": schema.StringAttribute{
				Description: "Per-application approval webhook URL; unset falls back to the organization's notification URL.",
				Optional:    true,
			},
			"approval_webhook_secret": schema.StringAttribute{
				Description: "HMAC-SHA256 secret for approval webhooks (write-only; unset clears it).",
				Optional:    true,
				Sensitive:   true,
			},
			"notifications_url": schema.StringAttribute{
				Description: "Deployment notification webhook URL; unset clears it.",
				Optional:    true,
			},
			"notifications_email": schema.StringAttribute{
				Description: "Deployment notification email; unset clears it.",
				Optional:    true,
			},
			"notifications_slack_url": schema.StringAttribute{
				Description: "Slack incoming-webhook URL for deployment notifications; unset clears it.",
				Optional:    true,
			},
			"notifications_secret": schema.StringAttribute{
				Description: "HMAC-SHA256 secret for notification webhooks (write-only; unset clears it).",
				Optional:    true,
				Sensitive:   true,
			},
			"log_drain_url": schema.StringAttribute{
				Description: "HTTP endpoint that receives container log lines; unset clears it.",
				Optional:    true,
			},
			"root_directory": schema.StringAttribute{
				Description: "Repository subdirectory used for builds; unset uses the repository root.",
				Optional:    true,
			},
			"preview_database_branch": schema.BoolAttribute{
				Description: "Branch the base database for every new preview.",
				Optional:    true,
				Computed:    true,
				Default:     booldefault.StaticBool(false),
			},
			"buildkit_addr": schema.StringAttribute{
				Description: "Remote BuildKit address for this application's builds; unset uses the platform builder.",
				Optional:    true,
			},
			"traffic_alert_5xx": schema.Int64Attribute{
				Description: "Alert when a host records at least this many 5xx responses.",
				Optional:    true,
			},
			"wake_alert_ms": schema.Int64Attribute{
				Description: "Alert when a host wake takes at least this many milliseconds.",
				Optional:    true,
			},
			"runtime": schema.StringAttribute{
				Description: "Runtime the control plane assigned (v0.1: `laravel-rust`).",
				Computed:    true,
				PlanModifiers: []planmodifier.String{
					stringplanmodifier.UseStateForUnknown(),
				},
			},
		},
	}
}

func (r *applicationResource) Configure(_ context.Context, req resource.ConfigureRequest, resp *resource.ConfigureResponse) {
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

func (r *applicationResource) Create(ctx context.Context, req resource.CreateRequest, resp *resource.CreateResponse) {
	var plan applicationModel
	resp.Diagnostics.Append(req.Plan.Get(ctx, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}

	input := client.CreateApplicationInput{
		OrganizationID: plan.OrganizationID.ValueInt64(),
		Name:           plan.Name.ValueString(),
		Slug:           plan.Slug.ValueString(),
		Region:         plan.Region.ValueString(),
		Repository:     stringPointer(plan.Repository),
		Branch:         stringPointer(plan.Branch),
		Cluster:        stringPointer(plan.Cluster),
	}

	application, err := r.client.CreateApplication(ctx, input)
	if err != nil {
		resp.Diagnostics.AddError("Could not create application", err.Error())
		return
	}

	patch := map[string]any{}
	if !plan.Framework.IsNull() {
		patch["framework"] = plan.Framework.ValueString()
	}
	if !plan.BuildCommands.IsNull() {
		patch["build_commands"] = plan.BuildCommands.ValueString()
	}
	if !plan.ApprovalWebhookURL.IsNull() && !plan.ApprovalWebhookURL.IsUnknown() {
		patch["approval_webhook_url"] = plan.ApprovalWebhookURL.ValueString()
	}
	if !plan.ApprovalWebhookSecret.IsNull() && !plan.ApprovalWebhookSecret.IsUnknown() {
		patch["approval_webhook_secret"] = plan.ApprovalWebhookSecret.ValueString()
	}
	for key, value := range applicationStringSettings(plan) {
		if !value.IsNull() && !value.IsUnknown() {
			patch[key] = value.ValueString()
		}
	}
	if !plan.NotificationsSecret.IsNull() && !plan.NotificationsSecret.IsUnknown() {
		patch["notifications_secret"] = plan.NotificationsSecret.ValueString()
	}
	if !plan.PreviewDBBranch.IsNull() && !plan.PreviewDBBranch.IsUnknown() {
		patch["preview_database_branch"] = plan.PreviewDBBranch.ValueBool()
	}
	if !plan.TrafficAlert5xx.IsNull() && !plan.TrafficAlert5xx.IsUnknown() {
		patch["traffic_alert_5xx"] = plan.TrafficAlert5xx.ValueInt64()
	}
	if !plan.WakeAlertMs.IsNull() && !plan.WakeAlertMs.IsUnknown() {
		patch["wake_alert_ms"] = plan.WakeAlertMs.ValueInt64()
	}
	if len(patch) > 0 {
		if err := r.client.UpdateApplication(ctx, application.Slug, patch); err != nil {
			resp.Diagnostics.AddError("Could not set application settings", err.Error())
			return
		}
		application, err = r.client.FindApplication(ctx, application.Slug)
		if err != nil || application == nil {
			resp.Diagnostics.AddError("Could not read the application after creation", errorOrNil(err, "application not found"))
			return
		}
	}

	applyApplication(application, &plan)
	resp.Diagnostics.Append(resp.State.Set(ctx, &plan)...)
}

func (r *applicationResource) Read(ctx context.Context, req resource.ReadRequest, resp *resource.ReadResponse) {
	var state applicationModel
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}

	application, err := r.client.FindApplication(ctx, state.Slug.ValueString())
	if err != nil {
		resp.Diagnostics.AddError("Could not read application", err.Error())
		return
	}
	if application == nil {
		resp.State.RemoveResource(ctx)
		return
	}

	applyApplication(application, &state)
	resp.Diagnostics.Append(resp.State.Set(ctx, &state)...)
}

func (r *applicationResource) Update(ctx context.Context, req resource.UpdateRequest, resp *resource.UpdateResponse) {
	var plan applicationModel
	resp.Diagnostics.Append(req.Plan.Get(ctx, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}

	patch := map[string]any{"branch": plan.Branch.ValueString()}
	if !plan.Repository.IsNull() && !plan.Repository.IsUnknown() {
		patch["repository"] = plan.Repository.ValueString()
	}
	if plan.Framework.IsNull() {
		patch["framework"] = nil
	} else {
		patch["framework"] = plan.Framework.ValueString()
	}
	if plan.BuildCommands.IsNull() {
		patch["build_commands"] = nil
	} else {
		patch["build_commands"] = plan.BuildCommands.ValueString()
	}
	if plan.Cluster.IsUnknown() {
		// Leave the current cluster alone.
	} else if plan.Cluster.IsNull() {
		patch["cluster"] = nil
	} else {
		patch["cluster"] = plan.Cluster.ValueString()
	}
	approvalWebhookPatch(plan, patch)
	applicationSettingsPatch(plan, patch)

	if err := r.client.UpdateApplication(ctx, plan.Slug.ValueString(), patch); err != nil {
		resp.Diagnostics.AddError("Could not update application", err.Error())
		return
	}

	application, err := r.client.FindApplication(ctx, plan.Slug.ValueString())
	if err != nil || application == nil {
		resp.Diagnostics.AddError("Could not read the application after update", errorOrNil(err, "application not found"))
		return
	}

	applyApplication(application, &plan)
	resp.Diagnostics.Append(resp.State.Set(ctx, &plan)...)
}

func (r *applicationResource) Delete(ctx context.Context, req resource.DeleteRequest, resp *resource.DeleteResponse) {
	var state applicationModel
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}

	if err := r.client.DeleteApplication(ctx, state.Slug.ValueString()); err != nil {
		var apiErr *client.APIError
		if errors.As(err, &apiErr) && apiErr.NotFound() {
			return
		}
		resp.Diagnostics.AddError("Could not delete application", err.Error())
	}
}

func (r *applicationResource) ImportState(ctx context.Context, req resource.ImportStateRequest, resp *resource.ImportStateResponse) {
	// The API routes applications by slug; seed both so Read can find it.
	resp.Diagnostics.Append(resp.State.SetAttribute(ctx, path.Root("id"), req.ID)...)
	resp.Diagnostics.Append(resp.State.SetAttribute(ctx, path.Root("slug"), req.ID)...)
}

func applicationStringSettings(model applicationModel) map[string]types.String {
	return map[string]types.String{
		"notifications_url":       model.NotificationsURL,
		"notifications_email":     model.NotificationsEmail,
		"notifications_slack_url": model.NotificationsSlack,
		"log_drain_url":           model.LogDrainURL,
		"root_directory":          model.RootDirectory,
		"buildkit_addr":           model.BuildkitAddr,
	}
}

func applicationSettingsPatch(model applicationModel, patch map[string]any) {
	for key, value := range applicationStringSettings(model) {
		if !value.IsUnknown() {
			patch[key] = nullableString(value)
		}
	}
	if !model.NotificationsSecret.IsUnknown() {
		if model.NotificationsSecret.IsNull() || model.NotificationsSecret.ValueString() == "" {
			patch["notifications_secret"] = ""
		} else {
			patch["notifications_secret"] = model.NotificationsSecret.ValueString()
		}
	}
	if !model.PreviewDBBranch.IsUnknown() {
		patch["preview_database_branch"] = model.PreviewDBBranch.ValueBool()
	}
	if !model.TrafficAlert5xx.IsUnknown() {
		patch["traffic_alert_5xx"] = nullableInt64(model.TrafficAlert5xx)
	}
	if !model.WakeAlertMs.IsUnknown() {
		patch["wake_alert_ms"] = nullableInt64(model.WakeAlertMs)
	}
}

func approvalWebhookPatch(model applicationModel, patch map[string]any) {
	if !model.ApprovalWebhookURL.IsUnknown() {
		if model.ApprovalWebhookURL.IsNull() {
			patch["approval_webhook_url"] = nil
		} else {
			patch["approval_webhook_url"] = model.ApprovalWebhookURL.ValueString()
		}
	}
	if !model.ApprovalWebhookSecret.IsUnknown() {
		if model.ApprovalWebhookSecret.IsNull() || model.ApprovalWebhookSecret.ValueString() == "" {
			patch["approval_webhook_secret"] = ""
		} else {
			patch["approval_webhook_secret"] = model.ApprovalWebhookSecret.ValueString()
		}
	}
}

func applyApplication(application *client.Application, model *applicationModel) {
	model.ID = types.StringValue(application.Slug)
	model.OrganizationID = types.Int64Value(application.OrganizationID)
	model.Name = types.StringValue(application.Name)
	model.Slug = types.StringValue(application.Slug)
	model.Region = types.StringValue(application.Region)
	model.Repository = stringValue(application.Repository)
	model.Branch = stringValue(application.Branch)
	model.Framework = stringValue(application.Framework)
	model.BuildCommands = stringValue(application.BuildCommands)
	model.Cluster = stringValue(application.Cluster)
	model.ApprovalWebhookURL = stringValue(application.ApprovalWebhookURL)
	model.NotificationsURL = stringValue(application.NotificationsURL)
	model.NotificationsEmail = stringValue(application.NotificationsEmail)
	model.NotificationsSlack = stringValue(application.NotificationsSlack)
	model.LogDrainURL = stringValue(application.LogDrainURL)
	model.RootDirectory = stringValue(application.RootDirectory)
	model.BuildkitAddr = stringValue(application.BuildkitAddr)
	model.PreviewDBBranch = types.BoolValue(application.PreviewDBBranch)
	model.TrafficAlert5xx = int64Value(application.TrafficAlert5xx)
	model.WakeAlertMs = int64Value(application.WakeAlertMs)
	model.Runtime = types.StringValue(application.Runtime)
}
