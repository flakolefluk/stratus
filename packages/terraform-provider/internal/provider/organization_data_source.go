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
	ID   types.Int64  `tfsdk:"id"`
	Name types.String `tfsdk:"name"`
	Slug types.String `tfsdk:"slug"`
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
	resp.Diagnostics.Append(resp.State.Set(ctx, &config)...)
}
