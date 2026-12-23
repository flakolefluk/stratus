package provider

import (
	"context"
	"fmt"

	"github.com/hashicorp/terraform-plugin-framework/datasource"
	"github.com/hashicorp/terraform-plugin-framework/datasource/schema"
	"github.com/hashicorp/terraform-plugin-framework/types"

	"github.com/flakolefluk/stratus/packages/terraform-provider/internal/client"
)

var _ datasource.DataSource = &cacheDataSource{}

// NewCacheDataSource returns the stratus_cache data source.
func NewCacheDataSource() datasource.DataSource {
	return &cacheDataSource{}
}

type cacheDataSource struct {
	client *client.Client
}

type cacheDataSourceModel struct {
	ID                types.String `tfsdk:"id"`
	Application       types.String `tfsdk:"application"`
	Name              types.String `tfsdk:"name"`
	SizeMB            types.Int64  `tfsdk:"size_mb"`
	EvictionPolicy    types.String `tfsdk:"eviction_policy"`
	External          types.Bool   `tfsdk:"external"`
	ExternalProvider  types.String `tfsdk:"external_provider"`
	SleepAfterSeconds types.Int64  `tfsdk:"sleep_after_seconds"`
	Host              types.String `tfsdk:"host"`
	Port              types.Int64  `tfsdk:"port"`
	Ready             types.Bool   `tfsdk:"ready"`
}

func (d *cacheDataSource) Metadata(_ context.Context, _ datasource.MetadataRequest, resp *datasource.MetadataResponse) {
	resp.TypeName = "stratus_cache"
}

func (d *cacheDataSource) Schema(_ context.Context, _ datasource.SchemaRequest, resp *datasource.SchemaResponse) {
	resp.Schema = schema.Schema{
		Description: "Look up a managed or attached cache.",
		Attributes: map[string]schema.Attribute{
			"id":                  schema.StringAttribute{Computed: true},
			"application":         schema.StringAttribute{Required: true},
			"name":                schema.StringAttribute{Required: true},
			"size_mb":             schema.Int64Attribute{Computed: true},
			"eviction_policy":     schema.StringAttribute{Computed: true},
			"external":            schema.BoolAttribute{Computed: true},
			"external_provider":   schema.StringAttribute{Computed: true},
			"sleep_after_seconds": schema.Int64Attribute{Computed: true},
			"host":                schema.StringAttribute{Computed: true},
			"port":                schema.Int64Attribute{Computed: true},
			"ready":               schema.BoolAttribute{Computed: true},
		},
	}
}

func (d *cacheDataSource) Configure(_ context.Context, req datasource.ConfigureRequest, resp *datasource.ConfigureResponse) {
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

func (d *cacheDataSource) Read(ctx context.Context, req datasource.ReadRequest, resp *datasource.ReadResponse) {
	var config cacheDataSourceModel
	resp.Diagnostics.Append(req.Config.Get(ctx, &config)...)
	if resp.Diagnostics.HasError() {
		return
	}
	cache, err := d.client.FindCache(ctx, config.Application.ValueString(), config.Name.ValueString())
	if err != nil {
		resp.Diagnostics.AddError("Could not read cache", err.Error())
		return
	}
	if cache == nil {
		resp.Diagnostics.AddError("Cache not found", fmt.Sprintf("no cache %q on %q", config.Name.ValueString(), config.Application.ValueString()))
		return
	}
	config.ID = types.StringValue(cache.Name)
	config.Name = types.StringValue(cache.Name)
	config.SizeMB = types.Int64Value(cache.Spec.SizeMb)
	config.EvictionPolicy = types.StringValue(cache.Spec.EvictionPolicy)
	config.External = types.BoolValue(cache.Spec.External)
	config.ExternalProvider = stringValue(cache.Spec.ExternalProvider)
	config.SleepAfterSeconds = int64Value(cache.Spec.SleepAfterSeconds)
	if cache.Status != nil {
		config.Host = stringValue(cache.Status.Host)
		if cache.Status.Port != nil {
			config.Port = types.Int64Value(int64(*cache.Status.Port))
		}
		config.Ready = types.BoolValue(cache.Status.Ready)
	}
	resp.Diagnostics.Append(resp.State.Set(ctx, &config)...)
}
