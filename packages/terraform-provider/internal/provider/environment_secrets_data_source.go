package provider

import (
	"context"
	"fmt"

	"github.com/hashicorp/terraform-plugin-framework/datasource"
	"github.com/hashicorp/terraform-plugin-framework/datasource/schema"
	"github.com/hashicorp/terraform-plugin-framework/types"

	"github.com/flakolefluk/stratus/packages/terraform-provider/internal/client"
)

var _ datasource.DataSource = &environmentSecretsDataSource{}

// NewEnvironmentSecretsDataSource returns the stratus_environment_secrets data source.
func NewEnvironmentSecretsDataSource() datasource.DataSource {
	return &environmentSecretsDataSource{}
}

type environmentSecretsDataSource struct {
	client *client.Client
}

type environmentSecretsDataSourceModel struct {
	Environment types.String `tfsdk:"environment"`
	Keys        types.List   `tfsdk:"keys"`
}

func (d *environmentSecretsDataSource) Metadata(_ context.Context, _ datasource.MetadataRequest, resp *datasource.MetadataResponse) {
	resp.TypeName = "stratus_environment_secrets"
}

func (d *environmentSecretsDataSource) Schema(_ context.Context, _ datasource.SchemaRequest, resp *datasource.SchemaResponse) {
	resp.Schema = schema.Schema{
		Description: "List the secret keys on an environment (values are never returned).",
		Attributes: map[string]schema.Attribute{
			"environment": schema.StringAttribute{Required: true},
			"keys":        schema.ListAttribute{ElementType: types.StringType, Computed: true},
		},
	}
}

func (d *environmentSecretsDataSource) Configure(_ context.Context, req datasource.ConfigureRequest, resp *datasource.ConfigureResponse) {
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

func (d *environmentSecretsDataSource) Read(ctx context.Context, req datasource.ReadRequest, resp *datasource.ReadResponse) {
	var config environmentSecretsDataSourceModel
	resp.Diagnostics.Append(req.Config.Get(ctx, &config)...)
	if resp.Diagnostics.HasError() {
		return
	}
	keys, err := d.client.ListEnvironmentSecretKeys(ctx, config.Environment.ValueString())
	if err != nil {
		resp.Diagnostics.AddError("Could not read environment secrets", err.Error())
		return
	}
	values, diags := types.ListValueFrom(ctx, types.StringType, keys)
	resp.Diagnostics.Append(diags...)
	config.Keys = values
	resp.Diagnostics.Append(resp.State.Set(ctx, &config)...)
}
