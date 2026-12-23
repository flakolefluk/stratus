package provider

import (
	"context"
	"fmt"

	"github.com/hashicorp/terraform-plugin-framework/diag"
	"github.com/hashicorp/terraform-plugin-framework/path"
	"github.com/hashicorp/terraform-plugin-framework/resource"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/booldefault"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/boolplanmodifier"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/int64default"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/planmodifier"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/stringdefault"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/stringplanmodifier"
	"github.com/hashicorp/terraform-plugin-framework/types"

	"github.com/flakolefluk/stratus/packages/terraform-provider/internal/client"
)

var (
	_ resource.Resource                = &databaseResource{}
	_ resource.ResourceWithImportState = &databaseResource{}
)

// NewDatabaseResource returns the stratus_database resource.
func NewDatabaseResource() resource.Resource {
	return &databaseResource{}
}

type databaseResource struct {
	client *client.Client
}

type databaseModel struct {
	ID                types.String `tfsdk:"id"`
	Application       types.String `tfsdk:"application"`
	Name              types.String `tfsdk:"name"`
	Engine            types.String `tfsdk:"engine"`
	Version           types.String `tfsdk:"version"`
	StorageGb         types.Int64  `tfsdk:"storage_gb"`
	Extensions        types.List   `tfsdk:"extensions"`
	Retention         types.Int64  `tfsdk:"retention"`
	BackupSchedule    types.String `tfsdk:"backup_schedule"`
	SleepAfterSeconds types.Int64  `tfsdk:"sleep_after_seconds"`
	PoolSize          types.Int64  `tfsdk:"pool_size"`
	ReadReplicas      types.Int64  `tfsdk:"read_replicas"`
	External          types.Bool   `tfsdk:"external"`
	ExternalProvider  types.String `tfsdk:"external_provider"`
	URL               types.String `tfsdk:"url"`
	Host              types.String `tfsdk:"host"`
	Port              types.Int64  `tfsdk:"port"`
}

func (r *databaseResource) ImportState(ctx context.Context, req resource.ImportStateRequest, resp *resource.ImportStateResponse) {
	setImportState(ctx, req, resp)
}

func (r *databaseResource) Metadata(_ context.Context, _ resource.MetadataRequest, resp *resource.MetadataResponse) {
	resp.TypeName = "stratus_database"
}

func (r *databaseResource) Schema(_ context.Context, _ resource.SchemaRequest, resp *resource.SchemaResponse) {
	replace := []planmodifier.String{stringplanmodifier.RequiresReplace()}
	resp.Schema = schema.Schema{
		Description: "A managed Postgres/MySQL database or an attached external one.",
		Attributes: map[string]schema.Attribute{
			"id": schema.StringAttribute{
				Description: "Database name.",
				Computed:    true,
				PlanModifiers: []planmodifier.String{
					stringplanmodifier.UseStateForUnknown(),
				},
			},
			"application": schema.StringAttribute{
				Description:   "Application slug that owns the database.",
				Required:      true,
				PlanModifiers: replace,
			},
			"name": schema.StringAttribute{
				Description:   "Database name (also the CR name).",
				Required:      true,
				PlanModifiers: replace,
			},
			"engine": schema.StringAttribute{
				Description:   "`postgres` (default) or `mysql`.",
				Optional:      true,
				Computed:      true,
				Default:       stringdefault.StaticString("postgres"),
				PlanModifiers: replace,
			},
			"version": schema.StringAttribute{
				Description:   "Server version, or `external` for an attached database.",
				Optional:      true,
				Computed:      true,
				PlanModifiers: replace,
			},
			"storage_gb": schema.Int64Attribute{
				Description: "Volume size in GiB.",
				Optional:    true,
				Computed:    true,
				Default:     int64default.StaticInt64(1),
			},
			"extensions": schema.ListAttribute{
				Description: "Postgres extensions to install.",
				ElementType: types.StringType,
				Optional:    true,
			},
			"retention": schema.Int64Attribute{
				Description: "Backups retained for this database.",
				Optional:    true,
			},
			"backup_schedule": schema.StringAttribute{
				Description: "Cron schedule for automatic backups, e.g. `0 2 * * *`.",
				Optional:    true,
			},
			"sleep_after_seconds": schema.Int64Attribute{
				Description: "Scale to zero after this many idle seconds.",
				Optional:    true,
			},
			"pool_size": schema.Int64Attribute{
				Description: "Enable a PgBouncer sidecar with this server-pool size.",
				Optional:    true,
			},
			"read_replicas": schema.Int64Attribute{
				Description: "Streaming read replicas (0-5).",
				Optional:    true,
			},
			"external": schema.BoolAttribute{
				Description: "Attach an existing database instead of provisioning one.",
				Optional:    true,
				Computed:    true,
				Default:     booldefault.StaticBool(false),
				PlanModifiers: []planmodifier.Bool{
					boolplanmodifier.RequiresReplace(),
				},
			},
			"external_provider": schema.StringAttribute{
				Description:   "External database provider preset (`generic`, `aws-rds`, `aws-aurora`, `neon`, or `planetscale`).",
				Optional:      true,
				Computed:      true,
				PlanModifiers: replace,
			},
			"url": schema.StringAttribute{
				Description:   "Connection URL for an external database (`postgres://` or `mysql://`). Write-only.",
				Optional:      true,
				Sensitive:     true,
				PlanModifiers: replace,
			},
			"host": schema.StringAttribute{
				Description: "Connection host from the database status.",
				Computed:    true,
				PlanModifiers: []planmodifier.String{
					stringplanmodifier.UseStateForUnknown(),
				},
			},
			"port": schema.Int64Attribute{
				Description: "Connection port from the database status.",
				Computed:    true,
			},
		},
	}
}

func (r *databaseResource) Configure(_ context.Context, req resource.ConfigureRequest, resp *resource.ConfigureResponse) {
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

func (r *databaseResource) Create(ctx context.Context, req resource.CreateRequest, resp *resource.CreateResponse) {
	var plan databaseModel
	resp.Diagnostics.Append(req.Plan.Get(ctx, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}

	if plan.External.ValueBool() && !plan.BackupSchedule.IsNull() {
		resp.Diagnostics.AddAttributeError(
			path.Root("backup_schedule"),
			"Backups need a managed database",
			"External databases are not backed up by Stratus; remove backup_schedule or drop external = true.",
		)
		return
	}

	extensions, diags := stringList(ctx, plan.Extensions)
	resp.Diagnostics.Append(diags...)
	if resp.Diagnostics.HasError() {
		return
	}

	input := client.CreateDatabaseInput{
		Name:              plan.Name.ValueString(),
		Engine:            stringPointer(plan.Engine),
		Version:           stringPointer(plan.Version),
		StorageGb:         int64Pointer(plan.StorageGb),
		Extensions:        extensions,
		Retention:         int64Pointer(plan.Retention),
		BackupSchedule:    stringPointer(plan.BackupSchedule),
		SleepAfterSeconds: int64Pointer(plan.SleepAfterSeconds),
		PoolSize:          int64Pointer(plan.PoolSize),
		ReadReplicas:      int64Pointer(plan.ReadReplicas),
		External:          boolPointer(plan.External),
		URL:               stringPointer(plan.URL),
		Provider:          stringPointer(plan.ExternalProvider),
	}

	database, err := r.client.CreateDatabase(ctx, plan.Application.ValueString(), input)
	if err != nil {
		resp.Diagnostics.AddError("Could not create database", err.Error())
		return
	}

	// The create response may omit status; read the list for a complete record.
	stored, err := r.client.FindDatabase(ctx, plan.Application.ValueString(), plan.Name.ValueString())
	if err != nil || stored == nil {
		resp.Diagnostics.AddError("Could not read the database after creation", errorOrNil(err, "database not found"))
		return
	}
	_ = database

	diags = applyDatabase(ctx, stored, &plan)
	resp.Diagnostics.Append(diags...)
	if resp.Diagnostics.HasError() {
		return
	}
	resp.Diagnostics.Append(resp.State.Set(ctx, &plan)...)
}

func (r *databaseResource) Read(ctx context.Context, req resource.ReadRequest, resp *resource.ReadResponse) {
	var state databaseModel
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}

	database, err := r.client.FindDatabase(ctx, state.Application.ValueString(), state.Name.ValueString())
	if err != nil {
		resp.Diagnostics.AddError("Could not read database", err.Error())
		return
	}
	if database == nil {
		resp.State.RemoveResource(ctx)
		return
	}

	resp.Diagnostics.Append(applyDatabase(ctx, database, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}
	resp.Diagnostics.Append(resp.State.Set(ctx, &state)...)
}

func (r *databaseResource) Update(ctx context.Context, req resource.UpdateRequest, resp *resource.UpdateResponse) {
	var plan databaseModel
	resp.Diagnostics.Append(req.Plan.Get(ctx, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}

	extensions, diags := stringList(ctx, plan.Extensions)
	resp.Diagnostics.Append(diags...)
	if resp.Diagnostics.HasError() {
		return
	}

	patch := map[string]any{
		"storage_gb":          plan.StorageGb.ValueInt64(),
		"extensions":          extensions,
		"retention":           nullableInt64(plan.Retention),
		"backup_schedule":     nullableString(plan.BackupSchedule),
		"sleep_after_seconds": nullableInt64(plan.SleepAfterSeconds),
		"pool_size":           nullableInt64(plan.PoolSize),
		"read_replicas":       nullableInt64(plan.ReadReplicas),
	}

	if err := r.client.UpdateDatabase(ctx, plan.Name.ValueString(), patch); err != nil {
		resp.Diagnostics.AddError("Could not update database", err.Error())
		return
	}

	database, err := r.client.FindDatabase(ctx, plan.Application.ValueString(), plan.Name.ValueString())
	if err != nil || database == nil {
		resp.Diagnostics.AddError("Could not read the database after update", errorOrNil(err, "database not found"))
		return
	}

	resp.Diagnostics.Append(applyDatabase(ctx, database, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}
	resp.Diagnostics.Append(resp.State.Set(ctx, &plan)...)
}

func (r *databaseResource) Delete(ctx context.Context, req resource.DeleteRequest, resp *resource.DeleteResponse) {
	var state databaseModel
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}

	if err := client.IgnoreNotFound(r.client.DeleteDatabase(ctx, state.Name.ValueString())); err != nil {
		resp.Diagnostics.AddError("Could not delete database", err.Error())
	}
}

func applyDatabase(ctx context.Context, database *client.Database, model *databaseModel) diag.Diagnostics {
	var diags diag.Diagnostics
	spec := database.Spec

	model.ID = types.StringValue(database.Name)
	model.Name = types.StringValue(database.Name)
	model.Application = types.StringValue(spec.Application)
	model.Engine = types.StringValue(spec.Engine)
	model.Version = types.StringValue(spec.Version)
	model.StorageGb = types.Int64Value(spec.StorageGb)
	model.External = types.BoolValue(spec.External)
	model.ExternalProvider = stringValue(spec.ExternalProvider)
	model.Retention = int64Value(spec.Retention)
	model.BackupSchedule = stringValue(spec.BackupSchedule)
	model.SleepAfterSeconds = int64Value(spec.SleepAfterSeconds)
	model.PoolSize = int64Value(spec.PoolSize)
	model.ReadReplicas = int64Value(spec.ReadReplicas)

	if len(spec.Extensions) == 0 && model.Extensions.IsNull() {
		model.Extensions = types.ListNull(types.StringType)
	} else {
		extensions, extensionDiags := types.ListValueFrom(ctx, types.StringType, spec.Extensions)
		diags.Append(extensionDiags...)
		model.Extensions = extensions
	}

	if database.Status != nil {
		model.Host = stringValue(database.Status.Host)
		if database.Status.Port != nil {
			model.Port = types.Int64Value(int64(*database.Status.Port))
		}
	}

	return diags
}
