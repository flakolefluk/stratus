use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct RouteAlertState {
    pub id: i64,
    pub host: String,
    pub kind: String,
    pub last_value: i64,
    pub alerted_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
