use std::fmt;

/// The lifecycle of one deployment attempt.
///
/// Mirrors Laravel Cloud's observable behavior:
/// build → deploy commands → health checks → traffic switch → post-deploy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeploymentState {
    Queued,
    Building,
    BuildFailed,
    Deploying,
    DeployFailed,
    HealthChecking,
    HealthFailed,
    Live,
    PostDeploying,
    Succeeded,
    PostDeployFailed,
    Cancelled,
    Superseded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransitionError {
    pub from: DeploymentState,
    pub to: DeploymentState,
}

impl fmt::Display for TransitionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid deployment transition: {:?} -> {:?}", self.from, self.to)
    }
}

impl std::error::Error for TransitionError {}

impl DeploymentState {
    /// A terminal state never changes again.
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::BuildFailed
                | Self::DeployFailed
                | Self::HealthFailed
                | Self::Succeeded
                | Self::PostDeployFailed
                | Self::Cancelled
                | Self::Superseded
        )
    }

    /// Failure states. `Cancelled` is a failure for the deployment, not for the live release.
    pub fn is_failure(self) -> bool {
        matches!(
            self,
            Self::BuildFailed | Self::DeployFailed | Self::HealthFailed | Self::PostDeployFailed | Self::Cancelled
        )
    }

    /// Only a live release may receive traffic. A failed post-deploy step does
    /// not roll back the release; the app is still serving.
    pub fn serves_traffic(self) -> bool {
        matches!(
            self,
            Self::Live | Self::PostDeploying | Self::Succeeded | Self::PostDeployFailed
        )
    }

    /// Whether the deploy has crossed the traffic-switch boundary.
    pub fn is_live(self) -> bool {
        self.serves_traffic()
    }

    /// Events emitted to deployment webhooks.
    pub fn webhook_event(self) -> Option<&'static str> {
        match self {
            Self::Live => Some("deployment.live"),
            Self::Succeeded => Some("deployment.succeeded"),
            Self::BuildFailed | Self::DeployFailed | Self::HealthFailed | Self::Cancelled => Some("deployment.failed"),
            Self::PostDeployFailed => Some("deployment.post_deploy_failed"),
            _ => None,
        }
    }

    /// Stable string used in the `deployments.status` column and API.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Building => "building",
            Self::BuildFailed => "build_failed",
            Self::Deploying => "deploying",
            Self::DeployFailed => "deploy_failed",
            Self::HealthChecking => "health_checking",
            Self::HealthFailed => "health_failed",
            Self::Live => "live",
            Self::PostDeploying => "post_deploying",
            Self::Succeeded => "succeeded",
            Self::PostDeployFailed => "post_deploy_failed",
            Self::Cancelled => "cancelled",
            Self::Superseded => "superseded",
        }
    }

    /// Parse a persisted status. Unknown values are rejected, never guessed.
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "queued" => Self::Queued,
            "building" => Self::Building,
            "build_failed" => Self::BuildFailed,
            "deploying" => Self::Deploying,
            "deploy_failed" => Self::DeployFailed,
            "health_checking" => Self::HealthChecking,
            "health_failed" => Self::HealthFailed,
            "live" => Self::Live,
            "post_deploying" => Self::PostDeploying,
            "succeeded" => Self::Succeeded,
            "post_deploy_failed" => Self::PostDeployFailed,
            "cancelled" => Self::Cancelled,
            "superseded" => Self::Superseded,
            _ => return None,
        })
    }

    pub fn all() -> [Self; 13] {
        [
            Self::Queued,
            Self::Building,
            Self::BuildFailed,
            Self::Deploying,
            Self::DeployFailed,
            Self::HealthChecking,
            Self::HealthFailed,
            Self::Live,
            Self::PostDeploying,
            Self::Succeeded,
            Self::PostDeployFailed,
            Self::Cancelled,
            Self::Superseded,
        ]
    }

    pub fn can_transition_to(self, next: Self) -> bool {
        use DeploymentState::*;

        match (self, next) {
            (Queued, Building | Cancelled) => true,
            (Building, Deploying | BuildFailed | Cancelled) => true,
            (Deploying, HealthChecking | DeployFailed | Cancelled) => true,
            (HealthChecking, Live | HealthFailed | Cancelled) => true,
            // A release may skip post-deploy entirely.
            (Live, PostDeploying | Succeeded | Superseded) => true,
            (PostDeploying, Succeeded | PostDeployFailed) => true,
            _ => false,
        }
    }

    pub fn transition(self, next: Self) -> Result<Self, TransitionError> {
        if self.can_transition_to(next) {
            Ok(next)
        } else {
            Err(TransitionError { from: self, to: next })
        }
    }

    /// The next happy-path state, if any. Used by the orchestrator and tests.
    pub fn next(self) -> Option<Self> {
        use DeploymentState::*;

        match self {
            Queued => Some(Building),
            Building => Some(Deploying),
            Deploying => Some(HealthChecking),
            HealthChecking => Some(Live),
            Live => Some(PostDeploying),
            PostDeploying => Some(Succeeded),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn happy_path_reaches_succeeded() {
        let mut state = DeploymentState::Queued;
        let path = [
            DeploymentState::Building,
            DeploymentState::Deploying,
            DeploymentState::HealthChecking,
            DeploymentState::Live,
            DeploymentState::PostDeploying,
            DeploymentState::Succeeded,
        ];

        for next in path {
            state = state.transition(next).expect("happy path must be valid");
        }

        assert_eq!(state, DeploymentState::Succeeded);
        assert!(state.is_terminal());
        assert!(state.is_live());
    }

    #[test]
    fn live_can_skip_post_deploy() {
        let state = DeploymentState::HealthChecking
            .transition(DeploymentState::Live)
            .and_then(|s| s.transition(DeploymentState::Succeeded))
            .unwrap();

        assert_eq!(state, DeploymentState::Succeeded);
    }

    #[test]
    fn cannot_switch_traffic_before_health_checks() {
        let error = DeploymentState::Deploying
            .transition(DeploymentState::Live)
            .unwrap_err();

        assert_eq!(error.from, DeploymentState::Deploying);
        assert_eq!(error.to, DeploymentState::Live);
    }

    #[test]
    fn failures_never_serve_traffic_before_the_switch() {
        for state in [
            DeploymentState::BuildFailed,
            DeploymentState::DeployFailed,
            DeploymentState::HealthFailed,
            DeploymentState::Cancelled,
        ] {
            assert!(state.is_terminal());
            assert!(state.is_failure());
            assert!(!state.serves_traffic());
        }
    }

    #[test]
    fn post_deploy_failure_still_serves_the_live_release() {
        let state = DeploymentState::PostDeployFailed;

        assert!(state.is_terminal());
        assert!(state.is_failure());
        assert!(state.serves_traffic());
        assert!(state.is_live());
    }

    #[test]
    fn terminal_states_do_not_transition() {
        for state in [
            DeploymentState::Succeeded,
            DeploymentState::BuildFailed,
            DeploymentState::Cancelled,
            DeploymentState::Superseded,
        ] {
            for next in [DeploymentState::Building, DeploymentState::Live] {
                assert!(!state.can_transition_to(next));
            }
        }
    }

    #[test]
    fn webhook_events_are_exactly_once_per_terminal_state() {
        assert_eq!(DeploymentState::Live.webhook_event(), Some("deployment.live"));
        assert_eq!(DeploymentState::Succeeded.webhook_event(), Some("deployment.succeeded"));
        assert_eq!(
            DeploymentState::PostDeployFailed.webhook_event(),
            Some("deployment.post_deploy_failed")
        );
        assert_eq!(DeploymentState::Building.webhook_event(), None);
    }

    #[test]
    fn status_strings_round_trip() {
        for state in DeploymentState::all() {
            assert_eq!(DeploymentState::parse(state.as_str()), Some(state));
        }
    }

    #[test]
    fn unknown_status_is_rejected() {
        assert_eq!(DeploymentState::parse("done"), None);
        assert_eq!(DeploymentState::parse(""), None);
        assert_eq!(DeploymentState::parse("Queued"), None);
    }
}
