package provider

import (
	"context"
	"strings"

	"github.com/hashicorp/terraform-plugin-framework/diag"
	"github.com/hashicorp/terraform-plugin-framework/path"
	"github.com/hashicorp/terraform-plugin-framework/resource"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/boolplanmodifier"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/int64planmodifier"
	"github.com/hashicorp/terraform-plugin-framework/resource/schema/planmodifier"
	"github.com/hashicorp/terraform-plugin-framework/types"
)

// stringPointer turns an optional Terraform string into a request pointer.
func stringPointer(value types.String) *string {
	if value.IsNull() || value.IsUnknown() {
		return nil
	}
	text := value.ValueString()
	return &text
}

// stringValue turns an optional API string into a Terraform value.
func stringValue(value *string) types.String {
	if value == nil {
		return types.StringNull()
	}
	return types.StringValue(*value)
}

// errorOrNil returns the error message, or a fallback when err is nil.
func errorOrNil(err error, fallback string) string {
	if err != nil {
		return err.Error()
	}
	return fallback
}

// int64Pointer turns an optional Terraform number into a request pointer.
func int64Pointer(value types.Int64) *int64 {
	if value.IsNull() || value.IsUnknown() {
		return nil
	}
	number := value.ValueInt64()
	return &number
}

// int64Value turns an optional API number into a Terraform value.
func int64Value(value *int64) types.Int64 {
	if value == nil {
		return types.Int64Null()
	}
	return types.Int64Value(*value)
}

// boolPointer turns an optional Terraform bool into a request pointer.
func boolPointer(value types.Bool) *bool {
	if value.IsNull() || value.IsUnknown() {
		return nil
	}
	flag := value.ValueBool()
	return &flag
}

// boolValue turns a bool into a Terraform value.
func boolValue(value bool) types.Bool {
	return types.BoolValue(value)
}

// nullableString returns the string or nil (JSON null clears a field).
func nullableString(value types.String) any {
	if value.IsNull() || value.IsUnknown() {
		return nil
	}
	return value.ValueString()
}

// nullableInt64 returns the number or nil (JSON null clears a field).
func nullableInt64(value types.Int64) any {
	if value.IsNull() || value.IsUnknown() {
		return nil
	}
	return value.ValueInt64()
}

// stringList converts an optional list attribute into a Go slice.
func stringList(ctx context.Context, value types.List) ([]string, diag.Diagnostics) {
	if value.IsNull() || value.IsUnknown() {
		return nil, nil
	}
	var items []string
	diags := value.ElementsAs(ctx, &items, false)
	return items, diags
}

func int64RequiresReplace() planmodifier.Int64 {
	return int64planmodifier.RequiresReplace()
}

func boolRequiresReplace() planmodifier.Bool {
	return boolplanmodifier.RequiresReplace()
}

// ImportID splits `<application>/<name>` into its parts.
func ImportID(id string) (string, string, bool) {
	parts := strings.SplitN(id, "/", 2)
	if len(parts) != 2 || parts[0] == "" || parts[1] == "" {
		return "", "", false
	}
	return parts[0], parts[1], true
}

// setImportState seeds application, id, and name from a two-part import id.
func setImportState(ctx context.Context, req resource.ImportStateRequest, resp *resource.ImportStateResponse) (string, bool) {
	application, name, ok := ImportID(req.ID)
	if !ok {
		resp.Diagnostics.AddError(
			"Invalid import id",
			"Use `<application-slug>/<resource-name>`, for example `siren/siren-db`.",
		)
		return "", false
	}

	resp.Diagnostics.Append(resp.State.SetAttribute(ctx, path.Root("application"), application)...)
	resp.Diagnostics.Append(resp.State.SetAttribute(ctx, path.Root("id"), name)...)
	resp.Diagnostics.Append(resp.State.SetAttribute(ctx, path.Root("name"), name)...)

	return application, !resp.Diagnostics.HasError()
}
