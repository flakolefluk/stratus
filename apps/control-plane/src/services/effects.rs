//! Destructive-effect classification for the API.
//!
//! The MCP server annotates its tools, but annotations are hints: a client that
//! speaks the JSON API directly never sees them. The control plane therefore
//! classifies every request itself and enforces the confirmation gate for agent
//! principals. One policy, every client.

use std::future::Future;

use serde_json::{Value, json};

tokio::task_local! {
    /// The actor behind the current bearer token. Defaults to `human` outside
    /// API authentication (dashboard sessions).
    static ACTOR: String;
}

/// Run a request as the given actor.
pub async fn with_actor<F: Future>(actor: String, future: F) -> F::Output {
    ACTOR.scope(actor, future).await
}

/// The actor behind the current request: `human` or `agent`.
pub fn actor() -> String {
    ACTOR
        .try_with(|actor| actor.clone())
        .unwrap_or_else(|_| "human".to_string())
}

/// Whether the current request is driven by an agent principal.
pub fn actor_is_agent() -> bool {
    actor() == "agent"
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    Read,
    Write,
    Destructive,
}

impl Effect {
    pub fn as_str(self) -> &'static str {
        match self {
            Effect::Read => "read",
            Effect::Write => "write",
            Effect::Destructive => "destructive",
        }
    }
}

/// Path fragments that make a non-DELETE request destructive: removing,
/// overwriting, or discarding data rather than creating or adjusting it.
const DESTRUCTIVE_FRAGMENTS: &[&str] = &[
    "prune",
    "purge",
    "restore",
    "promote-replica",
    "cleanup",
    "terminate",
    "delete",
    "revoke",
    "discard",
    "reset",
    "clear",
];

/// DELETEs that only turn an operational switch off.
const BENIGN_DELETES: &[&str] = &["/maintenance", "/canary"];

fn path_without_api_prefix(path: &str) -> &str {
    path.strip_prefix("/api").unwrap_or(path)
}

/// Classify a request from its method and path alone. `path` may include the
/// `/api` prefix.
pub fn classify(method: &str, path: &str) -> Effect {
    let method = method.to_ascii_uppercase();
    let path = path_without_api_prefix(path);

    match method.as_str() {
        "GET" | "HEAD" | "OPTIONS" => return Effect::Read,
        "DELETE" => {
            let benign = BENIGN_DELETES.iter().any(|suffix| path.ends_with(suffix));
            return if benign { Effect::Write } else { Effect::Destructive };
        }
        _ => {}
    }

    let lower = path.to_ascii_lowercase();
    if DESTRUCTIVE_FRAGMENTS.iter().any(|fragment| lower.contains(fragment)) {
        Effect::Destructive
    } else {
        Effect::Write
    }
}

/// A dry-run plan for a destructive request. Returned instead of executing
/// when the client asks for a preview, and attached to a `428` when it does
/// not confirm.
pub fn plan(method: &str, path: &str) -> Value {
    let method = method.to_ascii_uppercase();
    let path = path_without_api_prefix(path).to_string();
    let segments = path
        .trim_matches('/')
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect::<Vec<_>>();

    json!({
        "dry_run": true,
        "effect": "destructive",
        "method": method,
        "path": path,
        "segments": segments,
        "would": format!("{method} {path}"),
        "confirm_required": true,
        "message": "Re-run with `X-Stratus-Confirm: true` to execute this destructive action.",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_are_reads() {
        assert_eq!(classify("GET", "/api/applications"), Effect::Read);
        assert_eq!(classify("HEAD", "/api/health"), Effect::Read);
    }

    #[test]
    fn deletes_are_destructive() {
        assert_eq!(classify("DELETE", "/api/applications/siren"), Effect::Destructive);
        assert_eq!(classify("DELETE", "/api/tokens/7"), Effect::Destructive);
        assert_eq!(classify("delete", "/applications/siren"), Effect::Destructive);
    }

    #[test]
    fn operational_deletes_are_not_destructive() {
        assert_eq!(
            classify("DELETE", "/api/environments/staging/maintenance"),
            Effect::Write
        );
        assert_eq!(classify("DELETE", "/api/environments/staging/canary"), Effect::Write);
    }

    #[test]
    fn destructive_posts_are_destructive() {
        assert_eq!(classify("POST", "/api/previews/prune"), Effect::Destructive);
        assert_eq!(classify("POST", "/api/queues/jobs/purge"), Effect::Destructive);
        assert_eq!(
            classify("POST", "/api/databases/db/backups/3/restore"),
            Effect::Destructive
        );
        assert_eq!(
            classify("POST", "/api/databases/db/promote-replica"),
            Effect::Destructive
        );
        assert_eq!(
            classify("POST", "/api/buckets/b/objects/delete-prefix"),
            Effect::Destructive
        );
    }

    #[test]
    fn ordinary_writes_are_writes() {
        assert_eq!(classify("POST", "/api/applications"), Effect::Write);
        assert_eq!(classify("PATCH", "/api/environments/staging"), Effect::Write);
        assert_eq!(
            classify("POST", "/api/environments/staging/canary/promote"),
            Effect::Write
        );
        assert_eq!(classify("POST", "/api/applications/import"), Effect::Write);
    }

    #[tokio::test]
    async fn tracks_the_request_actor() {
        assert_eq!(actor(), "human");
        assert!(!actor_is_agent());

        with_actor("agent".to_string(), async {
            assert_eq!(actor(), "agent");
            assert!(actor_is_agent());
        })
        .await;
    }

    #[test]
    fn plan_names_the_action() {
        let plan = plan("DELETE", "/api/applications/siren");
        assert_eq!(plan["method"], "DELETE");
        assert_eq!(plan["path"], "/applications/siren");
        assert_eq!(plan["would"], "DELETE /applications/siren");
        assert_eq!(plan["confirm_required"], true);
        assert_eq!(plan["segments"][0], "applications");
    }
}
