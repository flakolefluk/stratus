use laravel::model::{BelongsTo, HasMany, model};
use laravel::time::Timestamp;

use crate::models::{Application, Deployment, Domain};

#[model(route_key = "slug")]
pub struct Environment {
    pub id: i64,
    pub application_id: i64,
    pub name: String,
    pub slug: String,
    pub branch: String,
    pub status: String,
    pub settings: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub application: BelongsTo<Application>,
    #[has_many]
    pub deployments: HasMany<Deployment>,
    #[has_many]
    pub domains: HasMany<Domain>,
}
