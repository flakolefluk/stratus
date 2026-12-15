package provider

import (
	"context"
	"fmt"

	"github.com/hashicorp/terraform-plugin-framework/datasource"
	"github.com/hashicorp/terraform-plugin-framework/datasource/schema"
	"github.com/hashicorp/terraform-plugin-framework/types"

	"github.com/flakolefluk/stratus/packages/terraform-provider/internal/client"
)

var _ datasource.DataSource = &previewDataSource{}

// NewPreviewDataSource returns the stratus_preview data source.
func NewPreviewDataSource() datasource.DataSource {
	return &previewDataSource{}
}

type previewDataSource struct {
	client *client.Client
}

type previewDataSourceModel struct {
	ID          types.String `tfsdk:"id"`
	Application types.String `tfsdk:"application"`
	PullRequest types.Int64  `tfsdk:"pull_request"`
	Branch      types.String `tfsdk:"branch"`
	Host        types.String `tfsdk:"host"`
	Status      types.String `tfsdk:"status"`
}

func (d *previewDataSource) Metadata(_ context.Context, _ datasource.MetadataRequest, resp *datasource.MetadataResponse) {
	resp.TypeName = "stratus_preview"
}

func (d *previewDataSource) Schema(_ context.Context, _ datasource.SchemaRequest, resp *datasource.SchemaResponse) {
	resp.Schema = schema.Schema{
		Description: "Look up an application preview by pull request.",
		Attributes: map[string]schema.Attribute{
			"id":           schema.StringAttribute{Computed: true},
			"application":  schema.StringAttribute{Required: true},
			"pull_request": schema.Int64Attribute{Required: true},
			"branch":       schema.StringAttribute{Computed: true},
			"host":         schema.StringAttribute{Computed: true},
			"status":       schema.StringAttribute{Computed: true},
		},
	}
}

func (d *previewDataSource) Configure(_ context.Context, req datasource.ConfigureRequest, resp *datasource.ConfigureResponse) {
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

func (d *previewDataSource) Read(ctx context.Context, req datasource.ReadRequest, resp *datasource.ReadResponse) {
	var config previewDataSourceModel
	resp.Diagnostics.Append(req.Config.Get(ctx, &config)...)
	if resp.Diagnostics.HasError() {
		return
	}
	preview, err := d.client.FindPreviewByPullRequest(ctx, config.Application.ValueString(), config.PullRequest.ValueInt64())
	if err != nil {
		resp.Diagnostics.AddError("Could not read preview", err.Error())
		return
	}
	if preview == nil {
		resp.Diagnostics.AddError("Preview not found", fmt.Sprintf("no preview for %s#%d", config.Application.ValueString(), config.PullRequest.ValueInt64()))
		return
	}
	config.ID = types.StringValue(fmt.Sprintf("%d", preview.ID))
	config.PullRequest = types.Int64Value(preview.PullRequest)
	config.Branch = types.StringValue(preview.Branch)
	config.Host = types.StringValue(preview.Host)
	config.Status = types.StringValue(preview.Status)
	resp.Diagnostics.Append(resp.State.Set(ctx, &config)...)
}
