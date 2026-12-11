package provider

import (
	"context"
	"encoding/json"
	"fmt"

	"github.com/hashicorp/terraform-plugin-framework/datasource"
	"github.com/hashicorp/terraform-plugin-framework/datasource/schema"
	"github.com/hashicorp/terraform-plugin-framework/types"

	"github.com/flakolefluk/stratus/packages/terraform-provider/internal/client"
)

var _ datasource.DataSource = &environmentDataSource{}

// NewEnvironmentDataSource returns the stratus_environment data source.
func NewEnvironmentDataSource() datasource.DataSource {
	return &environmentDataSource{}
}

type environmentDataSource struct {
	client *client.Client
}

type environmentDataSourceModel struct {
	ID          types.String `tfsdk:"id"`
	Application types.String `tfsdk:"application"`
	Name        types.String `tfsdk:"name"`
	Slug        types.String `tfsdk:"slug"`
	Branch      types.String `tfsdk:"branch"`
	Status      types.String `tfsdk:"status"`
	Host        types.String `tfsdk:"host"`
	Image       types.String `tfsdk:"image"`
}

func (d *environmentDataSource) Metadata(_ context.Context, _ datasource.MetadataRequest, resp *datasource.MetadataResponse) {
	resp.TypeName = "stratus_environment"
}

func (d *environmentDataSource) Schema(_ context.Context, _ datasource.SchemaRequest, resp *datasource.SchemaResponse) {
	resp.Schema = schema.Schema{
		Description: "Look up an environment by application and slug.",
		Attributes: map[string]schema.Attribute{
			"id": schema.StringAttribute{Computed: true},
			"application": schema.StringAttribute{
				Description: "Application slug that owns the environment.",
				Required:    true,
			},
			"slug": schema.StringAttribute{
				Description: "Environment slug.",
				Required:    true,
			},
			"name":   schema.StringAttribute{Computed: true},
			"branch": schema.StringAttribute{Computed: true},
			"status": schema.StringAttribute{Computed: true},
			"host":   schema.StringAttribute{Computed: true},
			"image":  schema.StringAttribute{Computed: true},
		},
	}
}

func (d *environmentDataSource) Configure(_ context.Context, req datasource.ConfigureRequest, resp *datasource.ConfigureResponse) {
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

func (d *environmentDataSource) Read(ctx context.Context, req datasource.ReadRequest, resp *datasource.ReadResponse) {
	var config environmentDataSourceModel
	resp.Diagnostics.Append(req.Config.Get(ctx, &config)...)
	if resp.Diagnostics.HasError() {
		return
	}

	environment, err := d.client.FindEnvironment(ctx, config.Application.ValueString(), config.Slug.ValueString())
	if err != nil {
		resp.Diagnostics.AddError("Could not list environments", err.Error())
		return
	}
	if environment == nil {
		resp.Diagnostics.AddError(
			"Environment not found",
			fmt.Sprintf("no environment %q in application %q", config.Slug.ValueString(), config.Application.ValueString()),
		)
		return
	}

	config.ID = types.StringValue(environment.Slug)
	config.Name = types.StringValue(environment.Name)
	config.Slug = types.StringValue(environment.Slug)
	config.Branch = types.StringValue(environment.Branch)
	config.Status = types.StringValue(environment.Status)

	var settings client.EnvironmentSettings
	if environment.Settings != "" {
		_ = json.Unmarshal([]byte(environment.Settings), &settings)
	}
	if settings.Host != "" {
		config.Host = types.StringValue(settings.Host)
	} else {
		config.Host = types.StringNull()
	}
	config.Image = stringValue(settings.Image)

	resp.Diagnostics.Append(resp.State.Set(ctx, &config)...)
}
