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
	_ resource.Resource                = &domainResource{}
	_ resource.ResourceWithImportState = &domainResource{}
)

// NewDomainResource returns the stratus_domain resource.
func NewDomainResource() resource.Resource {
	return &domainResource{}
}

type domainResource struct {
	client *client.Client
}

type domainModel struct {
	ID          types.String `tfsdk:"id"`
	Environment types.String `tfsdk:"environment"`
	Hostname    types.String `tfsdk:"hostname"`
	Kind        types.String `tfsdk:"kind"`
	Status      types.String `tfsdk:"status"`
}

func (r *domainResource) Metadata(_ context.Context, _ resource.MetadataRequest, resp *resource.MetadataResponse) {
	resp.TypeName = "stratus_domain"
}

func (r *domainResource) Schema(_ context.Context, _ resource.SchemaRequest, resp *resource.SchemaResponse) {
	replace := []planmodifier.String{stringplanmodifier.RequiresReplace()}
	resp.Schema = schema.Schema{
		Description: "A custom hostname attached to a Stratus environment.",
		Attributes: map[string]schema.Attribute{
			"id": schema.StringAttribute{
				Description: "Domain hostname.",
				Computed:    true,
				PlanModifiers: []planmodifier.String{
					stringplanmodifier.UseStateForUnknown(),
				},
			},
			"environment": schema.StringAttribute{
				Description:   "Environment slug that owns the domain.",
				Required:      true,
				PlanModifiers: replace,
			},
			"hostname": schema.StringAttribute{
				Description:   "Custom hostname to attach to the environment.",
				Required:      true,
				PlanModifiers: replace,
			},
			"kind": schema.StringAttribute{
				Description: "Domain kind reported by the control plane.",
				Computed:    true,
			},
			"status": schema.StringAttribute{
				Description: "Verification status reported by the control plane.",
				Computed:    true,
			},
		},
	}
}

func (r *domainResource) Configure(_ context.Context, req resource.ConfigureRequest, resp *resource.ConfigureResponse) {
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

func (r *domainResource) Create(ctx context.Context, req resource.CreateRequest, resp *resource.CreateResponse) {
	var plan domainModel
	resp.Diagnostics.Append(req.Plan.Get(ctx, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}

	domain, err := r.client.CreateDomain(ctx, plan.Environment.ValueString(), plan.Hostname.ValueString())
	if err != nil {
		resp.Diagnostics.AddError("Could not create domain", err.Error())
		return
	}

	applyDomain(domain, &plan)
	resp.Diagnostics.Append(resp.State.Set(ctx, &plan)...)
}

func (r *domainResource) Read(ctx context.Context, req resource.ReadRequest, resp *resource.ReadResponse) {
	var state domainModel
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}

	domain, err := r.client.FindDomain(ctx, state.Environment.ValueString(), state.Hostname.ValueString())
	if err != nil {
		resp.Diagnostics.AddError("Could not read domain", err.Error())
		return
	}
	if domain == nil {
		resp.State.RemoveResource(ctx)
		return
	}

	applyDomain(domain, &state)
	resp.Diagnostics.Append(resp.State.Set(ctx, &state)...)
}

func (r *domainResource) Update(ctx context.Context, req resource.UpdateRequest, resp *resource.UpdateResponse) {
	var plan domainModel
	resp.Diagnostics.Append(req.Plan.Get(ctx, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}

	domain, err := r.client.FindDomain(ctx, plan.Environment.ValueString(), plan.Hostname.ValueString())
	if err != nil || domain == nil {
		resp.Diagnostics.AddError("Could not read domain after update", errorOrNil(err, "domain not found"))
		return
	}

	applyDomain(domain, &plan)
	resp.Diagnostics.Append(resp.State.Set(ctx, &plan)...)
}

func (r *domainResource) Delete(ctx context.Context, req resource.DeleteRequest, resp *resource.DeleteResponse) {
	var state domainModel
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}

	if err := r.client.DeleteDomain(ctx, state.Hostname.ValueString()); err != nil {
		var apiErr *client.APIError
		if errors.As(err, &apiErr) && apiErr.NotFound() {
			return
		}
		resp.Diagnostics.AddError("Could not delete domain", err.Error())
	}
}

// ImportState accepts `<environment>/<hostname>` because domains are listed
// per environment.
func (r *domainResource) ImportState(ctx context.Context, req resource.ImportStateRequest, resp *resource.ImportStateResponse) {
	environment, hostname, ok := ImportID(req.ID)
	if !ok {
		resp.Diagnostics.AddError(
			"Invalid import id",
			"Use `<environment-slug>/<hostname>`, for example `production/app.example.com`.",
		)
		return
	}

	resp.Diagnostics.Append(resp.State.SetAttribute(ctx, path.Root("environment"), environment)...)
	resp.Diagnostics.Append(resp.State.SetAttribute(ctx, path.Root("id"), hostname)...)
	resp.Diagnostics.Append(resp.State.SetAttribute(ctx, path.Root("hostname"), hostname)...)
}

func applyDomain(domain *client.Domain, model *domainModel) {
	model.ID = types.StringValue(domain.Hostname)
	model.Hostname = types.StringValue(domain.Hostname)
	model.Kind = types.StringValue(domain.Kind)
	model.Status = types.StringValue(domain.Status)
}
