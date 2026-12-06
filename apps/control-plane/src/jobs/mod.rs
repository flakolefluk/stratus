//! Queued jobs.
//!
//! The deploy orchestrator will dispatch one job per step:
//! build → deploy commands → health checks → traffic switch → post-deploy.

pub mod deploy;
