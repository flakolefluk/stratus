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
	_ resource.Resource                = &clusterResource{}
	_ resource.ResourceWithImportState = &clusterResource{}
)

// NewClusterResource returns the stratus_cluster resource.
func NewClusterResource() resource.Resource {
	return &clusterResource{}
}

type clusterResource struct {
	client *client.Client
}

type clusterModel struct {
	ID            types.String `tfsdk:"id"`
	Name          types.String `tfsdk:"name"`
	APIURL        types.String `tfsdk:"api_url"`
	Namespace     types.String `tfsdk:"namespace"`
	GatewayURL    types.String `tfsdk:"gateway_url"`
	EdgeNamespace types.String `tfsdk:"edge_namespace"`
	Kubeconfig    types.String `tfsdk:"kubeconfig"`
}

func (r *clusterResource) Metadata(_ context.Context, _ resource.MetadataRequest, resp *resource.MetadataResponse) {
	resp.TypeName = "stratus_cluster"
}

func (r *clusterResource) Schema(_ context.Context, _ resource.SchemaRequest, resp *resource.SchemaResponse) {
	replace := []planmodifier.String{stringplanmodifier.RequiresReplace()}
	resp.Schema = schema.Schema{
		Description: "A registered Stratus data-plane cluster.",
		Attributes: map[string]schema.Attribute{
			"id": schema.StringAttribute{
				Description: "Cluster name.",
				Computed:    true,
				PlanModifiers: []planmodifier.String{
					stringplanmodifier.UseStateForUnknown(),
				},
			},
			"name": schema.StringAttribute{
				Description:   "Short cluster slug used by deploys.",
				Required:      true,
				PlanModifiers: replace,
			},
			"api_url": schema.StringAttribute{
				Description:   "Informational Kubernetes API URL.",
				Required:      true,
				PlanModifiers: replace,
			},
			"namespace": schema.StringAttribute{
				Description:   "Namespace the control plane creates resources in.",
				Optional:      true,
				Computed:      true,
				PlanModifiers: replace,
			},
			"gateway_url": schema.StringAttribute{
				Description:   "Public edge gateway URL for this cluster.",
				Optional:      true,
				PlanModifiers: replace,
			},
			"edge_namespace": schema.StringAttribute{
				Description:   "Namespace the edge gateway runs in.",
				Optional:      true,
				Computed:      true,
				PlanModifiers: replace,
			},
			"kubeconfig": schema.StringAttribute{
				Description: "Kubeconfig YAML; sealed at rest and never returned.",
				Required:    true,
				Sensitive:   true,
			},
		},
	}
}

func (r *clusterResource) Configure(_ context.Context, req resource.ConfigureRequest, resp *resource.ConfigureResponse) {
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

func (r *clusterResource) Create(ctx context.Context, req resource.CreateRequest, resp *resource.CreateResponse) {
	var plan clusterModel
	resp.Diagnostics.Append(req.Plan.Get(ctx, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}

	cluster, err := r.client.CreateCluster(ctx, client.CreateClusterInput{
		Name:          plan.Name.ValueString(),
		APIURL:        plan.APIURL.ValueString(),
		Namespace:     stringPointer(plan.Namespace),
		GatewayURL:    stringPointer(plan.GatewayURL),
		EdgeNamespace: stringPointer(plan.EdgeNamespace),
		Kubeconfig:    plan.Kubeconfig.ValueString(),
	})
	if err != nil {
		resp.Diagnostics.AddError("Could not create cluster", err.Error())
		return
	}

	applyCluster(cluster, &plan)
	resp.Diagnostics.Append(resp.State.Set(ctx, &plan)...)
}

func (r *clusterResource) Read(ctx context.Context, req resource.ReadRequest, resp *resource.ReadResponse) {
	var state clusterModel
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}

	cluster, err := r.client.FindCluster(ctx, state.Name.ValueString())
	if err != nil {
		resp.Diagnostics.AddError("Could not read cluster", err.Error())
		return
	}
	if cluster == nil {
		resp.State.RemoveResource(ctx)
		return
	}
	applyCluster(cluster, &state)
	resp.Diagnostics.Append(resp.State.Set(ctx, &state)...)
}

func (r *clusterResource) Update(ctx context.Context, req resource.UpdateRequest, resp *resource.UpdateResponse) {
	var plan clusterModel
	resp.Diagnostics.Append(req.Plan.Get(ctx, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}
	cluster, err := r.client.FindCluster(ctx, plan.Name.ValueString())
	if err != nil || cluster == nil {
		resp.Diagnostics.AddError("Could not read cluster after update", errorOrNil(err, "cluster not found"))
		return
	}
	applyCluster(cluster, &plan)
	resp.Diagnostics.Append(resp.State.Set(ctx, &plan)...)
}

func (r *clusterResource) Delete(ctx context.Context, req resource.DeleteRequest, resp *resource.DeleteResponse) {
	var state clusterModel
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}
	if err := r.client.DeleteCluster(ctx, state.Name.ValueString()); err != nil {
		var apiErr *client.APIError
		if errors.As(err, &apiErr) && apiErr.NotFound() {
			return
		}
		resp.Diagnostics.AddError("Could not delete cluster", err.Error())
	}
}

func (r *clusterResource) ImportState(ctx context.Context, req resource.ImportStateRequest, resp *resource.ImportStateResponse) {
	resp.Diagnostics.Append(resp.State.SetAttribute(ctx, path.Root("id"), req.ID)...)
	resp.Diagnostics.Append(resp.State.SetAttribute(ctx, path.Root("name"), req.ID)...)
}

func applyCluster(cluster *client.Cluster, model *clusterModel) {
	model.ID = types.StringValue(cluster.Name)
	model.Name = types.StringValue(cluster.Name)
	model.APIURL = types.StringValue(cluster.APIURL)
	model.Namespace = types.StringValue(cluster.Namespace)
	model.GatewayURL = stringValue(cluster.GatewayURL)
	model.EdgeNamespace = types.StringValue(cluster.EdgeNamespace)
}
