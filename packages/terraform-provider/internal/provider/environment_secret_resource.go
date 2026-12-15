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

var _ resource.Resource = &environmentSecretResource{}

// NewEnvironmentSecretResource returns the stratus_environment_secret resource.
func NewEnvironmentSecretResource() resource.Resource {
	return &environmentSecretResource{}
}

type environmentSecretResource struct {
	client *client.Client
}

type environmentSecretModel struct {
	ID          types.String `tfsdk:"id"`
	Environment types.String `tfsdk:"environment"`
	Key         types.String `tfsdk:"key"`
	Value       types.String `tfsdk:"value"`
}

func (r *environmentSecretResource) Metadata(_ context.Context, _ resource.MetadataRequest, resp *resource.MetadataResponse) {
	resp.TypeName = "stratus_environment_secret"
}

func (r *environmentSecretResource) Schema(_ context.Context, _ resource.SchemaRequest, resp *resource.SchemaResponse) {
	replace := []planmodifier.String{stringplanmodifier.RequiresReplace()}
	resp.Schema = schema.Schema{
		Description: "A secret on a Stratus environment (write-only value).",
		Attributes: map[string]schema.Attribute{
			"id": schema.StringAttribute{
				Description: "Secret key.",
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
				Description:   "Secret key.",
				Required:      true,
				PlanModifiers: replace,
			},
			"value": schema.StringAttribute{
				Description: "Secret value (write-only; never returned by the API).",
				Required:    true,
				Sensitive:   true,
			},
		},
	}
}

func (r *environmentSecretResource) Configure(_ context.Context, req resource.ConfigureRequest, resp *resource.ConfigureResponse) {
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

func (r *environmentSecretResource) Create(ctx context.Context, req resource.CreateRequest, resp *resource.CreateResponse) {
	var plan environmentSecretModel
	resp.Diagnostics.Append(req.Plan.Get(ctx, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}

	if err := r.client.SetEnvironmentSecrets(ctx, plan.Environment.ValueString(), map[string]string{
		plan.Key.ValueString(): plan.Value.ValueString(),
	}); err != nil {
		resp.Diagnostics.AddError("Could not create environment secret", err.Error())
		return
	}

	plan.ID = types.StringValue(plan.Key.ValueString())
	resp.Diagnostics.Append(resp.State.Set(ctx, &plan)...)
}

func (r *environmentSecretResource) Read(ctx context.Context, req resource.ReadRequest, resp *resource.ReadResponse) {
	var state environmentSecretModel
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}

	keys, err := r.client.ListEnvironmentSecretKeys(ctx, state.Environment.ValueString())
	if err != nil {
		resp.Diagnostics.AddError("Could not read environment secret", err.Error())
		return
	}
	found := false
	for _, key := range keys {
		if key == state.Key.ValueString() {
			found = true
			break
		}
	}
	if !found {
		resp.State.RemoveResource(ctx)
		return
	}
	state.ID = types.StringValue(state.Key.ValueString())
	resp.Diagnostics.Append(resp.State.Set(ctx, &state)...)
}

func (r *environmentSecretResource) Update(ctx context.Context, req resource.UpdateRequest, resp *resource.UpdateResponse) {
	var plan environmentSecretModel
	resp.Diagnostics.Append(req.Plan.Get(ctx, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}

	if err := r.client.SetEnvironmentSecrets(ctx, plan.Environment.ValueString(), map[string]string{
		plan.Key.ValueString(): plan.Value.ValueString(),
	}); err != nil {
		resp.Diagnostics.AddError("Could not update environment secret", err.Error())
		return
	}

	plan.ID = types.StringValue(plan.Key.ValueString())
	resp.Diagnostics.Append(resp.State.Set(ctx, &plan)...)
}

func (r *environmentSecretResource) Delete(ctx context.Context, req resource.DeleteRequest, resp *resource.DeleteResponse) {
	var state environmentSecretModel
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}

	if err := r.client.DeleteEnvironmentSecret(ctx, state.Environment.ValueString(), state.Key.ValueString()); err != nil {
		var apiErr *client.APIError
		if errors.As(err, &apiErr) && apiErr.NotFound() {
			return
		}
		resp.Diagnostics.AddError("Could not delete environment secret", err.Error())
	}
}
