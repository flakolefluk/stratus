use laravel::model::{BelongsTo, HasMany, model};
use laravel::time::Timestamp;

use crate::models::{Environment, Organization};

#[model(route_key = "slug")]
pub struct Application {
    pub id: i64,
    pub organization_id: i64,
    pub name: String,
    pub slug: String,
    pub region: String,
    pub repository: Option<String>,
    pub branch: String,
    pub root_directory: Option<String>,
    pub framework: Option<String>,
    pub runtime: String,
    pub notifications_url: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub organization: BelongsTo<Organization>,
    #[has_many]
    pub environments: HasMany<Environment>,
}
