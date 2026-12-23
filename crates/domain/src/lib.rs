//! Pure domain logic for Stratus.
//!
//! This crate has no external dependencies so it can be tested on a
//! disk-constrained machine and reused by the control plane, operator, CLI,
//! and MCP server.

pub mod autoscale;
pub mod build;
pub mod deploy;
pub mod env;
pub mod external;
pub mod orchestrator;
pub mod preview;
pub mod resources;
pub mod runtime;
pub mod schedule;

pub use autoscale::Runtime;
pub use build::{
    BuildRuntime, BuildSpec, PhpServer, non_secret_build_env, normalize_root_directory, render_dockerfile,
    render_dockerfile_with_base, sensitive_build_env_key,
};
pub use deploy::{DeploymentState, TransitionError};
pub use env::{EnvSource, EnvVar, ResolvedEnv, resolve};
pub use orchestrator::{DeployEvent, DeploymentRun};
pub use resources::{
    database_env_aliases, redis_env_aliases, sync_database_aliases, sync_database_aliases_for_runtime,
    sync_redis_aliases,
};
pub use runtime::RuntimeKind;
pub use schedule::{cron_matches, format_utc, next_cron_occurrence, parse_schedule_list, valid_cron};
