//! Canary health analysis.
//!
//! Compares the canary's error rate with the baseline (non-canary) traffic
//! recorded by the gateway and rolls back a regressing canary.

use std::collections::HashMap;

use laravel::prelude::*;
use serde_json::{Value, json};

use crate::models::Environment;
use crate::services::audit;
use crate::services::environments::EnvironmentTarget;
use crate::services::route_traffic::{self, HostTraffic};

fn namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

/// Minimum canary requests before a verdict is trusted.
pub fn min_requests() -> u64 {
    std::env::var("STRATUS_CANARY_MIN_REQUESTS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(20)
}

/// Error rate above which a canary is considered regressing.
pub fn max_error_rate() -> f64 {
    std::env::var("STRATUS_CANARY_MAX_ERROR_RATE")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(0.10)
}

fn rate(errors: u64, requests: u64) -> f64 {
    if requests == 0 {
        0.0
    } else {
        errors as f64 / requests as f64
    }
}

/// Evaluate one host's gateway counters.
pub fn evaluate(host: &str, traffic: &HostTraffic, min_requests: u64, max_error_rate: f64) -> Value {
    let canary_requests = traffic.canary_requests;
    let canary_5xx = traffic.canary_5xx;
    let baseline_requests = traffic.requests.saturating_sub(canary_requests);
    let baseline_5xx = traffic.errors_5xx.saturating_sub(canary_5xx);
    let canary_rate = rate(canary_5xx, canary_requests);
    let baseline_rate = rate(baseline_5xx, baseline_requests);

    let (verdict, reason) = if canary_requests < min_requests {
        ("insufficient_data", "not enough canary traffic yet")
    } else if canary_rate > max_error_rate && canary_rate > baseline_rate + 0.05 {
        ("regressing", "canary error rate is above the baseline")
    } else {
        ("healthy", "canary error rate is within the baseline")
    };

    json!({
        "host": host,
        "canary": {
            "requests": canary_requests,
            "errors_5xx": canary_5xx,
            "error_rate": canary_rate,
        },
        "baseline": {
            "requests": baseline_requests,
            "errors_5xx": baseline_5xx,
            "error_rate": baseline_rate,
        },
        "thresholds": {
            "min_requests": min_requests,
            "max_error_rate": max_error_rate,
        },
        "verdict": verdict,
        "reason": reason,
    })
}

/// Analyze an environment spec against one traffic snapshot.
pub fn analysis_for(spec: &Value, traffic: &HashMap<String, HostTraffic>) -> Option<Value> {
    spec.get("canaryImage").and_then(Value::as_str)?;
    let host = spec.get("hosts")?.as_array()?.first()?.as_str()?;
    let stats = traffic.get(host)?;

    Some(evaluate(host, stats, min_requests(), max_error_rate()))
}

/// Abort every canary whose error rate is above the threshold.
///
/// Returns the number of canaries that were rolled back.
pub async fn run() -> Result<usize, String> {
    let target = EnvironmentTarget::connect(namespace())
        .await
        .map_err(|error| error.to_string())?;
    let traffic = route_traffic::current().await;
    let mut aborted = 0;

    for environment in Environment::query().get().await.map_err(|error| error.to_string())? {
        let Ok(spec) = target.spec(&environment.slug).await else {
            continue;
        };
        let Some(analysis) = analysis_for(&spec, &traffic) else {
            continue;
        };
        if analysis.get("verdict").and_then(Value::as_str) != Some("regressing") {
            continue;
        }

        target
            .update(
                &environment.slug,
                json!({ "canaryImage": null, "canaryReplicas": null, "canaryWeight": null }),
            )
            .await?;

        audit::record(
            "canary.aborted",
            "environment",
            &environment.slug,
            json!({ "automated": true, "analysis": analysis }),
        )
        .await;
        aborted += 1;
    }

    Ok(aborted)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn traffic(requests: u64, errors_5xx: u64, canary_requests: u64, canary_5xx: u64) -> HostTraffic {
        HostTraffic {
            requests,
            errors_5xx,
            canary_requests,
            canary_5xx,
            ..Default::default()
        }
    }

    #[test]
    fn waits_for_enough_canary_traffic() {
        let analysis = evaluate("app.local", &traffic(10, 1, 5, 1), 20, 0.10);

        assert_eq!(analysis["verdict"], "insufficient_data");
    }

    #[test]
    fn flags_a_regressing_canary() {
        let analysis = evaluate("app.local", &traffic(120, 8, 40, 8), 20, 0.10);

        assert_eq!(analysis["verdict"], "regressing");
        assert_eq!(analysis["canary"]["requests"], 40);
        assert_eq!(analysis["baseline"]["requests"], 80);
        assert_eq!(analysis["canary"]["error_rate"], 0.2);
        assert_eq!(analysis["baseline"]["error_rate"], 0.0);
    }

    #[test]
    fn accepts_a_healthy_canary() {
        let analysis = evaluate("app.local", &traffic(200, 2, 50, 0), 20, 0.10);

        assert_eq!(analysis["verdict"], "healthy");
        assert_eq!(analysis["baseline"]["requests"], 150);
    }

    #[test]
    fn strips_canary_errors_from_the_baseline() {
        let analysis = evaluate("app.local", &traffic(100, 10, 50, 8), 20, 0.10);

        assert_eq!(analysis["canary"]["errors_5xx"], 8);
        assert_eq!(analysis["baseline"]["errors_5xx"], 2);
        assert_eq!(analysis["canary"]["error_rate"], 0.16);
        assert_eq!(analysis["baseline"]["error_rate"], 0.04);
    }
}
