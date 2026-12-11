package provider

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"strings"

	"github.com/hashicorp/terraform-plugin-framework/path"
	"github.com/hashicorp/terraform-plugin-framework/resource"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/planmodifier"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/stringplanmodifier"
	"github.com/hashicorp/terraform-plugin-framework/types"

	"github.com/flakolefluk/stratus/packages/terraform-provider/internal/client"
)

var (
	_ resource.Resource                = &environmentResource{}
	_ resource.ResourceWithImportState = &environmentResource{}
)

// NewEnvironmentResource returns the stratus_environment resource.
func NewEnvironmentResource() resource.Resource {
	return &environmentResource{}
}

type environmentResource struct {
	client *client.Client
}

type environmentModel struct {
	ID          types.String `tfsdk:"id"`
	Application types.String `tfsdk:"application"`
	Name        types.String `tfsdk:"name"`
	Slug        types.String `tfsdk:"slug"`
	Branch      types.String `tfsdk:"branch"`
	Host        types.String `tfsdk:"host"`
	Image       types.String `tfsdk:"image"`
}

func (r *environmentResource) Metadata(_ context.Context, _ resource.MetadataRequest, resp *resource.MetadataResponse) {
	resp.TypeName = "stratus_environment"
}

func (r *environmentResource) Schema(_ context.Context, _ resource.SchemaRequest, resp *resource.SchemaResponse) {
	resp.Schema = schema.Schema{
		Description: "An environment inside a Stratus application.",
		Attributes: map[string]schema.Attribute{
			"id": schema.StringAttribute{
				Description: "Environment slug.",
				Computed:    true,
				PlanModifiers: []planmodifier.String{
					stringplanmodifier.UseStateForUnknown(),
				},
			},
			"application": schema.StringAttribute{
				Description: "Slug of the application that owns the environment.",
				Required:    true,
				PlanModifiers: []planmodifier.String{
					stringplanmodifier.RequiresReplace(),
				},
			},
			"name": schema.StringAttribute{
				Description: "Human-readable environment name.",
				Required:    true,
			},
			"slug": schema.StringAttribute{
				Description: "Globally unique environment slug (the CR name).",
				Required:    true,
				PlanModifiers: []planmodifier.String{
					stringplanmodifier.RequiresReplace(),
				},
			},
			"branch": schema.StringAttribute{
				Description: "Branch this environment deploys.",
				Required:    true,
			},
			"host": schema.StringAttribute{
				Description: "Public host; the control plane derives one when omitted.",
				Optional:    true,
				Computed:    true,
			},
			"image": schema.StringAttribute{
				Description: "Image to run; a deploy usually sets it.",
				Optional:    true,
				Computed:    true,
			},
		},
	}
}

func (r *environmentResource) Configure(_ context.Context, req resource.ConfigureRequest, resp *resource.ConfigureResponse) {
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

func (r *environmentResource) Create(ctx context.Context, req resource.CreateRequest, resp *resource.CreateResponse) {
	var plan environmentModel
	resp.Diagnostics.Append(req.Plan.Get(ctx, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}

	environment, err := r.client.CreateEnvironment(ctx, plan.Application.ValueString(), client.CreateEnvironmentInput{
		Name:   plan.Name.ValueString(),
		Slug:   plan.Slug.ValueString(),
		Branch: plan.Branch.ValueString(),
		Host:   stringPointer(plan.Host),
		Image:  stringPointer(plan.Image),
	})
	if err != nil {
		resp.Diagnostics.AddError("Could not create environment", err.Error())
		return
	}

	applyEnvironment(environment, &plan)
	resp.Diagnostics.Append(resp.State.Set(ctx, &plan)...)
}

func (r *environmentResource) Read(ctx context.Context, req resource.ReadRequest, resp *resource.ReadResponse) {
	var state environmentModel
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}

	environment, err := r.client.FindEnvironment(ctx, state.Application.ValueString(), state.Slug.ValueString())
	if err != nil {
		resp.Diagnostics.AddError("Could not read environment", err.Error())
		return
	}
	if environment == nil {
		resp.State.RemoveResource(ctx)
		return
	}

	applyEnvironment(environment, &state)
	resp.Diagnostics.Append(resp.State.Set(ctx, &state)...)
}

func (r *environmentResource) Update(ctx context.Context, req resource.UpdateRequest, resp *resource.UpdateResponse) {
	var plan environmentModel
	resp.Diagnostics.Append(req.Plan.Get(ctx, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}

	patch := map[string]any{"branch": plan.Branch.ValueString()}
	if !plan.Host.IsNull() && !plan.Host.IsUnknown() {
		patch["host"] = plan.Host.ValueString()
	}
	if !plan.Image.IsNull() && !plan.Image.IsUnknown() {
		patch["image"] = plan.Image.ValueString()
	}

	if err := r.client.UpdateEnvironment(ctx, plan.Slug.ValueString(), patch); err != nil {
		resp.Diagnostics.AddError("Could not update environment", err.Error())
		return
	}

	environment, err := r.client.FindEnvironment(ctx, plan.Application.ValueString(), plan.Slug.ValueString())
	if err != nil || environment == nil {
		resp.Diagnostics.AddError("Could not read the environment after update", errorOrNil(err, "environment not found"))
		return
	}

	applyEnvironment(environment, &plan)
	resp.Diagnostics.Append(resp.State.Set(ctx, &plan)...)
}

func (r *environmentResource) Delete(ctx context.Context, req resource.DeleteRequest, resp *resource.DeleteResponse) {
	var state environmentModel
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}

	if err := r.client.DeleteEnvironment(ctx, state.Slug.ValueString()); err != nil {
		var apiErr *client.APIError
		if errors.As(err, &apiErr) && apiErr.NotFound() {
			return
		}
		resp.Diagnostics.AddError("Could not delete environment", err.Error())
	}
}

// ImportState accepts `<application>/<environment>` because the environment
// list is scoped to its application.
func (r *environmentResource) ImportState(ctx context.Context, req resource.ImportStateRequest, resp *resource.ImportStateResponse) {
	parts := strings.SplitN(req.ID, "/", 2)
	if len(parts) != 2 || parts[0] == "" || parts[1] == "" {
		resp.Diagnostics.AddError(
			"Invalid import id",
			"Use `<application-slug>/<environment-slug>`, for example `siren/staging`.",
		)
		return
	}

	resp.Diagnostics.Append(resp.State.SetAttribute(ctx, path.Root("application"), parts[0])...)
	resp.Diagnostics.Append(resp.State.SetAttribute(ctx, path.Root("id"), parts[1])...)
	resp.Diagnostics.Append(resp.State.SetAttribute(ctx, path.Root("slug"), parts[1])...)
}

func applyEnvironment(environment *client.Environment, model *environmentModel) {
	model.ID = types.StringValue(environment.Slug)
	model.Name = types.StringValue(environment.Name)
	model.Slug = types.StringValue(environment.Slug)
	model.Branch = types.StringValue(environment.Branch)

	var settings client.EnvironmentSettings
	if environment.Settings != "" {
		_ = json.Unmarshal([]byte(environment.Settings), &settings)
	}
	if settings.Host != "" {
		model.Host = types.StringValue(settings.Host)
	} else if model.Host.IsNull() || model.Host.IsUnknown() {
		model.Host = types.StringNull()
	}
	model.Image = stringValue(settings.Image)
}
