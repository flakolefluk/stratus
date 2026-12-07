use laravel::model::model;
use laravel::time::Timestamp;

/// Last time a queue's backlog alert fired.
#[model]
pub struct QueueAlertState {
    pub id: i64,
    pub queue: String,
    pub alerted_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
