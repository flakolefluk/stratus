use laravel::model::{HasMany, model};
use laravel::time::Timestamp;

use crate::models::Application;

#[model(route_key = "slug")]
pub struct Organization {
    pub id: i64,
    pub name: String,
    pub slug: String,
    pub max_applications: Option<i32>,
    pub max_environments: Option<i32>,
    pub max_databases: Option<i32>,
    pub max_caches: Option<i32>,
    pub max_queues: Option<i32>,
    pub max_previews: Option<i32>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[has_many]
    pub applications: HasMany<Application>,
}
