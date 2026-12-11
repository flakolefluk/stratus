//! Resource caps for pods that run tenant code.
//!
//! Builds and one-off commands execute code the platform does not trust, so
//! every container gets explicit CPU, memory, and ephemeral-storage requests
//! and limits. Kubernetes enforces the memory limit (OOM kill) and the
//! ephemeral-storage limit (pod eviction on disk pressure), which keeps one
//! tenant build from starving the node or filling its disk.
//!
//! Defaults are small enough for a 4 GB VPS and large enough for a normal
//! build. The chart and `STRATUS_*` environment variables override each value;
//! an empty value falls back to the default.

use std::collections::BTreeMap;

use k8s_openapi::api::core::v1::ResourceRequirements;
use k8s_openapi::apimachinery::pkg::api::resource::Quantity;

/// Request/limit defaults for build Jobs and one-off commands, in the order
/// cpu, memory, ephemeral storage (requests first, then limits).
const BUILD_DEFAULTS: [&str; 6] = ["500m", "1Gi", "2Gi", "2", "4Gi", "10Gi"];
const COMMAND_DEFAULTS: [&str; 6] = ["100m", "128Mi", "512Mi", "1", "1Gi", "5Gi"];

/// Build Job resources.
pub fn build_resources() -> ResourceRequirements {
    requirements("STRATUS_BUILD", BUILD_DEFAULTS, |name| std::env::var(name).ok())
}

/// One-off environment command resources.
pub fn command_resources() -> ResourceRequirements {
    requirements("STRATUS_COMMAND", COMMAND_DEFAULTS, |name| std::env::var(name).ok())
}

fn requirements(prefix: &str, defaults: [&str; 6], lookup: impl Fn(&str) -> Option<String>) -> ResourceRequirements {
    let value = |suffix: &str, default: &str| -> Quantity {
        let name = format!("{prefix}_{suffix}");
        let raw = lookup(&name)
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| default.to_string());
        Quantity(raw)
    };

    ResourceRequirements {
        requests: Some(BTreeMap::from([
            ("cpu".to_string(), value("CPU_REQUEST", defaults[0])),
            ("memory".to_string(), value("MEMORY_REQUEST", defaults[1])),
            ("ephemeral-storage".to_string(), value("EPHEMERAL_REQUEST", defaults[2])),
        ])),
        limits: Some(BTreeMap::from([
            ("cpu".to_string(), value("CPU_LIMIT", defaults[3])),
            ("memory".to_string(), value("MEMORY_LIMIT", defaults[4])),
            ("ephemeral-storage".to_string(), value("EPHEMERAL_LIMIT", defaults[5])),
        ])),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quantity_at(resources: &ResourceRequirements, limits: bool, key: &str) -> String {
        let map = if limits {
            resources.limits.as_ref()
        } else {
            resources.requests.as_ref()
        }
        .expect("map");
        map.get(key).expect(key).0.clone()
    }

    #[test]
    fn defaults_apply_when_nothing_is_configured() {
        let resources = requirements("STRATUS_BUILD", BUILD_DEFAULTS, |_| None);

        assert_eq!(quantity_at(&resources, false, "cpu"), "500m");
        assert_eq!(quantity_at(&resources, false, "memory"), "1Gi");
        assert_eq!(quantity_at(&resources, false, "ephemeral-storage"), "2Gi");
        assert_eq!(quantity_at(&resources, true, "cpu"), "2");
        assert_eq!(quantity_at(&resources, true, "memory"), "4Gi");
        assert_eq!(quantity_at(&resources, true, "ephemeral-storage"), "10Gi");
    }

    #[test]
    fn environment_values_win_and_blanks_fall_back() {
        let lookup = |name: &str| match name {
            "STRATUS_COMMAND_MEMORY_LIMIT" => Some("2Gi".to_string()),
            "STRATUS_COMMAND_CPU_LIMIT" => Some("  1500m  ".to_string()),
            "STRATUS_COMMAND_EPHEMERAL_LIMIT" => Some(String::new()),
            _ => None,
        };
        let resources = requirements("STRATUS_COMMAND", COMMAND_DEFAULTS, lookup);

        assert_eq!(quantity_at(&resources, true, "memory"), "2Gi");
        assert_eq!(quantity_at(&resources, true, "cpu"), "1500m");
        assert_eq!(quantity_at(&resources, true, "ephemeral-storage"), "5Gi");
        // Requests are untouched and keep their defaults.
        assert_eq!(quantity_at(&resources, false, "cpu"), "100m");
    }

    #[test]
    fn each_workload_reads_its_own_prefix() {
        let build = requirements("STRATUS_BUILD_RUNTIME", BUILD_DEFAULTS, |_| None);
        assert_eq!(quantity_at(&build, true, "memory"), "4Gi");

        let command = requirements("STRATUS_COMMAND", COMMAND_DEFAULTS, |_| None);
        assert_eq!(quantity_at(&command, false, "cpu"), "100m");
        assert_eq!(quantity_at(&command, true, "memory"), "1Gi");
    }
}
