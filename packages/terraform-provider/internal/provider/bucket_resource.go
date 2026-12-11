package provider

import (
	"context"
	"fmt"

	"github.com/hashicorp/terraform-plugin-framework/resource"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/booldefault"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/planmodifier"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/stringplanmodifier"
	"github.com/hashicorp/terraform-plugin-framework/types"

	"github.com/flakolefluk/stratus/packages/terraform-provider/internal/client"
)

var (
	_ resource.Resource                = &bucketResource{}
	_ resource.ResourceWithImportState = &bucketResource{}
)

// NewBucketResource returns the stratus_bucket resource.
func NewBucketResource() resource.Resource {
	return &bucketResource{}
}

type bucketResource struct {
	client *client.Client
}

type bucketModel struct {
	ID              types.String `tfsdk:"id"`
	Application     types.String `tfsdk:"application"`
	Name            types.String `tfsdk:"name"`
	Endpoint        types.String `tfsdk:"endpoint"`
	BucketName      types.String `tfsdk:"bucket_name"`
	Region          types.String `tfsdk:"region"`
	PathStyle       types.Bool   `tfsdk:"path_style"`
	AccessKeyID     types.String `tfsdk:"access_key_id"`
	SecretAccessKey types.String `tfsdk:"secret_access_key"`
}

func (r *bucketResource) ImportState(ctx context.Context, req resource.ImportStateRequest, resp *resource.ImportStateResponse) {
	setImportState(ctx, req, resp)
}

func (r *bucketResource) Metadata(_ context.Context, _ resource.MetadataRequest, resp *resource.MetadataResponse) {
	resp.TypeName = "stratus_bucket"
}

func (r *bucketResource) Schema(_ context.Context, _ resource.SchemaRequest, resp *resource.SchemaResponse) {
	replace := []planmodifier.String{stringplanmodifier.RequiresReplace()}
	resp.Schema = schema.Schema{
		Description: "An external S3 bucket attached to a Stratus application.",
		Attributes: map[string]schema.Attribute{
			"id": schema.StringAttribute{
				Description: "Attachment name.",
				Computed:    true,
				PlanModifiers: []planmodifier.String{
					stringplanmodifier.UseStateForUnknown(),
				},
			},
			"application": schema.StringAttribute{
				Description:   "Application slug that owns the attachment.",
				Required:      true,
				PlanModifiers: replace,
			},
			"name": schema.StringAttribute{
				Description:   "Attachment name.",
				Required:      true,
				PlanModifiers: replace,
			},
			"endpoint": schema.StringAttribute{
				Description: "S3 endpoint; the platform default applies when omitted.",
				Optional:    true,
				Computed:    true,
			},
			"bucket_name": schema.StringAttribute{
				Description: "Bucket name on the S3 server.",
				Required:    true,
			},
			"region": schema.StringAttribute{
				Description: "S3 region.",
				Optional:    true,
				Computed:    true,
			},
			"path_style": schema.BoolAttribute{
				Description: "Use path-style addressing (MinIO, SeaweedFS).",
				Optional:    true,
				Computed:    true,
				Default:     booldefault.StaticBool(false),
			},
			"access_key_id": schema.StringAttribute{
				Description: "S3 access key id.",
				Required:    true,
				Sensitive:   true,
			},
			"secret_access_key": schema.StringAttribute{
				Description: "S3 secret access key.",
				Required:    true,
				Sensitive:   true,
			},
		},
	}
}

func (r *bucketResource) Configure(_ context.Context, req resource.ConfigureRequest, resp *resource.ConfigureResponse) {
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

func (r *bucketResource) Create(ctx context.Context, req resource.CreateRequest, resp *resource.CreateResponse) {
	var plan bucketModel
	resp.Diagnostics.Append(req.Plan.Get(ctx, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}

	_, err := r.client.CreateBucket(ctx, plan.Application.ValueString(), client.CreateBucketInput{
		Name:            plan.Name.ValueString(),
		Endpoint:        stringPointer(plan.Endpoint),
		BucketName:      plan.BucketName.ValueString(),
		Region:          stringPointer(plan.Region),
		PathStyle:       boolPointer(plan.PathStyle),
		AccessKeyID:     plan.AccessKeyID.ValueString(),
		SecretAccessKey: plan.SecretAccessKey.ValueString(),
	})
	if err != nil {
		resp.Diagnostics.AddError("Could not attach bucket", err.Error())
		return
	}

	stored, err := r.client.FindBucket(ctx, plan.Application.ValueString(), plan.Name.ValueString())
	if err != nil || stored == nil {
		resp.Diagnostics.AddError("Could not read the bucket after creation", errorOrNil(err, "bucket not found"))
		return
	}

	applyBucket(stored, &plan)
	resp.Diagnostics.Append(resp.State.Set(ctx, &plan)...)
}

func (r *bucketResource) Read(ctx context.Context, req resource.ReadRequest, resp *resource.ReadResponse) {
	var state bucketModel
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}

	bucket, err := r.client.FindBucket(ctx, state.Application.ValueString(), state.Name.ValueString())
	if err != nil {
		resp.Diagnostics.AddError("Could not read bucket", err.Error())
		return
	}
	if bucket == nil {
		resp.State.RemoveResource(ctx)
		return
	}

	applyBucket(bucket, &state)
	resp.Diagnostics.Append(resp.State.Set(ctx, &state)...)
}

func (r *bucketResource) Update(ctx context.Context, req resource.UpdateRequest, resp *resource.UpdateResponse) {
	var plan bucketModel
	resp.Diagnostics.Append(req.Plan.Get(ctx, &plan)...)
	if resp.Diagnostics.HasError() {
		return
	}

	patch := client.UpdateBucketInput{
		Endpoint:        stringPointer(plan.Endpoint),
		BucketName:      stringPointer(plan.BucketName),
		Region:          stringPointer(plan.Region),
		PathStyle:       boolPointer(plan.PathStyle),
		AccessKeyID:     stringPointer(plan.AccessKeyID),
		SecretAccessKey: stringPointer(plan.SecretAccessKey),
	}

	if err := r.client.UpdateBucket(ctx, plan.Name.ValueString(), patch); err != nil {
		resp.Diagnostics.AddError("Could not update bucket", err.Error())
		return
	}

	bucket, err := r.client.FindBucket(ctx, plan.Application.ValueString(), plan.Name.ValueString())
	if err != nil || bucket == nil {
		resp.Diagnostics.AddError("Could not read the bucket after update", errorOrNil(err, "bucket not found"))
		return
	}

	applyBucket(bucket, &plan)
	resp.Diagnostics.Append(resp.State.Set(ctx, &plan)...)
}

func (r *bucketResource) Delete(ctx context.Context, req resource.DeleteRequest, resp *resource.DeleteResponse) {
	var state bucketModel
	resp.Diagnostics.Append(req.State.Get(ctx, &state)...)
	if resp.Diagnostics.HasError() {
		return
	}

	if err := client.IgnoreNotFound(r.client.DeleteBucket(ctx, state.Name.ValueString())); err != nil {
		resp.Diagnostics.AddError("Could not delete bucket", err.Error())
	}
}

func applyBucket(bucket *client.Bucket, model *bucketModel) {
	model.ID = types.StringValue(bucket.Name)
	model.Name = types.StringValue(bucket.Name)
	model.Endpoint = types.StringValue(bucket.Endpoint)
	model.BucketName = types.StringValue(bucket.BucketName)
	model.Region = types.StringValue(bucket.Region)
	model.PathStyle = types.BoolValue(bucket.PathStyle)
}
