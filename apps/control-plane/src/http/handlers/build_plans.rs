use laravel::prelude::*;

use crate::models::Application;
use crate::services::build::{BuildPlan, base_image_override, plan_for_runtime};

/// Show the deterministic build plan for an application.
///
/// M1 uses this in the deploy job; exposing it makes the contract debuggable.
pub async fn show(application: Application) -> Json<BuildPlan> {
    let base_image = base_image_override(&application.runtime, |key| std::env::var(key).ok());
    Json(plan_for_runtime(
        &application.runtime,
        &application.slug,
        "HEAD",
        &application.slug,
        "stratus-registry:5000",
        base_image.as_deref(),
        application.build_command_list(),
    ))
}
