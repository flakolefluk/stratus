package provider

import (
	"context"
	"fmt"

	"github.com/hashicorp/terraform-plugin-framework/datasource"
	"github.com/hashicorp/terraform-plugin-framework/datasource/schema"
	"github.com/hashicorp/terraform-plugin-framework/types"

	"github.com/flakolefluk/stratus/packages/terraform-provider/internal/client"
)

var _ datasource.DataSource = &queueDataSource{}

// NewQueueDataSource returns the stratus_queue data source.
func NewQueueDataSource() datasource.DataSource {
	return &queueDataSource{}
}

type queueDataSource struct {
	client *client.Client
}

type queueDataSourceModel struct {
	ID             types.String `tfsdk:"id"`
	Application    types.String `tfsdk:"application"`
	Name           types.String `tfsdk:"name"`
	Environment    types.String `tfsdk:"environment"`
	QueueName      types.String `tfsdk:"queue_name"`
	MaxWorkers     types.Int64  `tfsdk:"max_workers"`
	MinWorkers     types.Int64  `tfsdk:"min_workers"`
	Fifo           types.Bool   `tfsdk:"fifo"`
	KeepAwake      types.Bool   `tfsdk:"keep_awake"`
	Command        types.List   `tfsdk:"command"`
	AlertDepth     types.Int64  `tfsdk:"alert_depth"`
	DesiredWorkers types.Int64  `tfsdk:"desired_workers"`
	Ready          types.Bool   `tfsdk:"ready"`
}

func (d *queueDataSource) Metadata(_ context.Context, _ datasource.MetadataRequest, resp *datasource.MetadataResponse) {
	resp.TypeName = "stratus_queue"
}

func (d *queueDataSource) Schema(_ context.Context, _ datasource.SchemaRequest, resp *datasource.SchemaResponse) {
	resp.Schema = schema.Schema{
		Description: "Look up a managed queue.",
		Attributes: map[string]schema.Attribute{
			"id":              schema.StringAttribute{Computed: true},
			"application":     schema.StringAttribute{Required: true},
			"name":            schema.StringAttribute{Required: true},
			"environment":     schema.StringAttribute{Computed: true},
			"queue_name":      schema.StringAttribute{Computed: true},
			"max_workers":     schema.Int64Attribute{Computed: true},
			"min_workers":     schema.Int64Attribute{Computed: true},
			"fifo":            schema.BoolAttribute{Computed: true},
			"keep_awake":      schema.BoolAttribute{Computed: true},
			"command":         schema.ListAttribute{ElementType: types.StringType, Computed: true},
			"alert_depth":     schema.Int64Attribute{Computed: true},
			"desired_workers": schema.Int64Attribute{Computed: true},
			"ready":           schema.BoolAttribute{Computed: true},
		},
	}
}

func (d *queueDataSource) Configure(_ context.Context, req datasource.ConfigureRequest, resp *datasource.ConfigureResponse) {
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

func (d *queueDataSource) Read(ctx context.Context, req datasource.ReadRequest, resp *datasource.ReadResponse) {
	var config queueDataSourceModel
	resp.Diagnostics.Append(req.Config.Get(ctx, &config)...)
	if resp.Diagnostics.HasError() {
		return
	}
	queue, err := d.client.FindQueue(ctx, config.Application.ValueString(), config.Name.ValueString())
	if err != nil {
		resp.Diagnostics.AddError("Could not read queue", err.Error())
		return
	}
	if queue == nil {
		resp.Diagnostics.AddError("Queue not found", fmt.Sprintf("no queue %q on %q", config.Name.ValueString(), config.Application.ValueString()))
		return
	}
	config.ID = types.StringValue(queue.Name)
	config.Name = types.StringValue(queue.Name)
	config.Environment = types.StringValue(queue.Spec.Environment)
	config.QueueName = types.StringValue(queue.Spec.Name)
	config.MaxWorkers = types.Int64Value(queue.Spec.MaxWorkers)
	config.MinWorkers = types.Int64Value(queue.Spec.MinWorkers)
	config.Fifo = types.BoolValue(queue.Spec.Fifo)
	config.KeepAwake = types.BoolValue(queue.Spec.KeepAwake)
	command, diags := types.ListValueFrom(ctx, types.StringType, queue.Spec.Command)
	resp.Diagnostics.Append(diags...)
	config.Command = command
	config.AlertDepth = int64Value(queue.Spec.AlertDepth)
	if queue.Status != nil {
		config.DesiredWorkers = int64Value(queue.Status.DesiredWorkers)
		config.Ready = types.BoolValue(queue.Status.Ready)
	}
	resp.Diagnostics.Append(resp.State.Set(ctx, &config)...)
}
