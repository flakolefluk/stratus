package provider

import (
	"context"
	"fmt"

	"github.com/hashicorp/terraform-plugin-framework/datasource"
	"github.com/hashicorp/terraform-plugin-framework/datasource/schema"
	"github.com/hashicorp/terraform-plugin-framework/types"

	"github.com/flakolefluk/stratus/packages/terraform-provider/internal/client"
)

var _ datasource.DataSource = &bucketDataSource{}

// NewBucketDataSource returns the stratus_bucket data source.
func NewBucketDataSource() datasource.DataSource {
	return &bucketDataSource{}
}

type bucketDataSource struct {
	client *client.Client
}

type bucketDataSourceModel struct {
	ID          types.String `tfsdk:"id"`
	Application types.String `tfsdk:"application"`
	Name        types.String `tfsdk:"name"`
	Endpoint    types.String `tfsdk:"endpoint"`
	Region      types.String `tfsdk:"region"`
	BucketName  types.String `tfsdk:"bucket_name"`
	PathStyle   types.Bool   `tfsdk:"path_style"`
}

func (d *bucketDataSource) Metadata(_ context.Context, _ datasource.MetadataRequest, resp *datasource.MetadataResponse) {
	resp.TypeName = "stratus_bucket"
}

func (d *bucketDataSource) Schema(_ context.Context, _ datasource.SchemaRequest, resp *datasource.SchemaResponse) {
	resp.Schema = schema.Schema{
		Description: "Look up an attached S3 bucket.",
		Attributes: map[string]schema.Attribute{
			"id":          schema.StringAttribute{Computed: true},
			"application": schema.StringAttribute{Required: true},
			"name":        schema.StringAttribute{Required: true},
			"endpoint":    schema.StringAttribute{Computed: true},
			"region":      schema.StringAttribute{Computed: true},
			"bucket_name": schema.StringAttribute{Computed: true},
			"path_style":  schema.BoolAttribute{Computed: true},
		},
	}
}

func (d *bucketDataSource) Configure(_ context.Context, req datasource.ConfigureRequest, resp *datasource.ConfigureResponse) {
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

func (d *bucketDataSource) Read(ctx context.Context, req datasource.ReadRequest, resp *datasource.ReadResponse) {
	var config bucketDataSourceModel
	resp.Diagnostics.Append(req.Config.Get(ctx, &config)...)
	if resp.Diagnostics.HasError() {
		return
	}
	bucket, err := d.client.FindBucket(ctx, config.Application.ValueString(), config.Name.ValueString())
	if err != nil {
		resp.Diagnostics.AddError("Could not read bucket", err.Error())
		return
	}
	if bucket == nil {
		resp.Diagnostics.AddError("Bucket not found", fmt.Sprintf("no bucket %q on %q", config.Name.ValueString(), config.Application.ValueString()))
		return
	}
	config.ID = types.StringValue(bucket.Name)
	config.Name = types.StringValue(bucket.Name)
	config.Endpoint = types.StringValue(bucket.Endpoint)
	config.Region = types.StringValue(bucket.Region)
	config.BucketName = types.StringValue(bucket.BucketName)
	config.PathStyle = types.BoolValue(bucket.PathStyle)
	resp.Diagnostics.Append(resp.State.Set(ctx, &config)...)
}
