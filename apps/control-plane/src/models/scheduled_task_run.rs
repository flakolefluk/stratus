use laravel::model::{create, model};
use laravel::prelude::*;
use laravel::time::Timestamp;

/// One execution of a scheduled maintenance task.
#[model]
pub struct ScheduledTaskRun {
    pub id: i64,
    pub task: String,
    pub status: String,
    pub started_at: Timestamp,
    pub finished_at: Option<Timestamp>,
    pub error: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
