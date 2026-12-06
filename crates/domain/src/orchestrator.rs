use crate::deploy::{DeploymentState, TransitionError};

/// Inputs the orchestrator receives from the build service, operator, and
/// health checker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeployEvent {
    Start,
    BuildSucceeded,
    BuildFailed,
    DeployCommandsSucceeded,
    DeployCommandsFailed,
    HealthPassed,
    HealthFailed,
    BeginPostDeploy,
    PostDeploySucceeded,
    PostDeployFailed,
    Cancel,
    Supersede,
}

/// A single deployment run with an auditable state history.
#[derive(Debug, Clone)]
pub struct DeploymentRun {
    state: DeploymentState,
    history: Vec<DeploymentState>,
}

impl Default for DeploymentRun {
    fn default() -> Self {
        Self::new()
    }
}

impl DeploymentRun {
    pub fn new() -> Self {
        Self {
            state: DeploymentState::Queued,
            history: vec![DeploymentState::Queued],
        }
    }

    pub fn state(&self) -> DeploymentState {
        self.state
    }

    pub fn history(&self) -> &[DeploymentState] {
        &self.history
    }

    /// Apply one event, returning the new state or a transition error.
    ///
    /// The live release is never mutated by a failed event: the state only
    /// changes after `DeploymentState::transition` accepts the next state.
    pub fn apply(&mut self, event: DeployEvent) -> Result<DeploymentState, TransitionError> {
        let next = match (self.state, event) {
            (DeploymentState::Queued, DeployEvent::Start) => DeploymentState::Building,
            (DeploymentState::Building, DeployEvent::BuildSucceeded) => DeploymentState::Deploying,
            (DeploymentState::Building, DeployEvent::BuildFailed) => DeploymentState::BuildFailed,
            (DeploymentState::Deploying, DeployEvent::DeployCommandsSucceeded) => DeploymentState::HealthChecking,
            (DeploymentState::Deploying, DeployEvent::DeployCommandsFailed) => DeploymentState::DeployFailed,
            (DeploymentState::HealthChecking, DeployEvent::HealthPassed) => DeploymentState::Live,
            (DeploymentState::HealthChecking, DeployEvent::HealthFailed) => DeploymentState::HealthFailed,
            (DeploymentState::Live, DeployEvent::BeginPostDeploy) => DeploymentState::PostDeploying,
            (DeploymentState::Live, DeployEvent::PostDeploySucceeded) => DeploymentState::Succeeded,
            (DeploymentState::PostDeploying, DeployEvent::PostDeploySucceeded) => DeploymentState::Succeeded,
            (DeploymentState::PostDeploying, DeployEvent::PostDeployFailed) => DeploymentState::PostDeployFailed,
            (DeploymentState::Live, DeployEvent::Supersede) => DeploymentState::Superseded,
            (state, DeployEvent::Cancel) if !state.is_terminal() => DeploymentState::Cancelled,
            (state, event) => {
                return Err(TransitionError {
                    from: state,
                    to: event.expected_state(),
                });
            }
        };

        self.state = self.state.transition(next)?;
        self.history.push(self.state);
        Ok(self.state)
    }
}

impl DeployEvent {
    /// Best-effort state for error reporting. Events are not states, so this is
    /// only used to explain which transition was rejected.
    fn expected_state(self) -> DeploymentState {
        use DeployEvent::*;

        match self {
            Start => DeploymentState::Building,
            BuildSucceeded | DeployCommandsSucceeded | PostDeploySucceeded => DeploymentState::Succeeded,
            BuildFailed => DeploymentState::BuildFailed,
            DeployCommandsFailed => DeploymentState::DeployFailed,
            HealthPassed => DeploymentState::Live,
            HealthFailed => DeploymentState::HealthFailed,
            BeginPostDeploy => DeploymentState::PostDeploying,
            PostDeployFailed => DeploymentState::PostDeployFailed,
            Cancel => DeploymentState::Cancelled,
            Supersede => DeploymentState::Superseded,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn happy_path_with_post_deploy() {
        let mut run = DeploymentRun::new();

        for event in [
            DeployEvent::Start,
            DeployEvent::BuildSucceeded,
            DeployEvent::DeployCommandsSucceeded,
            DeployEvent::HealthPassed,
            DeployEvent::BeginPostDeploy,
            DeployEvent::PostDeploySucceeded,
        ] {
            run.apply(event).expect("happy path");
        }

        assert_eq!(run.state(), DeploymentState::Succeeded);
        assert_eq!(
            run.history(),
            &[
                DeploymentState::Queued,
                DeploymentState::Building,
                DeploymentState::Deploying,
                DeploymentState::HealthChecking,
                DeploymentState::Live,
                DeploymentState::PostDeploying,
                DeploymentState::Succeeded,
            ]
        );
    }

    #[test]
    fn live_can_skip_post_deploy() {
        let mut run = DeploymentRun::new();
        for event in [
            DeployEvent::Start,
            DeployEvent::BuildSucceeded,
            DeployEvent::DeployCommandsSucceeded,
            DeployEvent::HealthPassed,
            DeployEvent::PostDeploySucceeded,
        ] {
            run.apply(event).expect("skip post deploy");
        }

        assert_eq!(run.state(), DeploymentState::Succeeded);
    }

    #[test]
    fn build_failure_is_terminal_and_keeps_old_release() {
        let mut run = DeploymentRun::new();
        run.apply(DeployEvent::Start).unwrap();
        run.apply(DeployEvent::BuildFailed).unwrap();

        assert_eq!(run.state(), DeploymentState::BuildFailed);
        assert!(!run.state().serves_traffic());
        assert!(run.apply(DeployEvent::BuildSucceeded).is_err());
    }

    #[test]
    fn health_failure_happens_before_traffic_switch() {
        let mut run = DeploymentRun::new();
        for event in [
            DeployEvent::Start,
            DeployEvent::BuildSucceeded,
            DeployEvent::DeployCommandsSucceeded,
            DeployEvent::HealthFailed,
        ] {
            run.apply(event).unwrap();
        }

        assert_eq!(run.state(), DeploymentState::HealthFailed);
        assert!(!run.history().contains(&DeploymentState::Live));
    }

    #[test]
    fn cancel_works_only_before_terminal() {
        let mut run = DeploymentRun::new();
        run.apply(DeployEvent::Start).unwrap();
        run.apply(DeployEvent::Cancel).unwrap();
        assert_eq!(run.state(), DeploymentState::Cancelled);
        assert!(run.apply(DeployEvent::Cancel).is_err());
    }

    #[test]
    fn post_deploy_failure_does_not_change_the_live_release() {
        let mut run = DeploymentRun::new();
        for event in [
            DeployEvent::Start,
            DeployEvent::BuildSucceeded,
            DeployEvent::DeployCommandsSucceeded,
            DeployEvent::HealthPassed,
            DeployEvent::BeginPostDeploy,
            DeployEvent::PostDeployFailed,
        ] {
            run.apply(event).unwrap();
        }

        assert_eq!(run.state(), DeploymentState::PostDeployFailed);
        assert!(run.history().contains(&DeploymentState::Live));
        assert!(run.state().serves_traffic());
    }
}
