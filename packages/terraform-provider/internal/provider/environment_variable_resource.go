package provider

import (
	"context"
	"errors"
	"fmt"

	"github.com/hashicorp/terraform-plugin-framework/path"
	"github.com/hashicorp/terraform-plugin-framework/resource"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/planmodifier"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/stringplanmodifier"
	"github.com/hashicorp/terraform-plugin-framework/types"

	"github.com/flakolefluk/stratus/packages/terraform-provider/internal/client"
)

var (
	_ resource.Resource                = &environmentVariableResource{}
	_ resource.ResourceWithImportState = &environmentVariableResource{}
)

// NewEnvironmentVariableResource returns the stratus_environment_variable resource.
func NewEnvironmentVariableResource() resource.Resource {
	return &environmentVariableResource{}
}

type environmentVariableResource struct {
	client *client.Client
}

type environmentVariableModel struct {
	ID          types.String `tfsdk:"id"`
	Environment types.String `tfsdk:"environment"`
	Key         types.String `tfsdk:"key"`
	Value       types.String `tfsdk:"value"`
}

func (r *environmentVariableResource) Metadata(_ context.Context, _ resource.MetadataRequest, resp *resource.MetadataResponse) {
	resp.TypeName = "stratus_environment_variable"
}

func (r *environmentVariableResource) Schema(_ context.Context, _ resource.SchemaRequest, resp *resource.SchemaResponse) {
	replace := []planmodifier.String{stringplanmodifier.RequiresReplace()}
	resp.Schema = schema.Schema{
		Description: "A non-secret environment variable on a Stratus environment.",
		Attributes: map[string]schema.Attribute{
			"id": schema.StringAttribute{
				Description: "Variable key.",
				Computed:    true,
				PlanModifiers: []planmodifier.String{
					stringplanmodifier.UseStateForUnknown(),
				},
			},
			"environment": schema.StringAttribute{
				Description:   "Environment slug.",
				Required:      true,
				PlanModifiers: replace,
			},
			"key": schema.StringAttribute{
				Description:   "Variable key.",
				Required:      true,
				PlanModifiers: replace,
			},
			"value": schema.StringAttribute{
				Description: "Variable value.",
				Required:    true,
			},
		},
	}
}

func (r *environmentVariableResource) Configure(_ context.Context, req resource.ConfigureRequest, resp *resource.ConfigureResponse) {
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

func (r *environmentVariableResource) Create(ctx context.Context, req resource.CreateRequest, resp *resource.CreateResponse) {
	var plan environmentVariableModel
	resp.Diagnostics.Append(req.Plan.Get(ctx, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}

	if err := r.client.SetEnvironmentVariables(ctx, plan.Environment.ValueString(), map[string]string{
		plan.Key.ValueString(): plan.Value.ValueString(),
	}); err != nil {
		resp.Diagnostics.AddError("Could not create environment variable", err.Error())
		return
	}

	plan.ID = types.StringValue(plan.Key.ValueString())
	resp.Diagnostics.Append(resp.State.Set(ctx, &plan)...)
}

func (r *environmentVariableResource) Read(ctx context.Context, req resource.ReadRequest, resp *resource.ReadResponse) {
	var state environmentVariableModel
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}

	variables, err := r.client.ListEnvironmentVariables(ctx, state.Environment.ValueString())
	if err != nil {
		resp.Diagnostics.AddError("Could not read environment variable", err.Error())
		return
	}
	value, ok := variables[state.Key.ValueString()]
	if !ok {
		resp.State.RemoveResource(ctx)
		return
	}
	state.ID = types.StringValue(state.Key.ValueString())
	state.Value = types.StringValue(value)
	resp.Diagnostics.Append(resp.State.Set(ctx, &state)...)
}

func (r *environmentVariableResource) Update(ctx context.Context, req resource.UpdateRequest, resp *resource.UpdateResponse) {
	var plan environmentVariableModel
	resp.Diagnostics.Append(req.Plan.Get(ctx, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}

	if err := r.client.SetEnvironmentVariables(ctx, plan.Environment.ValueString(), map[string]string{
		plan.Key.ValueString(): plan.Value.ValueString(),
	}); err != nil {
		resp.Diagnostics.AddError("Could not update environment variable", err.Error())
		return
	}

	plan.ID = types.StringValue(plan.Key.ValueString())
	resp.Diagnostics.Append(resp.State.Set(ctx, &plan)...)
}

func (r *environmentVariableResource) Delete(ctx context.Context, req resource.DeleteRequest, resp *resource.DeleteResponse) {
	var state environmentVariableModel
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}

	if err := r.client.DeleteEnvironmentVariable(ctx, state.Environment.ValueString(), state.Key.ValueString()); err != nil {
		var apiErr *client.APIError
		if errors.As(err, &apiErr) && apiErr.NotFound() {
			return
		}
		resp.Diagnostics.AddError("Could not delete environment variable", err.Error())
	}
}

func (r *environmentVariableResource) ImportState(ctx context.Context, req resource.ImportStateRequest, resp *resource.ImportStateResponse) {
	environment, key, ok := ImportID(req.ID)
	if !ok {
		resp.Diagnostics.AddError(
			"Invalid import id",
			"Use `<environment-slug>/<variable-key>`, for example `production/APP_URL`.",
		)
		return
	}
	resp.Diagnostics.Append(resp.State.SetAttribute(ctx, path.Root("environment"), environment)...)
	resp.Diagnostics.Append(resp.State.SetAttribute(ctx, path.Root("id"), key)...)
	resp.Diagnostics.Append(resp.State.SetAttribute(ctx, path.Root("key"), key)...)
}
