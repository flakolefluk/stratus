package provider

import (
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
