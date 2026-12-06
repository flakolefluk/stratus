//! Durable workflows.
//!
//! M1 adds the deploy workflow. M2 adds backups, previews, and credential
//! rotation. Workflow steps must be idempotent; side effects live in
//! `run.step(...)` and are keyed by `{run_id}:{step_name}`.

pub mod deploy;
