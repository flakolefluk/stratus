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

/// Healthy canary requests required before an automatic promotion.
pub fn promote_requests() -> u64 {
    std::env::var("STRATUS_CANARY_PROMOTE_REQUESTS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(100)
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
    evaluate_counts(
        host,
        traffic.canary_requests,
        traffic.canary_5xx,
        traffic.requests.saturating_sub(traffic.canary_requests),
        traffic.errors_5xx.saturating_sub(traffic.canary_5xx),
        min_requests,
        max_error_rate,
    )
}

/// Evaluate explicit canary and baseline counts.
pub fn evaluate_counts(
    host: &str,
    canary_requests: u64,
    canary_5xx: u64,
    baseline_requests: u64,
    baseline_5xx: u64,
    min_requests: u64,
    max_error_rate: f64,
) -> Value {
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
///
/// Counters are cumulative in the gateway, so the snapshot taken when the
/// canary started (`canaryStartRequests` / `canaryStart5xx`) is subtracted.
pub fn analysis_for(spec: &Value, traffic: &HashMap<String, HostTraffic>) -> Option<Value> {
    spec.get("canaryImage").and_then(Value::as_str)?;
    let host = spec.get("hosts")?.as_array()?.first()?.as_str()?;
    let stats = traffic.get(host)?;
    let start_requests = spec.get("canaryStartRequests").and_then(Value::as_u64).unwrap_or(0);
    let start_5xx = spec.get("canaryStart5xx").and_then(Value::as_u64).unwrap_or(0);

    Some(evaluate_counts(
        host,
        stats.canary_requests.saturating_sub(start_requests),
        stats.canary_5xx.saturating_sub(start_5xx),
        stats.requests.saturating_sub(stats.canary_requests),
        stats.errors_5xx.saturating_sub(stats.canary_5xx),
        min_requests(),
        max_error_rate(),
    ))
}

/// The image to promote when the canary is healthy and opt-in auto-promote is
/// enabled with at least `min_requests` canary requests.
pub fn should_promote(spec: &Value, analysis: &Value, min_requests: u64) -> Option<String> {
    if !spec.get("canaryAutoPromote").and_then(Value::as_bool).unwrap_or(false) {
        return None;
    }
    if analysis.get("verdict").and_then(Value::as_str) != Some("healthy") {
        return None;
    }
    if analysis
        .pointer("/canary/requests")
        .and_then(Value::as_u64)
        .unwrap_or(0)
        < min_requests
    {
        return None;
    }

    spec.get("canaryImage").and_then(Value::as_str).map(ToString::to_string)
}

/// Abort regressing canaries and promote healthy opt-in ones.
///
/// Returns the number of canaries that were aborted or promoted.
pub async fn run() -> Result<usize, String> {
    let target = EnvironmentTarget::connect(namespace())
        .await
        .map_err(|error| error.to_string())?;
    let traffic = route_traffic::current().await;
    let mut actions = 0;

    for environment in Environment::query().get().await.map_err(|error| error.to_string())? {
        let Ok(spec) = target.spec(&environment.slug).await else {
            continue;
        };
        let Some(analysis) = analysis_for(&spec, &traffic) else {
            continue;
        };
        let verdict = analysis.get("verdict").and_then(Value::as_str);
        if verdict == Some("regressing") {
            target
                .update(
                    &environment.slug,
                    json!({
                        "canaryImage": null,
                        "canaryReplicas": null,
                        "canaryWeight": null,
                        "canaryAutoPromote": null,
                        "canaryStartRequests": null,
                        "canaryStart5xx": null,
                    }),
                )
                .await?;

            audit::record(
                "canary.aborted",
                "environment",
                &environment.slug,
                json!({ "automated": true, "analysis": analysis }),
            )
            .await;
            actions += 1;
            continue;
        }

        if let Some(image) = should_promote(&spec, &analysis, promote_requests()) {
            target
                .update(
                    &environment.slug,
                    json!({
                        "image": image,
                        "canaryImage": null,
                        "canaryReplicas": null,
                        "canaryWeight": null,
                        "canaryAutoPromote": null,
                        "canaryStartRequests": null,
                        "canaryStart5xx": null,
                    }),
                )
                .await?;

            audit::record(
                "canary.promoted",
                "environment",
                &environment.slug,
                json!({ "automated": true, "image": image, "analysis": analysis }),
            )
            .await;
            actions += 1;
        }
    }

    Ok(actions)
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
    fn analysis_ignores_traffic_from_earlier_canaries() {
        let spec = json!({
            "canaryImage": "siren:next",
            "hosts": ["app.local"],
            "canaryStartRequests": 100,
            "canaryStart5xx": 26,
        });
        let mut map = HashMap::new();
        map.insert("app.local".to_string(), traffic(200, 26, 132, 26));
        let analysis = analysis_for(&spec, &map).unwrap();

        assert_eq!(analysis["canary"]["requests"], 32);
        assert_eq!(analysis["canary"]["errors_5xx"], 0);
        assert_eq!(analysis["verdict"], "healthy");
    }

    #[test]
    fn auto_promote_needs_the_opt_in_and_enough_healthy_traffic() {
        let healthy = evaluate("app.local", &traffic(200, 0, 120, 0), 20, 0.10);
        let spec = json!({ "canaryImage": "siren:next", "canaryAutoPromote": true });

        assert_eq!(should_promote(&spec, &healthy, 100), Some("siren:next".to_string()));
        assert_eq!(should_promote(&spec, &healthy, 200), None);
        assert_eq!(
            should_promote(&json!({ "canaryImage": "siren:next" }), &healthy, 100),
            None
        );
        let regressing = evaluate("app.local", &traffic(200, 20, 120, 20), 20, 0.10);
        assert_eq!(should_promote(&spec, &regressing, 100), None);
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
