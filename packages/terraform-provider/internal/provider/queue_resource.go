package provider

import (
	"context"
	"fmt"

	"github.com/hashicorp/terraform-plugin-framework/diag"
	"github.com/hashicorp/terraform-plugin-framework/resource"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/booldefault"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/int64default"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/planmodifier"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/stringdefault"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/stringplanmodifier"
	"github.com/hashicorp/terraform-plugin-framework/types"

	"github.com/flakolefluk/stratus/packages/terraform-provider/internal/client"
)

var (
	_ resource.Resource                = &queueResource{}
	_ resource.ResourceWithImportState = &queueResource{}
)

// NewQueueResource returns the stratus_queue resource.
func NewQueueResource() resource.Resource {
	return &queueResource{}
}

type queueResource struct {
	client *client.Client
}

type queueModel struct {
	ID          types.String `tfsdk:"id"`
	Application types.String `tfsdk:"application"`
	Name        types.String `tfsdk:"name"`
	Environment types.String `tfsdk:"environment"`
	QueueName   types.String `tfsdk:"queue_name"`
	MaxWorkers  types.Int64  `tfsdk:"max_workers"`
	MinWorkers  types.Int64  `tfsdk:"min_workers"`
	AlertDepth  types.Int64  `tfsdk:"alert_depth"`
	Fifo        types.Bool   `tfsdk:"fifo"`
	KeepAwake   types.Bool   `tfsdk:"keep_awake"`
	Command     types.List   `tfsdk:"command"`
}

func (r *queueResource) ImportState(ctx context.Context, req resource.ImportStateRequest, resp *resource.ImportStateResponse) {
	setImportState(ctx, req, resp)
}

func (r *queueResource) Metadata(_ context.Context, _ resource.MetadataRequest, resp *resource.MetadataResponse) {
	resp.TypeName = "stratus_queue"
}

func (r *queueResource) Schema(_ context.Context, _ resource.SchemaRequest, resp *resource.SchemaResponse) {
	replace := []planmodifier.String{stringplanmodifier.RequiresReplace()}
	resp.Schema = schema.Schema{
		Description: "A worker queue attached to a Stratus environment.",
		Attributes: map[string]schema.Attribute{
			"id": schema.StringAttribute{
				Description: "Queue attachment name.",
				Computed:    true,
				PlanModifiers: []planmodifier.String{
					stringplanmodifier.UseStateForUnknown(),
				},
			},
			"application": schema.StringAttribute{
				Description:   "Application slug that owns the queue.",
				Required:      true,
				PlanModifiers: replace,
			},
			"name": schema.StringAttribute{
				Description:   "Attachment name (also the CR name).",
				Required:      true,
				PlanModifiers: replace,
			},
			"environment": schema.StringAttribute{
				Description:   "Environment slug whose image runs the workers.",
				Required:      true,
				PlanModifiers: replace,
			},
			"queue_name": schema.StringAttribute{
				Description: "Queue the workers consume (default `default`).",
				Optional:    true,
				Computed:    true,
				Default:     stringdefault.StaticString("default"),
			},
			"max_workers": schema.Int64Attribute{
				Description: "Upper bound for autoscaling workers.",
				Optional:    true,
				Computed:    true,
				Default:     int64default.StaticInt64(1),
			},
			"min_workers": schema.Int64Attribute{
				Description: "Workers kept running when the queue is idle.",
				Optional:    true,
				Computed:    true,
				Default:     int64default.StaticInt64(1),
			},
			"alert_depth": schema.Int64Attribute{
				Description: "Alert when backlog depth reaches this value (0 disables).",
				Optional:    true,
			},
			"fifo": schema.BoolAttribute{
				Description: "FIFO queue.",
				Optional:    true,
				Computed:    true,
				Default:     booldefault.StaticBool(false),
			},
			"keep_awake": schema.BoolAttribute{
				Description: "Keep a worker running so the environment wakes for jobs.",
				Optional:    true,
				Computed:    true,
				Default:     booldefault.StaticBool(true),
			},
			"command": schema.ListAttribute{
				Description: "Worker command; the runtime default applies when omitted.",
				ElementType: types.StringType,
				Optional:    true,
			},
		},
	}
}

func (r *queueResource) Configure(_ context.Context, req resource.ConfigureRequest, resp *resource.ConfigureResponse) {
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

func (r *queueResource) Create(ctx context.Context, req resource.CreateRequest, resp *resource.CreateResponse) {
	var plan queueModel
	resp.Diagnostics.Append(req.Plan.Get(ctx, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}

	command, diags := stringList(ctx, plan.Command)
	resp.Diagnostics.Append(diags...)
	if resp.Diagnostics.HasError() {
		return
	}

	_, err := r.client.CreateQueue(ctx, plan.Application.ValueString(), client.CreateQueueInput{
		Name:        plan.Name.ValueString(),
		Environment: plan.Environment.ValueString(),
		QueueName:   stringPointer(plan.QueueName),
		MaxWorkers:  int64Pointer(plan.MaxWorkers),
		MinWorkers:  int64Pointer(plan.MinWorkers),
		AlertDepth:  int64Pointer(plan.AlertDepth),
		Fifo:        boolPointer(plan.Fifo),
		KeepAwake:   boolPointer(plan.KeepAwake),
		Command:     command,
	})
	if err != nil {
		resp.Diagnostics.AddError("Could not create queue", err.Error())
		return
	}

	stored, err := r.client.FindQueue(ctx, plan.Application.ValueString(), plan.Name.ValueString())
	if err != nil || stored == nil {
		resp.Diagnostics.AddError("Could not read the queue after creation", errorOrNil(err, "queue not found"))
		return
	}

	resp.Diagnostics.Append(applyQueue(ctx, stored, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}
	resp.Diagnostics.Append(resp.State.Set(ctx, &plan)...)
}

func (r *queueResource) Read(ctx context.Context, req resource.ReadRequest, resp *resource.ReadResponse) {
	var state queueModel
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}

	queue, err := r.client.FindQueue(ctx, state.Application.ValueString(), state.Name.ValueString())
	if err != nil {
		resp.Diagnostics.AddError("Could not read queue", err.Error())
		return
	}
	if queue == nil {
		resp.State.RemoveResource(ctx)
		return
	}

	resp.Diagnostics.Append(applyQueue(ctx, queue, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}
	resp.Diagnostics.Append(resp.State.Set(ctx, &state)...)
}

func (r *queueResource) Update(ctx context.Context, req resource.UpdateRequest, resp *resource.UpdateResponse) {
	var plan queueModel
	resp.Diagnostics.Append(req.Plan.Get(ctx, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}

	command, diags := stringList(ctx, plan.Command)
	resp.Diagnostics.Append(diags...)
	if resp.Diagnostics.HasError() {
		return
	}

	patch := map[string]any{
		"queue_name":  plan.QueueName.ValueString(),
		"max_workers": plan.MaxWorkers.ValueInt64(),
		"min_workers": plan.MinWorkers.ValueInt64(),
		"fifo":        plan.Fifo.ValueBool(),
		"keep_awake":  plan.KeepAwake.ValueBool(),
		"command":     command,
	}
	if plan.AlertDepth.IsNull() || plan.AlertDepth.IsUnknown() {
		patch["alert_depth"] = 0
	} else {
		patch["alert_depth"] = plan.AlertDepth.ValueInt64()
	}

	if err := r.client.UpdateQueue(ctx, plan.Name.ValueString(), patch); err != nil {
		resp.Diagnostics.AddError("Could not update queue", err.Error())
		return
	}

	queue, err := r.client.FindQueue(ctx, plan.Application.ValueString(), plan.Name.ValueString())
	if err != nil || queue == nil {
		resp.Diagnostics.AddError("Could not read the queue after update", errorOrNil(err, "queue not found"))
		return
	}

	resp.Diagnostics.Append(applyQueue(ctx, queue, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}
	resp.Diagnostics.Append(resp.State.Set(ctx, &plan)...)
}

func (r *queueResource) Delete(ctx context.Context, req resource.DeleteRequest, resp *resource.DeleteResponse) {
	var state queueModel
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}

	if err := client.IgnoreNotFound(r.client.DeleteQueue(ctx, state.Name.ValueString())); err != nil {
		resp.Diagnostics.AddError("Could not delete queue", err.Error())
	}
}

func applyQueue(ctx context.Context, queue *client.Queue, model *queueModel) diag.Diagnostics {
	var diags diag.Diagnostics
	spec := queue.Spec

	model.ID = types.StringValue(queue.Name)
	model.Name = types.StringValue(queue.Name)
	model.Application = types.StringValue(spec.Application)
	model.Environment = types.StringValue(spec.Environment)
	model.QueueName = types.StringValue(spec.Name)
	model.MaxWorkers = types.Int64Value(spec.MaxWorkers)
	model.MinWorkers = types.Int64Value(spec.MinWorkers)
	model.Fifo = types.BoolValue(spec.Fifo)
	model.KeepAwake = types.BoolValue(spec.KeepAwake)
	model.AlertDepth = int64Value(spec.AlertDepth)

	if len(spec.Command) == 0 && model.Command.IsNull() {
		model.Command = types.ListNull(types.StringType)
	} else {
		command, commandDiags := types.ListValueFrom(ctx, types.StringType, spec.Command)
		diags.Append(commandDiags...)
		model.Command = command
	}

	return diags
}
