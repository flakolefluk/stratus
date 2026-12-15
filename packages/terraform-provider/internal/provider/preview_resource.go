package provider

import (
	"context"
	"errors"
	"fmt"

	"github.com/hashicorp/terraform-plugin-framework/resource"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/planmodifier"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/stringplanmodifier"
	"github.com/hashicorp/terraform-plugin-framework/types"

	"github.com/flakolefluk/stratus/packages/terraform-provider/internal/client"
)

var _ resource.Resource = &previewResource{}

// NewPreviewResource returns the stratus_preview resource.
func NewPreviewResource() resource.Resource {
	return &previewResource{}
}

type previewResource struct {
	client *client.Client
}

type previewModel struct {
	ID             types.String `tfsdk:"id"`
	Application    types.String `tfsdk:"application"`
	PullRequest    types.Int64  `tfsdk:"pull_request"`
	Branch         types.String `tfsdk:"branch"`
	Environment    types.String `tfsdk:"environment"`
	Image          types.String `tfsdk:"image"`
	Host           types.String `tfsdk:"host"`
	DatabaseBranch types.Bool   `tfsdk:"database_branch"`
	Replicas       types.Int64  `tfsdk:"replicas"`
	ScaleToZero    types.Bool   `tfsdk:"scale_to_zero"`
	SleepTimeout   types.Int64  `tfsdk:"sleep_timeout_seconds"`
	Status         types.String `tfsdk:"status"`
}

func (r *previewResource) Metadata(_ context.Context, _ resource.MetadataRequest, resp *resource.MetadataResponse) {
	resp.TypeName = "stratus_preview"
}

func (r *previewResource) Schema(_ context.Context, _ resource.SchemaRequest, resp *resource.SchemaResponse) {
	resp.Schema = schema.Schema{
		Description: "A pull-request preview environment for a Stratus application.",
		Attributes: map[string]schema.Attribute{
			"id": schema.StringAttribute{
				Description: "Numeric preview id.",
				Computed:    true,
				PlanModifiers: []planmodifier.String{
					stringplanmodifier.UseStateForUnknown(),
				},
			},
			"application": schema.StringAttribute{
				Description: "Application slug that owns the preview.",
				Required:    true,
				PlanModifiers: []planmodifier.String{
					stringplanmodifier.RequiresReplace(),
				},
			},
			"pull_request": schema.Int64Attribute{
				Description: "Pull request number.",
				Required:    true,
				PlanModifiers: []planmodifier.Int64{
					int64RequiresReplace(),
				},
			},
			"branch": schema.StringAttribute{
				Description: "Branch deployed for the preview.",
				Required:    true,
			},
			"environment": schema.StringAttribute{
				Description: "Base environment slug.",
				Optional:    true,
				PlanModifiers: []planmodifier.String{
					stringplanmodifier.RequiresReplace(),
				},
			},
			"image": schema.StringAttribute{
				Description: "Image for the preview environment; unset uses the base environment image.",
				Optional:    true,
			},
			"host": schema.StringAttribute{
				Description: "Preview hostname; the control plane derives one when omitted.",
				Optional:    true,
				Computed:    true,
			},
			"database_branch": schema.BoolAttribute{
				Description: "Copy the base environment database into a preview branch.",
				Optional:    true,
				PlanModifiers: []planmodifier.Bool{
					boolRequiresReplace(),
				},
			},
			"replicas": schema.Int64Attribute{
				Description: "Replica count for the preview.",
				Optional:    true,
			},
			"scale_to_zero": schema.BoolAttribute{
				Description: "Allow the preview to scale to zero.",
				Optional:    true,
			},
			"sleep_timeout_seconds": schema.Int64Attribute{
				Description: "Idle seconds before scale-to-zero.",
				Optional:    true,
			},
			"status": schema.StringAttribute{
				Description: "Preview status reported by the control plane.",
				Computed:    true,
			},
		},
	}
}

func (r *previewResource) Configure(_ context.Context, req resource.ConfigureRequest, resp *resource.ConfigureResponse) {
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

func (r *previewResource) Create(ctx context.Context, req resource.CreateRequest, resp *resource.CreateResponse) {
	var plan previewModel
	resp.Diagnostics.Append(req.Plan.Get(ctx, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}

	input := client.CreatePreviewInput{
		PullRequest:    plan.PullRequest.ValueInt64(),
		Branch:         plan.Branch.ValueString(),
		Environment:    stringPointer(plan.Environment),
		Image:          stringPointer(plan.Image),
		Host:           stringPointer(plan.Host),
		DatabaseBranch: boolPointer(plan.DatabaseBranch),
		Replicas:       int64Pointer(plan.Replicas),
		ScaleToZero:    boolPointer(plan.ScaleToZero),
		SleepTimeout:   int64Pointer(plan.SleepTimeout),
	}

	preview, err := r.client.CreatePreview(ctx, plan.Application.ValueString(), input)
	if err != nil {
		resp.Diagnostics.AddError("Could not create preview", err.Error())
		return
	}

	applyPreview(preview, &plan)
	resp.Diagnostics.Append(resp.State.Set(ctx, &plan)...)
}

func (r *previewResource) Read(ctx context.Context, req resource.ReadRequest, resp *resource.ReadResponse) {
	var state previewModel
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}

	id, ok := parseTokenID(state.ID.ValueString())
	if !ok {
		resp.State.RemoveResource(ctx)
		return
	}
	preview, err := r.client.FindPreview(ctx, state.Application.ValueString(), id)
	if err != nil {
		resp.Diagnostics.AddError("Could not read preview", err.Error())
		return
	}
	if preview == nil {
		resp.State.RemoveResource(ctx)
		return
	}

	applyPreview(preview, &state)
	resp.Diagnostics.Append(resp.State.Set(ctx, &state)...)
}

func (r *previewResource) Update(ctx context.Context, req resource.UpdateRequest, resp *resource.UpdateResponse) {
	var plan previewModel
	var state previewModel
	resp.Diagnostics.Append(req.Plan.Get(ctx, &plan)...)
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}

	id, ok := parseTokenID(state.ID.ValueString())
	if !ok {
		resp.Diagnostics.AddError("Invalid preview id", state.ID.ValueString())
		return
	}

	patch := map[string]any{"branch": plan.Branch.ValueString()}
	if !plan.Host.IsUnknown() && !plan.Host.IsNull() {
		patch["host"] = plan.Host.ValueString()
	}
	if !plan.Image.IsUnknown() && !plan.Image.IsNull() {
		patch["image"] = plan.Image.ValueString()
	}
	if !plan.Replicas.IsUnknown() {
		patch["replicas"] = nullableInt64(plan.Replicas)
	}
	if !plan.ScaleToZero.IsUnknown() {
		patch["scale_to_zero"] = plan.ScaleToZero.ValueBool()
	}
	if !plan.SleepTimeout.IsUnknown() {
		patch["sleep_timeout_seconds"] = nullableInt64(plan.SleepTimeout)
	}

	if err := r.client.UpdatePreview(ctx, id, patch); err != nil {
		resp.Diagnostics.AddError("Could not update preview", err.Error())
		return
	}

	preview, err := r.client.FindPreview(ctx, plan.Application.ValueString(), id)
	if err != nil || preview == nil {
		resp.Diagnostics.AddError("Could not read preview after update", errorOrNil(err, "preview not found"))
		return
	}
	applyPreview(preview, &plan)
	resp.Diagnostics.Append(resp.State.Set(ctx, &plan)...)
}

func (r *previewResource) Delete(ctx context.Context, req resource.DeleteRequest, resp *resource.DeleteResponse) {
	var state previewModel
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}

	id, ok := parseTokenID(state.ID.ValueString())
	if !ok {
		return
	}
	if err := r.client.DeletePreview(ctx, id); err != nil {
		var apiErr *client.APIError
		if errors.As(err, &apiErr) && apiErr.NotFound() {
			return
		}
		resp.Diagnostics.AddError("Could not delete preview", err.Error())
	}
}

func applyPreview(preview *client.Preview, model *previewModel) {
	model.ID = types.StringValue(fmt.Sprintf("%d", preview.ID))
	model.PullRequest = types.Int64Value(preview.PullRequest)
	model.Branch = types.StringValue(preview.Branch)
	model.Host = types.StringValue(preview.Host)
	model.Status = types.StringValue(preview.Status)
}
