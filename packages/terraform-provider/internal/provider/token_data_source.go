package provider

import (
	"context"
	"fmt"
	"strings"

	"github.com/hashicorp/terraform-plugin-framework/datasource"
	"github.com/hashicorp/terraform-plugin-framework/datasource/schema"
	"github.com/hashicorp/terraform-plugin-framework/types"

	"github.com/flakolefluk/stratus/packages/terraform-provider/internal/client"
)

var _ datasource.DataSource = &tokenDataSource{}

// NewTokenDataSource returns the stratus_token data source.
func NewTokenDataSource() datasource.DataSource {
	return &tokenDataSource{}
}

type tokenDataSource struct {
	client *client.Client
}

type tokenDataSourceModel struct {
	ID                types.String `tfsdk:"id"`
	Name              types.String `tfsdk:"name"`
	Scopes            types.List   `tfsdk:"scopes"`
	Actor             types.String `tfsdk:"actor"`
	BudgetRequests    types.Int64  `tfsdk:"budget_requests"`
	BudgetUsed        types.Int64  `tfsdk:"budget_used"`
	BudgetRemaining   types.Int64  `tfsdk:"budget_remaining"`
	RequireApproval   types.Bool   `tfsdk:"require_approval"`
	Organization      types.String `tfsdk:"organization"`
	Application       types.String `tfsdk:"application"`
	Environment       types.String `tfsdk:"environment"`
	AllowedClients    types.String `tfsdk:"allowed_clients"`
	AllowedIPs        types.String `tfsdk:"allowed_ips"`
	RateLimitOverride types.Int64  `tfsdk:"rate_limit_override"`
	ExpiresAt         types.String `tfsdk:"expires_at"`
	LastUsedClient    types.String `tfsdk:"last_used_client"`
	CreatedAt         types.String `tfsdk:"created_at"`
}

func (d *tokenDataSource) Metadata(_ context.Context, _ datasource.MetadataRequest, resp *datasource.MetadataResponse) {
	resp.TypeName = "stratus_token"
}

func (d *tokenDataSource) Schema(_ context.Context, _ datasource.SchemaRequest, resp *datasource.SchemaResponse) {
	resp.Schema = schema.Schema{
		Description: "Look up an API token summary by name.",
		Attributes: map[string]schema.Attribute{
			"id":                  schema.StringAttribute{Computed: true},
			"name":                schema.StringAttribute{Required: true},
			"scopes":              schema.ListAttribute{ElementType: types.StringType, Computed: true},
			"actor":               schema.StringAttribute{Computed: true},
			"budget_requests":     schema.Int64Attribute{Computed: true},
			"budget_used":         schema.Int64Attribute{Computed: true},
			"budget_remaining":    schema.Int64Attribute{Computed: true},
			"require_approval":    schema.BoolAttribute{Computed: true},
			"organization":        schema.StringAttribute{Computed: true},
			"application":         schema.StringAttribute{Computed: true},
			"environment":         schema.StringAttribute{Computed: true},
			"allowed_clients":     schema.StringAttribute{Computed: true},
			"allowed_ips":         schema.StringAttribute{Computed: true},
			"rate_limit_override": schema.Int64Attribute{Computed: true},
			"expires_at":          schema.StringAttribute{Computed: true},
			"last_used_client":    schema.StringAttribute{Computed: true},
			"created_at":          schema.StringAttribute{Computed: true},
		},
	}
}

func (d *tokenDataSource) Configure(_ context.Context, req datasource.ConfigureRequest, resp *datasource.ConfigureResponse) {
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

func (d *tokenDataSource) Read(ctx context.Context, req datasource.ReadRequest, resp *datasource.ReadResponse) {
	var config tokenDataSourceModel
	resp.Diagnostics.Append(req.Config.Get(ctx, &config)...)
	if resp.Diagnostics.HasError() {
		return
	}
	token, err := d.client.FindTokenByName(ctx, config.Name.ValueString())
	if err != nil {
		resp.Diagnostics.AddError("Could not read token", err.Error())
		return
	}
	if token == nil {
		resp.Diagnostics.AddError("Token not found", fmt.Sprintf("no token named %q", config.Name.ValueString()))
		return
	}
	config.ID = types.StringValue(fmt.Sprintf("%d", token.ID))
	config.Name = types.StringValue(token.Name)
	parts := []string{}
	for _, scope := range strings.Split(token.Scopes, ",") {
		if scope = strings.TrimSpace(scope); scope != "" {
			parts = append(parts, scope)
		}
	}
	scopes, diags := types.ListValueFrom(ctx, types.StringType, parts)
	resp.Diagnostics.Append(diags...)
	config.Scopes = scopes
	config.Actor = types.StringValue(token.Actor)
	config.BudgetRequests = int64Value(token.BudgetRequests)
	config.RequireApproval = types.BoolValue(token.RequireApproval)
	config.Organization = stringValue(token.Organization)
	config.Application = stringValue(token.Application)
	config.Environment = stringValue(token.Environment)
	config.AllowedClients = stringValue(token.AllowedClients)
	config.AllowedIPs = stringValue(token.AllowedIPs)
	config.RateLimitOverride = int64Value(token.RateLimitOverride)
	config.ExpiresAt = stringValue(token.ExpiresAt)
	config.LastUsedClient = stringValue(token.LastUsedClient)
	config.CreatedAt = types.StringValue(token.CreatedAt)
	resp.Diagnostics.Append(resp.State.Set(ctx, &config)...)
}
