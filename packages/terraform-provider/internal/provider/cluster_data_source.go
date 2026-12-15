package provider

import (
	"context"
	"fmt"

	"github.com/hashicorp/terraform-plugin-framework/datasource"
	"github.com/hashicorp/terraform-plugin-framework/datasource/schema"
	"github.com/hashicorp/terraform-plugin-framework/types"

	"github.com/flakolefluk/stratus/packages/terraform-provider/internal/client"
)

var _ datasource.DataSource = &clusterDataSource{}

// NewClusterDataSource returns the stratus_cluster data source.
func NewClusterDataSource() datasource.DataSource {
	return &clusterDataSource{}
}

type clusterDataSource struct {
	client *client.Client
}

type clusterDataSourceModel struct {
	ID            types.String `tfsdk:"id"`
	Name          types.String `tfsdk:"name"`
	APIURL        types.String `tfsdk:"api_url"`
	Namespace     types.String `tfsdk:"namespace"`
	GatewayURL    types.String `tfsdk:"gateway_url"`
	EdgeNamespace types.String `tfsdk:"edge_namespace"`
}

func (d *clusterDataSource) Metadata(_ context.Context, _ datasource.MetadataRequest, resp *datasource.MetadataResponse) {
	resp.TypeName = "stratus_cluster"
}

func (d *clusterDataSource) Schema(_ context.Context, _ datasource.SchemaRequest, resp *datasource.SchemaResponse) {
	resp.Schema = schema.Schema{
		Description: "Look up a registered data-plane cluster by name.",
		Attributes: map[string]schema.Attribute{
			"id":             schema.StringAttribute{Computed: true},
			"name":           schema.StringAttribute{Required: true},
			"api_url":        schema.StringAttribute{Computed: true},
			"namespace":      schema.StringAttribute{Computed: true},
			"gateway_url":    schema.StringAttribute{Computed: true},
			"edge_namespace": schema.StringAttribute{Computed: true},
		},
	}
}

func (d *clusterDataSource) Configure(_ context.Context, req datasource.ConfigureRequest, resp *datasource.ConfigureResponse) {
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

func (d *clusterDataSource) Read(ctx context.Context, req datasource.ReadRequest, resp *datasource.ReadResponse) {
	var config clusterDataSourceModel
	resp.Diagnostics.Append(req.Config.Get(ctx, &config)...)
	if resp.Diagnostics.HasError() {
		return
	}
	cluster, err := d.client.FindCluster(ctx, config.Name.ValueString())
	if err != nil {
		resp.Diagnostics.AddError("Could not read cluster", err.Error())
		return
	}
	if cluster == nil {
		resp.Diagnostics.AddError("Cluster not found", fmt.Sprintf("no cluster named %q", config.Name.ValueString()))
		return
	}
	config.ID = types.StringValue(cluster.Name)
	config.Name = types.StringValue(cluster.Name)
	config.APIURL = types.StringValue(cluster.APIURL)
	config.Namespace = types.StringValue(cluster.Namespace)
	config.GatewayURL = stringValue(cluster.GatewayURL)
	config.EdgeNamespace = types.StringValue(cluster.EdgeNamespace)
	resp.Diagnostics.Append(resp.State.Set(ctx, &config)...)
}
