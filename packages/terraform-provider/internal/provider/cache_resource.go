package provider

import (
	"context"
	"fmt"

	"github.com/hashicorp/terraform-plugin-framework/diag"
	"github.com/hashicorp/terraform-plugin-framework/resource"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/booldefault"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/boolplanmodifier"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/planmodifier"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/stringplanmodifier"
	"github.com/hashicorp/terraform-plugin-framework/types"

	"github.com/flakolefluk/stratus/packages/terraform-provider/internal/client"
)

var (
	_ resource.Resource                = &cacheResource{}
	_ resource.ResourceWithImportState = &cacheResource{}
)

// NewCacheResource returns the stratus_cache resource.
func NewCacheResource() resource.Resource {
	return &cacheResource{}
}

type cacheResource struct {
	client *client.Client
}

type cacheModel struct {
	ID                types.String `tfsdk:"id"`
	Application       types.String `tfsdk:"application"`
	Name              types.String `tfsdk:"name"`
	SizeMb            types.Int64  `tfsdk:"size_mb"`
	EvictionPolicy    types.String `tfsdk:"eviction_policy"`
	SleepAfterSeconds types.Int64  `tfsdk:"sleep_after_seconds"`
	External          types.Bool   `tfsdk:"external"`
	ExternalProvider  types.String `tfsdk:"external_provider"`
	URL               types.String `tfsdk:"url"`
	Host              types.String `tfsdk:"host"`
	Port              types.Int64  `tfsdk:"port"`
}

func (r *cacheResource) ImportState(ctx context.Context, req resource.ImportStateRequest, resp *resource.ImportStateResponse) {
	setImportState(ctx, req, resp)
}

func (r *cacheResource) Metadata(_ context.Context, _ resource.MetadataRequest, resp *resource.MetadataResponse) {
	resp.TypeName = "stratus_cache"
}

func (r *cacheResource) Schema(_ context.Context, _ resource.SchemaRequest, resp *resource.SchemaResponse) {
	replace := []planmodifier.String{stringplanmodifier.RequiresReplace()}
	resp.Schema = schema.Schema{
		Description: "A managed Redis/Valkey cache or an attached external one.",
		Attributes: map[string]schema.Attribute{
			"id": schema.StringAttribute{
				Description: "Cache name.",
				Computed:    true,
				PlanModifiers: []planmodifier.String{
					stringplanmodifier.UseStateForUnknown(),
				},
			},
			"application": schema.StringAttribute{
				Description:   "Application slug that owns the cache.",
				Required:      true,
				PlanModifiers: replace,
			},
			"name": schema.StringAttribute{
				Description:   "Cache name (also the CR name).",
				Required:      true,
				PlanModifiers: replace,
			},
			"size_mb": schema.Int64Attribute{
				Description: "Memory size in MiB for a managed cache.",
				Optional:    true,
				Computed:    true,
			},
			"eviction_policy": schema.StringAttribute{
				Description: "Redis eviction policy (server default `allkeys-lru`).",
				Optional:    true,
				Computed:    true,
			},
			"sleep_after_seconds": schema.Int64Attribute{
				Description: "Scale to zero after this many idle seconds.",
				Optional:    true,
			},
			"external": schema.BoolAttribute{
				Description: "Attach an existing Redis server instead of provisioning one.",
				Optional:    true,
				Computed:    true,
				Default:     booldefault.StaticBool(false),
				PlanModifiers: []planmodifier.Bool{
					boolplanmodifier.RequiresReplace(),
				},
			},
			"external_provider": schema.StringAttribute{
				Description:   "External cache provider preset (`generic`, `aws-elasticache`, or `upstash`).",
				Optional:      true,
				Computed:      true,
				PlanModifiers: replace,
			},
			"url": schema.StringAttribute{
				Description:   "Connection URL for an external cache (`redis://` or `rediss://`). Write-only.",
				Optional:      true,
				Sensitive:     true,
				PlanModifiers: replace,
			},
			"host": schema.StringAttribute{
				Description: "Connection host from the cache status.",
				Computed:    true,
				PlanModifiers: []planmodifier.String{
					stringplanmodifier.UseStateForUnknown(),
				},
			},
			"port": schema.Int64Attribute{
				Description: "Connection port from the cache status.",
				Computed:    true,
			},
		},
	}
}

func (r *cacheResource) Configure(_ context.Context, req resource.ConfigureRequest, resp *resource.ConfigureResponse) {
	if req.ProviderData == nil {
		return
	}
	api, ok := apiClient(req.ProviderData)
	if !ok {
		resp.Diagnostics.AddError("Unexpected provider data", fmt.Sprintf("got %T", req.ProviderData))
		return
	}
	r.client = api
}

func (r *cacheResource) Create(ctx context.Context, req resource.CreateRequest, resp *resource.CreateResponse) {
	var plan cacheModel
	resp.Diagnostics.Append(req.Plan.Get(ctx, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}

	_, err := r.client.CreateCache(ctx, plan.Application.ValueString(), client.CreateCacheInput{
		Name:              plan.Name.ValueString(),
		SizeMb:            int64Pointer(plan.SizeMb),
		EvictionPolicy:    stringPointer(plan.EvictionPolicy),
		SleepAfterSeconds: int64Pointer(plan.SleepAfterSeconds),
		External:          boolPointer(plan.External),
		URL:               stringPointer(plan.URL),
		Provider:          stringPointer(plan.ExternalProvider),
	})
	if err != nil {
		resp.Diagnostics.AddError("Could not create cache", err.Error())
		return
	}

	stored, err := r.client.FindCache(ctx, plan.Application.ValueString(), plan.Name.ValueString())
	if err != nil || stored == nil {
		resp.Diagnostics.AddError("Could not read the cache after creation", errorOrNil(err, "cache not found"))
		return
	}

	diags := applyCache(stored, &plan)
	resp.Diagnostics.Append(diags...)
	if resp.Diagnostics.HasError() {
		return
	}
	resp.Diagnostics.Append(resp.State.Set(ctx, &plan)...)
}

func (r *cacheResource) Read(ctx context.Context, req resource.ReadRequest, resp *resource.ReadResponse) {
	var state cacheModel
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}

	cache, err := r.client.FindCache(ctx, state.Application.ValueString(), state.Name.ValueString())
	if err != nil {
		resp.Diagnostics.AddError("Could not read cache", err.Error())
		return
	}
	if cache == nil {
		resp.State.RemoveResource(ctx)
		return
	}

	resp.Diagnostics.Append(applyCache(cache, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}
	resp.Diagnostics.Append(resp.State.Set(ctx, &state)...)
}

func (r *cacheResource) Update(ctx context.Context, req resource.UpdateRequest, resp *resource.UpdateResponse) {
	var plan cacheModel
	resp.Diagnostics.Append(req.Plan.Get(ctx, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}

	patch := map[string]any{}
	if !plan.SizeMb.IsNull() && !plan.SizeMb.IsUnknown() {
		patch["size_mb"] = plan.SizeMb.ValueInt64()
	}
	if !plan.EvictionPolicy.IsNull() && !plan.EvictionPolicy.IsUnknown() {
		patch["eviction_policy"] = plan.EvictionPolicy.ValueString()
	}
	if !plan.SleepAfterSeconds.IsNull() && !plan.SleepAfterSeconds.IsUnknown() {
		patch["sleep_after_seconds"] = plan.SleepAfterSeconds.ValueInt64()
	}

	if err := r.client.UpdateCache(ctx, plan.Name.ValueString(), patch); err != nil {
		resp.Diagnostics.AddError("Could not update cache", err.Error())
		return
	}

	cache, err := r.client.FindCache(ctx, plan.Application.ValueString(), plan.Name.ValueString())
	if err != nil || cache == nil {
		resp.Diagnostics.AddError("Could not read the cache after update", errorOrNil(err, "cache not found"))
		return
	}

	resp.Diagnostics.Append(applyCache(cache, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}
	resp.Diagnostics.Append(resp.State.Set(ctx, &plan)...)
}

func (r *cacheResource) Delete(ctx context.Context, req resource.DeleteRequest, resp *resource.DeleteResponse) {
	var state cacheModel
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}

	if err := client.IgnoreNotFound(r.client.DeleteCache(ctx, state.Name.ValueString())); err != nil {
		resp.Diagnostics.AddError("Could not delete cache", err.Error())
	}
}

func applyCache(cache *client.Cache, model *cacheModel) diag.Diagnostics {
	spec := cache.Spec
	model.ID = types.StringValue(cache.Name)
	model.Name = types.StringValue(cache.Name)
	model.Application = types.StringValue(spec.Application)
	model.SizeMb = types.Int64Value(spec.SizeMb)
	model.EvictionPolicy = types.StringValue(spec.EvictionPolicy)
	model.External = types.BoolValue(spec.External)
	model.ExternalProvider = stringValue(spec.ExternalProvider)
	model.SleepAfterSeconds = int64Value(spec.SleepAfterSeconds)

	if cache.Status != nil {
		model.Host = stringValue(cache.Status.Host)
		if cache.Status.Port != nil {
			model.Port = types.Int64Value(int64(*cache.Status.Port))
		}
	}

	return nil
}
