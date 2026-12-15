package provider

import (
	"context"
	"os"

	"github.com/hashicorp/terraform-plugin-framework/datasource"
	"github.com/hashicorp/terraform-plugin-framework/path"
	"github.com/hashicorp/terraform-plugin-framework/provider"
	"github.com/hashicorp/terraform-plugin-framework/provider/schema"
	"github.com/hashicorp/terraform-plugin-framework/resource"
	"github.com/hashicorp/terraform-plugin-framework/types"

	"github.com/flakolefluk/stratus/packages/terraform-provider/internal/client"
)

var _ provider.Provider = &stratusProvider{}

// New returns the Stratus provider for the given version.
func New(version string) func() provider.Provider {
	return func() provider.Provider {
		return &stratusProvider{version: version}
	}
}

type stratusProvider struct {
	version string
}

type providerModel struct {
	Endpoint types.String `tfsdk:"endpoint"`
	Token    types.String `tfsdk:"token"`
}

func (p *stratusProvider) Metadata(_ context.Context, _ provider.MetadataRequest, resp *provider.MetadataResponse) {
	resp.TypeName = "stratus"
	resp.Version = p.version
}

func (p *stratusProvider) Schema(_ context.Context, _ provider.SchemaRequest, resp *provider.SchemaResponse) {
	resp.Schema = schema.Schema{
		Description: "Manage Stratus applications and environments.",
		Attributes: map[string]schema.Attribute{
			"endpoint": schema.StringAttribute{
				Description: "Control-plane base URL. Defaults to STRATUS_ENDPOINT or http://127.0.0.1:8000.",
				Optional:    true,
			},
			"token": schema.StringAttribute{
				Description: "API token. Defaults to STRATUS_TOKEN.",
				Optional:    true,
				Sensitive:   true,
			},
		},
	}
}

func (p *stratusProvider) Configure(ctx context.Context, req provider.ConfigureRequest, resp *provider.ConfigureResponse) {
	var config providerModel
	resp.Diagnostics.Append(req.Config.Get(ctx, &config)...)
	if resp.Diagnostics.HasError() {
		return
	}

	endpoint := config.Endpoint.ValueString()
	if endpoint == "" {
		endpoint = envOr("STRATUS_ENDPOINT", "http://127.0.0.1:8000")
	}
	token := config.Token.ValueString()
	if token == "" {
		token = os.Getenv("STRATUS_TOKEN")
	}

	if endpoint == "" {
		resp.Diagnostics.AddAttributeError(
			path.Root("endpoint"),
			"Missing endpoint",
			"Set the endpoint attribute or STRATUS_ENDPOINT.",
		)
		return
	}

	api := client.New(endpoint, token)
	resp.ResourceData = api
	resp.DataSourceData = api
}

func (p *stratusProvider) Resources(_ context.Context) []func() resource.Resource {
	return []func() resource.Resource{
		NewApplicationResource,
		NewEnvironmentResource,
		NewDatabaseResource,
		NewCacheResource,
		NewQueueResource,
		NewBucketResource,
		NewDomainResource,
		NewTokenResource,
		NewPreviewResource,
		NewEnvironmentVariableResource,
		NewEnvironmentSecretResource,
		NewClusterResource,
		NewOrganizationResource,
		NewOrganizationSecretResource,
		NewReverbResource,
	}
}

func (p *stratusProvider) DataSources(_ context.Context) []func() datasource.DataSource {
	return []func() datasource.DataSource{
		NewOrganizationDataSource,
		NewApplicationDataSource,
		NewEnvironmentDataSource,
		NewClusterDataSource,
		NewDomainDataSource,
		NewPreviewDataSource,
		NewDatabaseDataSource,
		NewCacheDataSource,
		NewQueueDataSource,
		NewBucketDataSource,
		NewTokenDataSource,
		NewEnvironmentVariablesDataSource,
		NewEnvironmentSecretsDataSource,
		NewOrganizationSecretsDataSource,
		NewDeploymentDataSource,
		NewEnvironmentDoctorDataSource,
	}
}

func envOr(name, fallback string) string {
	if value := os.Getenv(name); value != "" {
		return value
	}
	return fallback
}

// apiClient pulls the configured client out of resource data.
func apiClient(data any) (*client.Client, bool) {
	api, ok := data.(*client.Client)
	return api, ok
}
