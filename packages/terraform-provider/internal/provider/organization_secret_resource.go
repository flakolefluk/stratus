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
	_ resource.Resource                = &organizationSecretResource{}
	_ resource.ResourceWithImportState = &organizationSecretResource{}
)

// NewOrganizationSecretResource returns the stratus_organization_secret resource.
func NewOrganizationSecretResource() resource.Resource {
	return &organizationSecretResource{}
}

type organizationSecretResource struct {
	client *client.Client
}

type organizationSecretModel struct {
	ID           types.String `tfsdk:"id"`
	Organization types.String `tfsdk:"organization"`
	Key          types.String `tfsdk:"key"`
	Value        types.String `tfsdk:"value"`
}

func (r *organizationSecretResource) Metadata(_ context.Context, _ resource.MetadataRequest, resp *resource.MetadataResponse) {
	resp.TypeName = "stratus_organization_secret"
}

func (r *organizationSecretResource) Schema(_ context.Context, _ resource.SchemaRequest, resp *resource.SchemaResponse) {
	replace := []planmodifier.String{stringplanmodifier.RequiresReplace()}
	resp.Schema = schema.Schema{
		Description: "A secret shared with every environment in a Stratus organization.",
		Attributes: map[string]schema.Attribute{
			"id": schema.StringAttribute{
				Description: "Secret key.",
				Computed:    true,
				PlanModifiers: []planmodifier.String{
					stringplanmodifier.UseStateForUnknown(),
				},
			},
			"organization": schema.StringAttribute{
				Description:   "Organization slug.",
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

func (r *organizationSecretResource) Configure(_ context.Context, req resource.ConfigureRequest, resp *resource.ConfigureResponse) {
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

func (r *organizationSecretResource) Create(ctx context.Context, req resource.CreateRequest, resp *resource.CreateResponse) {
	var plan organizationSecretModel
	resp.Diagnostics.Append(req.Plan.Get(ctx, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}
	if err := r.client.SetOrganizationSecrets(ctx, plan.Organization.ValueString(), map[string]string{
		plan.Key.ValueString(): plan.Value.ValueString(),
	}); err != nil {
		resp.Diagnostics.AddError("Could not create organization secret", err.Error())
		return
	}
	plan.ID = types.StringValue(plan.Key.ValueString())
	resp.Diagnostics.Append(resp.State.Set(ctx, &plan)...)
}

func (r *organizationSecretResource) Read(ctx context.Context, req resource.ReadRequest, resp *resource.ReadResponse) {
	var state organizationSecretModel
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}
	keys, err := r.client.ListOrganizationSecretKeys(ctx, state.Organization.ValueString())
	if err != nil {
		resp.Diagnostics.AddError("Could not read organization secret", err.Error())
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

func (r *organizationSecretResource) Update(ctx context.Context, req resource.UpdateRequest, resp *resource.UpdateResponse) {
	var plan organizationSecretModel
	resp.Diagnostics.Append(req.Plan.Get(ctx, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}
	if err := r.client.SetOrganizationSecrets(ctx, plan.Organization.ValueString(), map[string]string{
		plan.Key.ValueString(): plan.Value.ValueString(),
	}); err != nil {
		resp.Diagnostics.AddError("Could not update organization secret", err.Error())
		return
	}
	plan.ID = types.StringValue(plan.Key.ValueString())
	resp.Diagnostics.Append(resp.State.Set(ctx, &plan)...)
}

func (r *organizationSecretResource) Delete(ctx context.Context, req resource.DeleteRequest, resp *resource.DeleteResponse) {
	var state organizationSecretModel
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}
	if err := r.client.DeleteOrganizationSecret(ctx, state.Organization.ValueString(), state.Key.ValueString()); err != nil {
		var apiErr *client.APIError
		if errors.As(err, &apiErr) && apiErr.NotFound() {
			return
		}
		resp.Diagnostics.AddError("Could not delete organization secret", err.Error())
	}
}

func (r *organizationSecretResource) ImportState(ctx context.Context, req resource.ImportStateRequest, resp *resource.ImportStateResponse) {
	organization, key, ok := ImportID(req.ID)
	if !ok {
		resp.Diagnostics.AddError(
			"Invalid import id",
			"Use `<organization-slug>/<secret-key>`, for example `team/SHARED_TOKEN`.",
		)
		return
	}
	resp.Diagnostics.Append(resp.State.SetAttribute(ctx, path.Root("organization"), organization)...)
	resp.Diagnostics.Append(resp.State.SetAttribute(ctx, path.Root("id"), key)...)
	resp.Diagnostics.Append(resp.State.SetAttribute(ctx, path.Root("key"), key)...)
}
