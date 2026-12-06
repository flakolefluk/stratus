//! Deploy orchestration actions.
//!
//! The state machine lives in `stratus-domain` so the operator, CLI, and
//! control plane share one definition of a valid release.

use stratus_domain::{DeploymentState, TransitionError};

pub fn initial_state() -> DeploymentState {
    DeploymentState::Queued
}

pub fn start_build(state: DeploymentState) -> Result<DeploymentState, TransitionError> {
    state.transition(DeploymentState::Building)
}

pub fn build_succeeded(state: DeploymentState) -> Result<DeploymentState, TransitionError> {
    state.transition(DeploymentState::Deploying)
}

pub fn deploy_commands_succeeded(state: DeploymentState) -> Result<DeploymentState, TransitionError> {
    state.transition(DeploymentState::HealthChecking)
}

pub fn health_checks_passed(state: DeploymentState) -> Result<DeploymentState, TransitionError> {
    state.transition(DeploymentState::Live)
}

pub fn post_deploy_succeeded(state: DeploymentState) -> Result<DeploymentState, TransitionError> {
    state.transition(DeploymentState::Succeeded)
}
