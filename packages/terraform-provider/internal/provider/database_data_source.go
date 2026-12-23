package provider

import (
	"context"
	"fmt"

	"github.com/hashicorp/terraform-plugin-framework/datasource"
	"github.com/hashicorp/terraform-plugin-framework/datasource/schema"
	"github.com/hashicorp/terraform-plugin-framework/types"

	"github.com/flakolefluk/stratus/packages/terraform-provider/internal/client"
)

var _ datasource.DataSource = &databaseDataSource{}

// NewDatabaseDataSource returns the stratus_database data source.
func NewDatabaseDataSource() datasource.DataSource {
	return &databaseDataSource{}
}

type databaseDataSource struct {
	client *client.Client
}

type databaseDataSourceModel struct {
	ID                types.String `tfsdk:"id"`
	Application       types.String `tfsdk:"application"`
	Name              types.String `tfsdk:"name"`
	Engine            types.String `tfsdk:"engine"`
	Version           types.String `tfsdk:"version"`
	External          types.Bool   `tfsdk:"external"`
	ExternalProvider  types.String `tfsdk:"external_provider"`
	StorageGB         types.Int64  `tfsdk:"storage_gb"`
	Extensions        types.List   `tfsdk:"extensions"`
	Retention         types.Int64  `tfsdk:"retention"`
	BackupSchedule    types.String `tfsdk:"backup_schedule"`
	PoolSize          types.Int64  `tfsdk:"pool_size"`
	SleepAfterSeconds types.Int64  `tfsdk:"sleep_after_seconds"`
	ReadReplicas      types.Int64  `tfsdk:"read_replicas"`
	Host              types.String `tfsdk:"host"`
	Port              types.Int64  `tfsdk:"port"`
	Ready             types.Bool   `tfsdk:"ready"`
}

func (d *databaseDataSource) Metadata(_ context.Context, _ datasource.MetadataRequest, resp *datasource.MetadataResponse) {
	resp.TypeName = "stratus_database"
}

func (d *databaseDataSource) Schema(_ context.Context, _ datasource.SchemaRequest, resp *datasource.SchemaResponse) {
	resp.Schema = schema.Schema{
		Description: "Look up a managed or attached database.",
		Attributes: map[string]schema.Attribute{
			"id":                  schema.StringAttribute{Computed: true},
			"application":         schema.StringAttribute{Required: true},
			"name":                schema.StringAttribute{Required: true},
			"engine":              schema.StringAttribute{Computed: true},
			"version":             schema.StringAttribute{Computed: true},
			"external":            schema.BoolAttribute{Computed: true},
			"external_provider":   schema.StringAttribute{Computed: true},
			"storage_gb":          schema.Int64Attribute{Computed: true},
			"extensions":          schema.ListAttribute{ElementType: types.StringType, Computed: true},
			"retention":           schema.Int64Attribute{Computed: true},
			"backup_schedule":     schema.StringAttribute{Computed: true},
			"pool_size":           schema.Int64Attribute{Computed: true},
			"sleep_after_seconds": schema.Int64Attribute{Computed: true},
			"read_replicas":       schema.Int64Attribute{Computed: true},
			"host":                schema.StringAttribute{Computed: true},
			"port":                schema.Int64Attribute{Computed: true},
			"ready":               schema.BoolAttribute{Computed: true},
		},
	}
}

func (d *databaseDataSource) Configure(_ context.Context, req datasource.ConfigureRequest, resp *datasource.ConfigureResponse) {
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

func (d *databaseDataSource) Read(ctx context.Context, req datasource.ReadRequest, resp *datasource.ReadResponse) {
	var config databaseDataSourceModel
	resp.Diagnostics.Append(req.Config.Get(ctx, &config)...)
	if resp.Diagnostics.HasError() {
		return
	}
	database, err := d.client.FindDatabase(ctx, config.Application.ValueString(), config.Name.ValueString())
	if err != nil {
		resp.Diagnostics.AddError("Could not read database", err.Error())
		return
	}
	if database == nil {
		resp.Diagnostics.AddError("Database not found", fmt.Sprintf("no database %q on %q", config.Name.ValueString(), config.Application.ValueString()))
		return
	}
	config.ID = types.StringValue(database.Name)
	config.Name = types.StringValue(database.Name)
	config.Engine = types.StringValue(database.Spec.Engine)
	config.Version = types.StringValue(database.Spec.Version)
	config.External = types.BoolValue(database.Spec.External)
	config.ExternalProvider = stringValue(database.Spec.ExternalProvider)
	config.StorageGB = types.Int64Value(database.Spec.StorageGb)
	extensions, diags := types.ListValueFrom(ctx, types.StringType, database.Spec.Extensions)
	resp.Diagnostics.Append(diags...)
	config.Extensions = extensions
	config.Retention = int64Value(database.Spec.Retention)
	config.BackupSchedule = stringValue(database.Spec.BackupSchedule)
	config.PoolSize = int64Value(database.Spec.PoolSize)
	config.SleepAfterSeconds = int64Value(database.Spec.SleepAfterSeconds)
	config.ReadReplicas = int64Value(database.Spec.ReadReplicas)
	if database.Status != nil {
		config.Host = stringValue(database.Status.Host)
		if database.Status.Port != nil {
			config.Port = types.Int64Value(int64(*database.Status.Port))
		}
		config.Ready = types.BoolValue(database.Status.Ready)
	}
	resp.Diagnostics.Append(resp.State.Set(ctx, &config)...)
}
