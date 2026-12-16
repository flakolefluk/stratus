use laravel::prelude::*;

use crate::models::Application;
use crate::services::build::{BuildPlan, plan_for_runtime};

/// Show the deterministic build plan for an application.
///
/// M1 uses this in the deploy job; exposing it makes the contract debuggable.
pub async fn show(application: Application) -> Json<BuildPlan> {
    Json(plan_for_runtime(
        &application.runtime,
        &application.slug,
        "HEAD",
        &application.slug,
        "stratus-registry:5000",
        None,
        application.build_command_list(),
    ))
}
