package provider

import (
	"context"
	"fmt"

	"github.com/hashicorp/terraform-plugin-framework/datasource"
	"github.com/hashicorp/terraform-plugin-framework/datasource/schema"
	"github.com/hashicorp/terraform-plugin-framework/types"

	"github.com/flakolefluk/stratus/packages/terraform-provider/internal/client"
)

var _ datasource.DataSource = &environmentDoctorDataSource{}

// NewEnvironmentDoctorDataSource returns the stratus_environment_doctor data source.
func NewEnvironmentDoctorDataSource() datasource.DataSource {
	return &environmentDoctorDataSource{}
}

type environmentDoctorDataSource struct {
	client *client.Client
}

type environmentDoctorDataSourceModel struct {
	Environment types.String `tfsdk:"environment"`
	Status      types.String `tfsdk:"status"`
	Blockers    types.Int64  `tfsdk:"blockers"`
	Warnings    types.Int64  `tfsdk:"warnings"`
	Info        types.Int64  `tfsdk:"info"`
}

func (d *environmentDoctorDataSource) Metadata(_ context.Context, _ datasource.MetadataRequest, resp *datasource.MetadataResponse) {
	resp.TypeName = "stratus_environment_doctor"
}

func (d *environmentDoctorDataSource) Schema(_ context.Context, _ datasource.SchemaRequest, resp *datasource.SchemaResponse) {
	resp.Schema = schema.Schema{
		Description: "Run the environment configuration doctor.",
		Attributes: map[string]schema.Attribute{
			"environment": schema.StringAttribute{Required: true},
			"status":      schema.StringAttribute{Computed: true},
			"blockers":    schema.Int64Attribute{Computed: true},
			"warnings":    schema.Int64Attribute{Computed: true},
			"info":        schema.Int64Attribute{Computed: true},
		},
	}
}

func (d *environmentDoctorDataSource) Configure(_ context.Context, req datasource.ConfigureRequest, resp *datasource.ConfigureResponse) {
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

func (d *environmentDoctorDataSource) Read(ctx context.Context, req datasource.ReadRequest, resp *datasource.ReadResponse) {
	var config environmentDoctorDataSourceModel
	resp.Diagnostics.Append(req.Config.Get(ctx, &config)...)
	if resp.Diagnostics.HasError() {
		return
	}
	report, err := d.client.GetEnvironmentDoctor(ctx, config.Environment.ValueString())
	if err != nil {
		resp.Diagnostics.AddError("Could not read environment doctor", err.Error())
		return
	}
	config.Environment = types.StringValue(report.Environment)
	config.Status = types.StringValue(report.Doctor.Status)
	config.Blockers = types.Int64Value(report.Doctor.Counts.Blockers)
	config.Warnings = types.Int64Value(report.Doctor.Counts.Warnings)
	config.Info = types.Int64Value(report.Doctor.Counts.Info)
	resp.Diagnostics.Append(resp.State.Set(ctx, &config)...)
}
