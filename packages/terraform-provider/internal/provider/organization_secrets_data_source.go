package provider

import (
	"context"
	"fmt"

	"github.com/hashicorp/terraform-plugin-framework/datasource"
	"github.com/hashicorp/terraform-plugin-framework/datasource/schema"
	"github.com/hashicorp/terraform-plugin-framework/types"

	"github.com/flakolefluk/stratus/packages/terraform-provider/internal/client"
)

var _ datasource.DataSource = &organizationSecretsDataSource{}

// NewOrganizationSecretsDataSource returns the stratus_organization_secrets data source.
func NewOrganizationSecretsDataSource() datasource.DataSource {
	return &organizationSecretsDataSource{}
}

type organizationSecretsDataSource struct {
	client *client.Client
}

type organizationSecretsDataSourceModel struct {
	Organization types.String `tfsdk:"organization"`
	Keys         types.List   `tfsdk:"keys"`
}

func (d *organizationSecretsDataSource) Metadata(_ context.Context, _ datasource.MetadataRequest, resp *datasource.MetadataResponse) {
	resp.TypeName = "stratus_organization_secrets"
}

func (d *organizationSecretsDataSource) Schema(_ context.Context, _ datasource.SchemaRequest, resp *datasource.SchemaResponse) {
	resp.Schema = schema.Schema{
		Description: "List the shared secret keys on an organization (values are never returned).",
		Attributes: map[string]schema.Attribute{
			"organization": schema.StringAttribute{Required: true},
			"keys":         schema.ListAttribute{ElementType: types.StringType, Computed: true},
		},
	}
}

func (d *organizationSecretsDataSource) Configure(_ context.Context, req datasource.ConfigureRequest, resp *datasource.ConfigureResponse) {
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

func (d *organizationSecretsDataSource) Read(ctx context.Context, req datasource.ReadRequest, resp *datasource.ReadResponse) {
	var config organizationSecretsDataSourceModel
	resp.Diagnostics.Append(req.Config.Get(ctx, &config)...)
	if resp.Diagnostics.HasError() {
		return
	}
	keys, err := d.client.ListOrganizationSecretKeys(ctx, config.Organization.ValueString())
	if err != nil {
		resp.Diagnostics.AddError("Could not read organization secrets", err.Error())
		return
	}
	values, diags := types.ListValueFrom(ctx, types.StringType, keys)
	resp.Diagnostics.Append(diags...)
	config.Keys = values
	resp.Diagnostics.Append(resp.State.Set(ctx, &config)...)
}
