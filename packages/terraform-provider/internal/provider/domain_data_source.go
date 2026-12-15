package provider

import (
	"context"
	"fmt"

	"github.com/hashicorp/terraform-plugin-framework/datasource"
	"github.com/hashicorp/terraform-plugin-framework/datasource/schema"
	"github.com/hashicorp/terraform-plugin-framework/types"

	"github.com/flakolefluk/stratus/packages/terraform-provider/internal/client"
)

var _ datasource.DataSource = &domainDataSource{}

// NewDomainDataSource returns the stratus_domain data source.
func NewDomainDataSource() datasource.DataSource {
	return &domainDataSource{}
}

type domainDataSource struct {
	client *client.Client
}

type domainDataSourceModel struct {
	ID          types.String `tfsdk:"id"`
	Environment types.String `tfsdk:"environment"`
	Hostname    types.String `tfsdk:"hostname"`
	Kind        types.String `tfsdk:"kind"`
	Status      types.String `tfsdk:"status"`
}

func (d *domainDataSource) Metadata(_ context.Context, _ datasource.MetadataRequest, resp *datasource.MetadataResponse) {
	resp.TypeName = "stratus_domain"
}

func (d *domainDataSource) Schema(_ context.Context, _ datasource.SchemaRequest, resp *datasource.SchemaResponse) {
	resp.Schema = schema.Schema{
		Description: "Look up a custom domain on an environment.",
		Attributes: map[string]schema.Attribute{
			"id":          schema.StringAttribute{Computed: true},
			"environment": schema.StringAttribute{Required: true},
			"hostname":    schema.StringAttribute{Required: true},
			"kind":        schema.StringAttribute{Computed: true},
			"status":      schema.StringAttribute{Computed: true},
		},
	}
}

func (d *domainDataSource) Configure(_ context.Context, req datasource.ConfigureRequest, resp *datasource.ConfigureResponse) {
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

func (d *domainDataSource) Read(ctx context.Context, req datasource.ReadRequest, resp *datasource.ReadResponse) {
	var config domainDataSourceModel
	resp.Diagnostics.Append(req.Config.Get(ctx, &config)...)
	if resp.Diagnostics.HasError() {
		return
	}
	domain, err := d.client.FindDomain(ctx, config.Environment.ValueString(), config.Hostname.ValueString())
	if err != nil {
		resp.Diagnostics.AddError("Could not read domain", err.Error())
		return
	}
	if domain == nil {
		resp.Diagnostics.AddError("Domain not found", fmt.Sprintf("no domain %q in environment %q", config.Hostname.ValueString(), config.Environment.ValueString()))
		return
	}
	config.ID = types.StringValue(domain.Hostname)
	config.Hostname = types.StringValue(domain.Hostname)
	config.Kind = types.StringValue(domain.Kind)
	config.Status = types.StringValue(domain.Status)
	resp.Diagnostics.Append(resp.State.Set(ctx, &config)...)
}
