//! RuntimeClass selection for untrusted workloads.
//!
//! Builds and tenant commands can run under a sandbox runtime (gVisor `runsc`
//! or Kata) when the cluster installs one. Empty configuration keeps the
//! default runtime.

fn normalized(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
}

fn from_env(name: &str) -> Option<String> {
    normalized(std::env::var(name).ok().as_deref())
}

/// `STRATUS_BUILD_RUNTIME_CLASS` for build Jobs.
pub fn build_runtime_class() -> Option<String> {
    from_env("STRATUS_BUILD_RUNTIME_CLASS")
}

/// `STRATUS_TENANT_RUNTIME_CLASS` for one-off commands and scheduler Jobs.
pub fn tenant_runtime_class() -> Option<String> {
    from_env("STRATUS_TENANT_RUNTIME_CLASS")
}

#[cfg(test)]
mod tests {
    use super::normalized;

    #[test]
    fn trims_names_and_treats_empty_as_default() {
        assert_eq!(normalized(Some(" runsc ")), Some("runsc".to_string()));
        assert_eq!(normalized(Some("")), None);
        assert_eq!(normalized(None), None);
    }
}
