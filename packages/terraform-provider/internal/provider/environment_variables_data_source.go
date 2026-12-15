package provider

import (
	"context"
	"fmt"

	"github.com/hashicorp/terraform-plugin-framework/datasource"
	"github.com/hashicorp/terraform-plugin-framework/datasource/schema"
	"github.com/hashicorp/terraform-plugin-framework/types"

	"github.com/flakolefluk/stratus/packages/terraform-provider/internal/client"
)

var _ datasource.DataSource = &environmentVariablesDataSource{}

// NewEnvironmentVariablesDataSource returns the stratus_environment_variables data source.
func NewEnvironmentVariablesDataSource() datasource.DataSource {
	return &environmentVariablesDataSource{}
}

type environmentVariablesDataSource struct {
	client *client.Client
}

type environmentVariablesDataSourceModel struct {
	Environment types.String `tfsdk:"environment"`
	Variables   types.Map    `tfsdk:"variables"`
}

func (d *environmentVariablesDataSource) Metadata(_ context.Context, _ datasource.MetadataRequest, resp *datasource.MetadataResponse) {
	resp.TypeName = "stratus_environment_variables"
}

func (d *environmentVariablesDataSource) Schema(_ context.Context, _ datasource.SchemaRequest, resp *datasource.SchemaResponse) {
	resp.Schema = schema.Schema{
		Description: "Read all non-secret environment variables, including staged changes.",
		Attributes: map[string]schema.Attribute{
			"environment": schema.StringAttribute{Required: true},
			"variables":   schema.MapAttribute{ElementType: types.StringType, Computed: true},
		},
	}
}

func (d *environmentVariablesDataSource) Configure(_ context.Context, req datasource.ConfigureRequest, resp *datasource.ConfigureResponse) {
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

func (d *environmentVariablesDataSource) Read(ctx context.Context, req datasource.ReadRequest, resp *datasource.ReadResponse) {
	var config environmentVariablesDataSourceModel
	resp.Diagnostics.Append(req.Config.Get(ctx, &config)...)
	if resp.Diagnostics.HasError() {
		return
	}
	variables, err := d.client.ListEnvironmentVariables(ctx, config.Environment.ValueString())
	if err != nil {
		resp.Diagnostics.AddError("Could not read environment variables", err.Error())
		return
	}
	values, diags := types.MapValueFrom(ctx, types.StringType, variables)
	resp.Diagnostics.Append(diags...)
	config.Variables = values
	resp.Diagnostics.Append(resp.State.Set(ctx, &config)...)
}
