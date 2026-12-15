package provider

import (
	"context"
	"errors"
	"fmt"
	"strings"

	"github.com/hashicorp/terraform-plugin-framework/diag"
	"github.com/hashicorp/terraform-plugin-framework/resource"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/booldefault"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/planmodifier"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/stringdefault"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/stringplanmodifier"
	"github.com/hashicorp/terraform-plugin-framework/types"

	"github.com/flakolefluk/stratus/packages/terraform-provider/internal/client"
)

var _ resource.Resource = &tokenResource{}

// NewTokenResource returns the stratus_token resource.
func NewTokenResource() resource.Resource {
	return &tokenResource{}
}

type tokenResource struct {
	client *client.Client
}

type tokenModel struct {
	ID                types.String `tfsdk:"id"`
	Name              types.String `tfsdk:"name"`
	Scopes            types.List   `tfsdk:"scopes"`
	Actor             types.String `tfsdk:"actor"`
	BudgetRequests    types.Int64  `tfsdk:"budget_requests"`
	RequireApproval   types.Bool   `tfsdk:"require_approval"`
	Organization      types.String `tfsdk:"organization"`
	Application       types.String `tfsdk:"application"`
	Environment       types.String `tfsdk:"environment"`
	AllowedClients    types.String `tfsdk:"allowed_clients"`
	AllowedIPs        types.String `tfsdk:"allowed_ips"`
	RateLimitOverride types.Int64  `tfsdk:"rate_limit_override"`
	Token             types.String `tfsdk:"token"`
	ExpiresAt         types.String `tfsdk:"expires_at"`
	CreatedAt         types.String `tfsdk:"created_at"`
}

func (r *tokenResource) Metadata(_ context.Context, _ resource.MetadataRequest, resp *resource.MetadataResponse) {
	resp.TypeName = "stratus_token"
}

func (r *tokenResource) Schema(_ context.Context, _ resource.SchemaRequest, resp *resource.SchemaResponse) {
	resp.Schema = schema.Schema{
		Description: "An API token with scoped permissions and policy limits.",
		Attributes: map[string]schema.Attribute{
			"id": schema.StringAttribute{
				Description: "Numeric token id.",
				Computed:    true,
				PlanModifiers: []planmodifier.String{
					stringplanmodifier.UseStateForUnknown(),
				},
			},
			"name": schema.StringAttribute{
				Description: "Token name.",
				Required:    true,
			},
			"scopes": schema.ListAttribute{
				Description: "Capability scopes: read, deploy, manage, admin, or legacy write.",
				ElementType: types.StringType,
				Optional:    true,
				Computed:    true,
			},
			"actor": schema.StringAttribute{
				Description: "`human` or `agent`; agent tokens must confirm destructive requests.",
				Optional:    true,
				Computed:    true,
				Default:     stringdefault.StaticString("human"),
				PlanModifiers: []planmodifier.String{
					stringplanmodifier.RequiresReplace(),
				},
			},
			"budget_requests": schema.Int64Attribute{
				Description: "Lifetime request budget; unset means unlimited.",
				Optional:    true,
			},
			"require_approval": schema.BoolAttribute{
				Description: "Destructive actions need an approved request instead of confirm.",
				Optional:    true,
				Computed:    true,
				Default:     booldefault.StaticBool(false),
			},
			"organization": schema.StringAttribute{
				Description: "Restrict the token to one organization slug.",
				Optional:    true,
				PlanModifiers: []planmodifier.String{
					stringplanmodifier.RequiresReplace(),
				},
			},
			"application": schema.StringAttribute{
				Description: "Restrict the token to one application slug.",
				Optional:    true,
				PlanModifiers: []planmodifier.String{
					stringplanmodifier.RequiresReplace(),
				},
			},
			"environment": schema.StringAttribute{
				Description: "Restrict the token to one environment slug.",
				Optional:    true,
				PlanModifiers: []planmodifier.String{
					stringplanmodifier.RequiresReplace(),
				},
			},
			"allowed_clients": schema.StringAttribute{
				Description: "Comma-separated client patterns allowed to use the token.",
				Optional:    true,
			},
			"allowed_ips": schema.StringAttribute{
				Description: "Comma-separated IP addresses/CIDRs allowed to use the token.",
				Optional:    true,
			},
			"rate_limit_override": schema.Int64Attribute{
				Description: "Per-token requests per minute; unset uses the platform default.",
				Optional:    true,
			},
			"token": schema.StringAttribute{
				Description: "Plaintext token. Returned only at creation and kept in state.",
				Computed:    true,
				Sensitive:   true,
			},
			"expires_at": schema.StringAttribute{
				Description: "Expiry timestamp reported by the control plane.",
				Computed:    true,
			},
			"created_at": schema.StringAttribute{
				Description: "Creation timestamp.",
				Computed:    true,
			},
		},
	}
}

func (r *tokenResource) Configure(_ context.Context, req resource.ConfigureRequest, resp *resource.ConfigureResponse) {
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

func (r *tokenResource) Create(ctx context.Context, req resource.CreateRequest, resp *resource.CreateResponse) {
	var plan tokenModel
	resp.Diagnostics.Append(req.Plan.Get(ctx, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}

	scopes, diags := stringList(ctx, plan.Scopes)
	resp.Diagnostics.Append(diags...)
	if resp.Diagnostics.HasError() {
		return
	}

	input := client.CreateTokenInput{
		Name:              plan.Name.ValueString(),
		Scopes:            scopes,
		Actor:             stringPointer(plan.Actor),
		BudgetRequests:    int64Pointer(plan.BudgetRequests),
		RequireApproval:   boolPointer(plan.RequireApproval),
		Organization:      stringPointer(plan.Organization),
		Application:       stringPointer(plan.Application),
		Environment:       stringPointer(plan.Environment),
		AllowedClients:    stringPointer(plan.AllowedClients),
		AllowedIPs:        stringPointer(plan.AllowedIPs),
		RateLimitOverride: int64Pointer(plan.RateLimitOverride),
	}

	created, err := r.client.CreateToken(ctx, input)
	if err != nil {
		resp.Diagnostics.AddError("Could not create token", err.Error())
		return
	}

	resp.Diagnostics.Append(applyToken(ctx, &created.Token, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}
	plan.ID = types.StringValue(fmt.Sprintf("%d", created.ID))
	plan.Token = types.StringValue(created.Plaintext)
	plan.ExpiresAt = stringValue(created.ExpiresAt)
	resp.Diagnostics.Append(resp.State.Set(ctx, &plan)...)
}

func (r *tokenResource) Read(ctx context.Context, req resource.ReadRequest, resp *resource.ReadResponse) {
	var state tokenModel
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}

	id, ok := parseTokenID(state.ID.ValueString())
	if !ok {
		resp.State.RemoveResource(ctx)
		return
	}
	token, err := r.client.FindToken(ctx, id)
	if err != nil {
		resp.Diagnostics.AddError("Could not read token", err.Error())
		return
	}
	if token == nil {
		resp.State.RemoveResource(ctx)
		return
	}

	resp.Diagnostics.Append(applyToken(ctx, token, &state)...)
	resp.Diagnostics.Append(resp.State.Set(ctx, &state)...)
}

func (r *tokenResource) Update(ctx context.Context, req resource.UpdateRequest, resp *resource.UpdateResponse) {
	var plan tokenModel
	var state tokenModel
	resp.Diagnostics.Append(req.Plan.Get(ctx, &plan)...)
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}

	id, ok := parseTokenID(state.ID.ValueString())
	if !ok {
		resp.Diagnostics.AddError("Invalid token id", state.ID.ValueString())
		return
	}

	patch := map[string]any{"name": plan.Name.ValueString()}
	if !plan.Scopes.IsUnknown() {
		scopes, diags := stringList(ctx, plan.Scopes)
		resp.Diagnostics.Append(diags...)
		if resp.Diagnostics.HasError() {
			return
		}
		patch["scopes"] = scopes
	}
	if !plan.BudgetRequests.IsUnknown() {
		patch["budget_requests"] = nullableInt64(plan.BudgetRequests)
	}
	if !plan.RequireApproval.IsUnknown() {
		patch["require_approval"] = plan.RequireApproval.ValueBool()
	}
	if !plan.AllowedClients.IsUnknown() {
		patch["allowed_clients"] = nullableString(plan.AllowedClients)
	}
	if !plan.AllowedIPs.IsUnknown() {
		patch["allowed_ips"] = nullableString(plan.AllowedIPs)
	}
	if !plan.RateLimitOverride.IsUnknown() {
		patch["rate_limit_override"] = nullableInt64(plan.RateLimitOverride)
	}

	if err := r.client.UpdateToken(ctx, id, patch); err != nil {
		resp.Diagnostics.AddError("Could not update token", err.Error())
		return
	}

	token, err := r.client.FindToken(ctx, id)
	if err != nil || token == nil {
		resp.Diagnostics.AddError("Could not read token after update", errorOrNil(err, "token not found"))
		return
	}
	resp.Diagnostics.Append(applyToken(ctx, token, &plan)...)
	plan.Token = state.Token
	resp.Diagnostics.Append(resp.State.Set(ctx, &plan)...)
}

func (r *tokenResource) Delete(ctx context.Context, req resource.DeleteRequest, resp *resource.DeleteResponse) {
	var state tokenModel
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}

	id, ok := parseTokenID(state.ID.ValueString())
	if !ok {
		return
	}
	if err := r.client.DeleteToken(ctx, id); err != nil {
		var apiErr *client.APIError
		if errors.As(err, &apiErr) && apiErr.NotFound() {
			return
		}
		resp.Diagnostics.AddError("Could not delete token", err.Error())
	}
}

func parseTokenID(value string) (int64, bool) {
	var id int64
	_, err := fmt.Sscan(value, &id)
	return id, err == nil
}

func applyToken(ctx context.Context, token *client.Token, model *tokenModel) diag.Diagnostics {
	var diagnostics diag.Diagnostics
	model.ID = types.StringValue(fmt.Sprintf("%d", token.ID))
	model.Name = types.StringValue(token.Name)
	parts := []string{}
	for _, scope := range strings.Split(token.Scopes, ",") {
		if scope = strings.TrimSpace(scope); scope != "" {
			parts = append(parts, scope)
		}
	}
	scopes, diags := types.ListValueFrom(ctx, types.StringType, parts)
	diagnostics.Append(diags...)
	model.Scopes = scopes
	model.Actor = types.StringValue(token.Actor)
	model.BudgetRequests = int64Value(token.BudgetRequests)
	model.RequireApproval = types.BoolValue(token.RequireApproval)
	model.Organization = stringValue(token.Organization)
	model.Application = stringValue(token.Application)
	model.Environment = stringValue(token.Environment)
	model.AllowedClients = stringValue(token.AllowedClients)
	model.AllowedIPs = stringValue(token.AllowedIPs)
	model.RateLimitOverride = int64Value(token.RateLimitOverride)
	model.CreatedAt = types.StringValue(token.CreatedAt)
	model.ExpiresAt = stringValue(token.ExpiresAt)
	return diagnostics
}
