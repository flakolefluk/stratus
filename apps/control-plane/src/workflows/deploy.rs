//! The deploy workflow.
//!
//! Kept as a stub until the operator and build service expose their gRPC/CRD
//! contracts. The steps are intentionally explicit so the M1 implementation is
//! a fill-in, not a redesign.

pub const STEPS: &[&str] = &[
    "resolve_commit",
    "build_image",
    "run_deploy_commands",
    "roll_out",
    "await_readiness",
    "switch_traffic",
    "run_post_deploy",
];
