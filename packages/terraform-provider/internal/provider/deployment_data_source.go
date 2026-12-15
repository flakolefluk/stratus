package provider

import (
	"context"

	"github.com/hashicorp/terraform-plugin-framework/datasource"
	"github.com/hashicorp/terraform-plugin-framework/datasource/schema"
	"github.com/hashicorp/terraform-plugin-framework/types"

	"github.com/flakolefluk/stratus/packages/terraform-provider/internal/client"
)

var _ datasource.DataSource = &deploymentDataSource{}

// NewDeploymentDataSource returns the stratus_deployment data source.
func NewDeploymentDataSource() datasource.DataSource {
	return &deploymentDataSource{}
}

type deploymentDataSource struct {
	client *client.Client
}

type deploymentDataSourceModel struct {
	ID            types.Int64  `tfsdk:"id"`
	EnvironmentID types.Int64  `tfsdk:"environment_id"`
	CommitSHA     types.String `tfsdk:"commit_sha"`
	Status        types.String `tfsdk:"status"`
	TriggeredBy   types.String `tfsdk:"triggered_by"`
	Image         types.String `tfsdk:"image"`
	Digest        types.String `tfsdk:"digest"`
	FailureReason types.String `tfsdk:"failure_reason"`
	StartedAt     types.String `tfsdk:"started_at"`
	FinishedAt    types.String `tfsdk:"finished_at"`
	ApprovedAt    types.String `tfsdk:"approved_at"`
	CreatedAt     types.String `tfsdk:"created_at"`
}

func (d *deploymentDataSource) Metadata(_ context.Context, _ datasource.MetadataRequest, resp *datasource.MetadataResponse) {
	resp.TypeName = "stratus_deployment"
}

func (d *deploymentDataSource) Schema(_ context.Context, _ datasource.SchemaRequest, resp *datasource.SchemaResponse) {
	resp.Schema = schema.Schema{
		Description: "Look up a deployment by id.",
		Attributes: map[string]schema.Attribute{
			"id":             schema.Int64Attribute{Required: true},
			"environment_id": schema.Int64Attribute{Computed: true},
			"commit_sha":     schema.StringAttribute{Computed: true},
			"status":         schema.StringAttribute{Computed: true},
			"triggered_by":   schema.StringAttribute{Computed: true},
			"image":          schema.StringAttribute{Computed: true},
			"digest":         schema.StringAttribute{Computed: true},
			"failure_reason": schema.StringAttribute{Computed: true},
			"started_at":     schema.StringAttribute{Computed: true},
			"finished_at":    schema.StringAttribute{Computed: true},
			"approved_at":    schema.StringAttribute{Computed: true},
			"created_at":     schema.StringAttribute{Computed: true},
		},
	}
}

func (d *deploymentDataSource) Configure(_ context.Context, req datasource.ConfigureRequest, resp *datasource.ConfigureResponse) {
	if req.ProviderData == nil {
		return
	}
	api, ok := apiClient(req.ProviderData)
	if !ok {
		resp.Diagnostics.AddError("Unexpected provider data", "provider data is not a Stratus client")
		return
	}
	d.client = api
}

func (d *deploymentDataSource) Read(ctx context.Context, req datasource.ReadRequest, resp *datasource.ReadResponse) {
	var config deploymentDataSourceModel
	resp.Diagnostics.Append(req.Config.Get(ctx, &config)...)
	if resp.Diagnostics.HasError() {
		return
	}
	deployment, err := d.client.GetDeployment(ctx, config.ID.ValueInt64())
	if err != nil {
		resp.Diagnostics.AddError("Could not read deployment", err.Error())
		return
	}
	config.EnvironmentID = types.Int64Value(deployment.EnvironmentID)
	config.CommitSHA = types.StringValue(deployment.CommitSHA)
	config.Status = types.StringValue(deployment.Status)
	config.TriggeredBy = types.StringValue(deployment.TriggeredBy)
	config.Image = stringValue(deployment.Image)
	config.Digest = stringValue(deployment.Digest)
	config.FailureReason = stringValue(deployment.FailureReason)
	config.StartedAt = stringValue(deployment.StartedAt)
	config.FinishedAt = stringValue(deployment.FinishedAt)
	config.ApprovedAt = stringValue(deployment.ApprovedAt)
	config.CreatedAt = types.StringValue(deployment.CreatedAt)
	resp.Diagnostics.Append(resp.State.Set(ctx, &config)...)
}
