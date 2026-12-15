use laravel::model::{HasMany, model};
use laravel::time::Timestamp;

use crate::models::Membership;

#[model]
pub struct User {
    pub id: i64,
    pub name: String,
    pub email: String,
    #[serde(skip)]
    pub password_hash: Option<String>,
    /// Require an emailed one-time code after the password.
    pub two_factor_enabled: bool,
    /// Bumped to revoke every existing dashboard session.
    pub session_version: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[has_many]
    pub memberships: HasMany<Membership>,
}

impl User {
    /// The next session version after a credential change, revoking every
    /// earlier dashboard session.
    pub fn next_session_version(current: i64) -> i64 {
        current + 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_session_versions_increase_by_one() {
        assert_eq!(User::next_session_version(0), 1);
        assert_eq!(User::next_session_version(2), 3);
    }
}
