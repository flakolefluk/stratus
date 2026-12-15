package provider

import (
	"context"
	"errors"
	"fmt"
	"strings"

	"github.com/hashicorp/terraform-plugin-framework/resource"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/planmodifier"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/stringplanmodifier"
	"github.com/hashicorp/terraform-plugin-framework/types"

	"github.com/flakolefluk/stratus/packages/terraform-provider/internal/client"
)

var _ resource.Resource = &reverbResource{}

// NewReverbResource returns the stratus_reverb resource.
func NewReverbResource() resource.Resource {
	return &reverbResource{}
}

type reverbResource struct {
	client *client.Client
}

type reverbModel struct {
	ID             types.String `tfsdk:"id"`
	Environment    types.String `tfsdk:"environment"`
	Host           types.String `tfsdk:"host"`
	Replicas       types.Int64  `tfsdk:"replicas"`
	AllowedOrigins types.String `tfsdk:"allowed_origins"`
	Enabled        types.Bool   `tfsdk:"enabled"`
	ReadyReplicas  types.Int64  `tfsdk:"ready_replicas"`
	URL            types.String `tfsdk:"url"`
	Image          types.String `tfsdk:"image"`
}

func (r *reverbResource) Metadata(_ context.Context, _ resource.MetadataRequest, resp *resource.MetadataResponse) {
	resp.TypeName = "stratus_reverb"
}

func (r *reverbResource) Schema(_ context.Context, _ resource.SchemaRequest, resp *resource.SchemaResponse) {
	resp.Schema = schema.Schema{
		Description: "Managed Reverb WebSockets for a Stratus environment.",
		Attributes: map[string]schema.Attribute{
			"id": schema.StringAttribute{
				Description: "Environment slug.",
				Computed:    true,
				PlanModifiers: []planmodifier.String{
					stringplanmodifier.UseStateForUnknown(),
				},
			},
			"environment": schema.StringAttribute{
				Description:   "Environment slug.",
				Required:      true,
				PlanModifiers: []planmodifier.String{stringplanmodifier.RequiresReplace()},
			},
			"host": schema.StringAttribute{
				Description: "Public WebSocket host; the control plane derives one when omitted.",
				Optional:    true,
				Computed:    true,
			},
			"replicas": schema.Int64Attribute{
				Description: "Reverb replica count (1-10).",
				Optional:    true,
			},
			"allowed_origins": schema.StringAttribute{
				Description: "Comma-separated origin hosts allowed to connect (the control plane normalizes URL origins to their host).",
				Optional:    true,
			},
			"enabled":        schema.BoolAttribute{Computed: true},
			"ready_replicas": schema.Int64Attribute{Computed: true},
			"url":            schema.StringAttribute{Computed: true},
			"image":          schema.StringAttribute{Computed: true},
		},
	}
}

func (r *reverbResource) Configure(_ context.Context, req resource.ConfigureRequest, resp *resource.ConfigureResponse) {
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

func (r *reverbResource) Create(ctx context.Context, req resource.CreateRequest, resp *resource.CreateResponse) {
	var plan reverbModel
	resp.Diagnostics.Append(req.Plan.Get(ctx, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}
	status, err := r.client.AttachReverb(ctx, plan.Environment.ValueString(), reverbInput(plan))
	if err != nil {
		resp.Diagnostics.AddError("Could not attach Reverb", err.Error())
		return
	}
	applyReverb(status, &plan)
	resp.Diagnostics.Append(resp.State.Set(ctx, &plan)...)
}

func (r *reverbResource) Read(ctx context.Context, req resource.ReadRequest, resp *resource.ReadResponse) {
	var state reverbModel
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}
	status, err := r.client.GetReverb(ctx, state.Environment.ValueString())
	if err != nil {
		resp.Diagnostics.AddError("Could not read Reverb", err.Error())
		return
	}
	if !status.Enabled {
		resp.State.RemoveResource(ctx)
		return
	}
	applyReverb(status, &state)
	resp.Diagnostics.Append(resp.State.Set(ctx, &state)...)
}

func (r *reverbResource) Update(ctx context.Context, req resource.UpdateRequest, resp *resource.UpdateResponse) {
	var plan reverbModel
	resp.Diagnostics.Append(req.Plan.Get(ctx, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}
	status, err := r.client.AttachReverb(ctx, plan.Environment.ValueString(), reverbInput(plan))
	if err != nil {
		resp.Diagnostics.AddError("Could not update Reverb", err.Error())
		return
	}
	applyReverb(status, &plan)
	resp.Diagnostics.Append(resp.State.Set(ctx, &plan)...)
}

func (r *reverbResource) Delete(ctx context.Context, req resource.DeleteRequest, resp *resource.DeleteResponse) {
	var state reverbModel
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}
	if err := r.client.DetachReverb(ctx, state.Environment.ValueString()); err != nil {
		var apiErr *client.APIError
		if errors.As(err, &apiErr) && apiErr.NotFound() {
			return
		}
		resp.Diagnostics.AddError("Could not detach Reverb", err.Error())
	}
}

func reverbInput(plan reverbModel) client.AttachReverbInput {
	var origins *string
	if !plan.AllowedOrigins.IsNull() && !plan.AllowedOrigins.IsUnknown() {
		origins = stringPointer(plan.AllowedOrigins)
	}
	return client.AttachReverbInput{
		Host:           stringPointer(plan.Host),
		Replicas:       int64Pointer(plan.Replicas),
		AllowedOrigins: origins,
	}
}

func applyReverb(status *client.ReverbStatus, model *reverbModel) {
	model.ID = types.StringValue(model.Environment.ValueString())
	model.Enabled = types.BoolValue(status.Enabled)
	model.ReadyReplicas = int64Value(status.ReadyReplicas)
	model.URL = stringValue(status.URL)
	model.Image = stringValue(status.Image)
	if len(status.Hosts) > 0 {
		model.Host = types.StringValue(status.Hosts[0])
	}
	if status.Replicas != nil {
		model.Replicas = types.Int64Value(*status.Replicas)
	}
	if len(status.AllowedOrigins) > 0 {
		model.AllowedOrigins = types.StringValue(strings.Join(status.AllowedOrigins, ","))
	}
}
