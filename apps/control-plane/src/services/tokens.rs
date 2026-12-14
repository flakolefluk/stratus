//! API token generation, hashing, capabilities, and budgets.

use rand::Rng;
use sha2::{Digest, Sha256};

use crate::services::effects::{self, Effect};

/// Capability ladder. A token holding a rung may use every rung below it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Capability {
    Read = 1,
    Deploy = 2,
    Manage = 3,
    Admin = 4,
}

impl Capability {
    pub fn as_str(self) -> &'static str {
        match self {
            Capability::Read => "read",
            Capability::Deploy => "deploy",
            Capability::Manage => "manage",
            Capability::Admin => "admin",
        }
    }

    fn from_scope(scope: &str) -> Option<Capability> {
        match scope {
            "read" => Some(Capability::Read),
            "deploy" => Some(Capability::Deploy),
            "manage" => Some(Capability::Manage),
            // `write` predates the ladder and meant the full credential.
            "admin" | "write" => Some(Capability::Admin),
            _ => None,
        }
    }
}

pub fn generate() -> (String, String) {
    let random: String = rand::rng()
        .sample_iter(&rand::distr::Alphanumeric)
        .take(40)
        .map(char::from)
        .collect();
    let token = format!("stratus_{random}");
    let hash = hash(&token);

    (token, hash)
}

pub fn hash(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

/// Normalize requested scopes to the supported set. Defaults to read + write.
pub fn normalize_scopes(requested: &[String]) -> Result<String, String> {
    if requested.is_empty() {
        return Ok("read,write".to_string());
    }

    let mut scopes = requested
        .iter()
        .map(|scope| scope.trim().to_ascii_lowercase())
        .collect::<Vec<_>>();

    if let Some(unknown) = scopes.iter().find(|scope| Capability::from_scope(scope).is_none()) {
        return Err(format!(
            "unknown scope `{unknown}`; expected read, deploy, manage, admin, or write"
        ));
    }

    scopes.sort();
    scopes.dedup();

    Ok(scopes.join(","))
}

/// The strongest capability a token holds.
pub fn capability(scopes: &str) -> Capability {
    scopes
        .split(',')
        .filter_map(|scope| Capability::from_scope(scope.trim()))
        .max()
        .unwrap_or(Capability::Read)
}

pub fn has_scope(scopes: &str, required: &str) -> bool {
    let Some(required) = Capability::from_scope(required) else {
        return false;
    };

    capability(scopes) >= required
}

/// The capability a request needs.
pub fn required_capability(method: &str, path: &str) -> Capability {
    if effects::classify(method, path) == Effect::Destructive {
        return Capability::Admin;
    }

    let method = method.to_ascii_uppercase();
    let path = path.strip_prefix("/api").unwrap_or(path).to_ascii_lowercase();

    // Credential and identity surfaces are admin even for reads.
    if path.starts_with("/tokens")
        || path.starts_with("/users")
        || path.starts_with("/clusters")
        || path.starts_with("/maintenance")
        || path.starts_with("/metrics")
        || path.starts_with("/invitations")
        || path.contains("/roles")
        || path.contains("/members")
    {
        return Capability::Admin;
    }

    // Deciding a release is an approver action, never the requester's.
    if path.ends_with("/approve") || path.ends_with("/reject") || (method != "GET" && path.starts_with("/approvals")) {
        return Capability::Admin;
    }

    if matches!(method.as_str(), "GET" | "HEAD" | "OPTIONS") {
        return Capability::Read;
    }

    if [
        "/deploy",
        "/rollback",
        "/restart",
        "/cancel",
        "/commands",
        "/canary",
        "/retry",
    ]
    .iter()
    .any(|fragment| path.contains(fragment))
    {
        return Capability::Deploy;
    }

    Capability::Manage
}

/// Decision endpoints are for humans. An agent token with the admin scope must
/// not approve its own request (the destructive gate exists so a person
/// decides); signed email links are web routes and are not affected.
pub fn is_decision_path(path: &str) -> bool {
    let path = path.strip_prefix("/api").unwrap_or(path).to_ascii_lowercase();

    if path == "/approvals/bulk" {
        return true;
    }
    if path.starts_with("/approvals/")
        && ["/approve", "/reject", "/amend", "/ask"]
            .iter()
            .any(|suffix| path.ends_with(suffix))
    {
        return true;
    }

    path.starts_with("/deployments/") && ["/approve", "/reject"].iter().any(|suffix| path.ends_with(suffix))
}

/// Whether a caller's self-reported client may use this token. Patterns are
/// comma-separated; `name/*` or `name/` matches a prefix, otherwise the value
/// must match exactly. An empty list allows any client; a non-empty list also
/// rejects calls that send no client header.
pub fn client_allowed(patterns: Option<&str>, client: Option<&str>) -> bool {
    let patterns = patterns
        .map(|patterns| {
            patterns
                .split(',')
                .map(str::trim)
                .filter(|pattern| !pattern.is_empty())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if patterns.is_empty() {
        return true;
    }
    let Some(client) = client.map(str::trim).filter(|client| !client.is_empty()) else {
        return false;
    };

    patterns.iter().any(|pattern| {
        if let Some(prefix) = pattern.strip_suffix('*') {
            client.starts_with(prefix)
        } else {
            *pattern == client
        }
    })
}

/// Requests a token may still spend, if it has a budget.
pub fn budget_remaining(limit: Option<i64>, used: Option<i64>) -> Option<i64> {
    limit.map(|limit| (limit - used.unwrap_or(0)).max(0))
}

pub fn budget_exhausted(limit: Option<i64>, used: Option<i64>) -> bool {
    limit.is_some_and(|limit| used.unwrap_or(0) >= limit)
}

/// Hours an old token hash keeps working after rotation. 0 disables overlap.
pub fn rotation_grace_hours() -> i64 {
    std::env::var("STRATUS_TOKEN_ROTATION_GRACE_HOURS")
        .ok()
        .and_then(|value| value.parse::<i64>().ok())
        .filter(|hours| *hours >= 0)
        .unwrap_or(24)
}

pub fn previous_valid_at(expires_at: Option<&laravel::time::Timestamp>, now: &laravel::time::Timestamp) -> bool {
    expires_at.is_none_or(|expires_at| expires_at.as_second() > now.as_second())
}

pub fn previous_still_valid(expires_at: Option<&laravel::time::Timestamp>) -> bool {
    let now: laravel::time::Timestamp = laravel::now().into();

    previous_valid_at(expires_at, &now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_scopes() {
        assert_eq!(normalize_scopes(&[]).unwrap(), "read,write");
        assert_eq!(
            normalize_scopes(&["write".to_string(), "read".to_string(), "write".to_string()]).unwrap(),
            "read,write"
        );
        assert_eq!(
            normalize_scopes(&["deploy".to_string(), "read".to_string()]).unwrap(),
            "deploy,read"
        );
        assert!(normalize_scopes(&["robot".to_string()]).is_err());
    }

    #[test]
    fn capabilities_form_a_ladder() {
        assert_eq!(capability("read"), Capability::Read);
        assert_eq!(capability("read,deploy"), Capability::Deploy);
        assert_eq!(capability("manage"), Capability::Manage);
        assert_eq!(capability("read,write"), Capability::Admin);
        assert_eq!(capability("admin"), Capability::Admin);

        assert!(has_scope("read,deploy", "read"));
        assert!(has_scope("read,deploy", "deploy"));
        assert!(!has_scope("read,deploy", "manage"));
        assert!(!has_scope("read,deploy", "admin"));
        assert!(has_scope("read,write", "admin"));
        assert!(has_scope("manage", "deploy"));
    }

    #[test]
    fn classifies_required_capabilities() {
        assert_eq!(required_capability("GET", "/api/applications"), Capability::Read);
        assert_eq!(
            required_capability("POST", "/api/environments/staging/deploy"),
            Capability::Deploy
        );
        assert_eq!(
            required_capability("POST", "/api/deployments/3/rollback"),
            Capability::Deploy
        );
        assert_eq!(
            required_capability("PATCH", "/api/environments/staging"),
            Capability::Manage
        );
        assert_eq!(
            required_capability("DELETE", "/api/applications/foo"),
            Capability::Admin
        );
        assert_eq!(required_capability("POST", "/api/tokens"), Capability::Admin);
        assert!(is_decision_path("/api/approvals/7/approve"));
        assert!(is_decision_path("/approvals/bulk"));
        assert!(is_decision_path("/api/deployments/3/reject"));
        assert!(!is_decision_path("/api/approvals"));
        assert!(!is_decision_path("/api/deployments/3"));
        assert!(client_allowed(None, None));
        assert!(client_allowed(Some(""), Some("anything")));
        assert!(client_allowed(Some("stratus-cli/*"), Some("stratus-cli/0.1.0")));
        assert!(client_allowed(Some("stratus-mcp/0.1.0"), Some("stratus-mcp/0.1.0")));
        assert!(!client_allowed(Some("stratus-cli/*"), Some("stratus-mcp/0.1.0")));
        assert!(!client_allowed(Some("stratus-cli/*"), None));
        assert_eq!(required_capability("POST", "/api/approvals/bulk"), Capability::Admin);
        assert_eq!(required_capability("GET", "/api/approvals"), Capability::Read);
        assert_eq!(required_capability("GET", "/api/tokens"), Capability::Admin);
        assert_eq!(
            required_capability("POST", "/api/organizations/acme/roles"),
            Capability::Admin
        );
        assert_eq!(
            required_capability("POST", "/api/organizations/acme/members"),
            Capability::Admin
        );
        assert_eq!(
            required_capability("POST", "/api/deployments/3/approve"),
            Capability::Admin
        );
        assert_eq!(
            required_capability("POST", "/api/deployments/3/reject"),
            Capability::Admin
        );
    }

    #[test]
    fn rotation_grace_expires() {
        let past = laravel::time::Timestamp::from_second(1_000_000_000).expect("timestamp");
        let future = laravel::time::Timestamp::from_second(4_000_000_000).expect("timestamp");

        assert!(rotation_grace_hours() >= 0);
        assert!(previous_valid_at(None, &past));
        assert!(!previous_valid_at(Some(&past), &future));
        assert!(previous_valid_at(Some(&future), &past));
    }

    #[test]
    fn tracks_budgets() {
        assert_eq!(budget_remaining(None, Some(3)), None);
        assert_eq!(budget_remaining(Some(5), Some(2)), Some(3));
        assert_eq!(budget_remaining(Some(5), Some(9)), Some(0));
        assert!(!budget_exhausted(Some(5), Some(4)));
        assert!(budget_exhausted(Some(5), Some(5)));
        assert!(budget_exhausted(None, Some(99)) == false);
    }
}
