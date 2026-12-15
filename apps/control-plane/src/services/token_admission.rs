//! Atomic API token admission: budget, organization budget, and rate window.
//!
//! Token counters are read-modify-write state shared by every concurrent
//! request for the same credential. Locking the token row (and organization
//! row when it has an API budget) inside one transaction keeps concurrent
//! requests from losing increments or slipping past a budget limit.

use laravel::model::update;
use laravel::time::Timestamp;

use crate::models::{ApiToken, Organization};
use crate::services::{api_rate_limit, budgets, tokens};

pub struct OrgAlert {
    pub organization: Organization,
    pub used: i64,
    pub limit: i64,
}

pub enum Admission {
    Unauthorized,
    BudgetExhausted {
        limit: i64,
        used: i64,
    },
    OrganizationBudgetExhausted {
        limit: i64,
        used: i64,
        started: Option<Timestamp>,
    },
    RateLimited {
        limit: i64,
        retry_after: i64,
        alert: Option<Box<OrgAlert>>,
    },
    Admitted {
        token: Box<ApiToken>,
        limit: i64,
        count: Option<i32>,
        alert: Option<Box<OrgAlert>>,
    },
}

pub async fn admit(token_id: i64, ip: Option<String>, client: Option<String>) -> laravel::Result<Admission> {
    laravel::db::transaction(async |_| {
        let Some(mut token) = ApiToken::query()
            .filter(ApiToken::id.eq(token_id))
            .lock_for_update()
            .first()
            .await?
        else {
            return Ok(Admission::Unauthorized);
        };

        if tokens::budget_exhausted(token.budget_requests, token.budget_used) {
            return Ok(Admission::BudgetExhausted {
                limit: token.budget_requests.unwrap_or(0),
                used: token.budget_used.unwrap_or(0),
            });
        }

        let mut alert = None;
        if let Some(organization_id) = token.organization_id
            && let Some(mut organization) = Organization::query()
                .filter(Organization::id.eq(organization_id))
                .lock_for_update()
                .first()
                .await?
            && let Some(limit) = organization.api_request_budget
        {
            let now: Timestamp = laravel::now().into();
            let (used, started) = if budgets::window_expired(organization.api_requests_window_started_at.as_ref(), &now)
            {
                (0, Some(now))
            } else {
                (
                    organization.api_requests_used.unwrap_or(0),
                    organization.api_requests_window_started_at,
                )
            };

            if used >= limit {
                return Ok(Admission::OrganizationBudgetExhausted { limit, used, started });
            }

            update!(organization {
                api_requests_used: Some(used + 1),
                api_requests_window_started_at: started
            })
            .await?;
            alert = Some(OrgAlert {
                organization,
                used: used + 1,
                limit,
            });
        }

        let used_at = laravel::now();
        let limit = api_rate_limit::effective_limit(token.rate_limit_per_minute);
        let slot = (limit > 0).then(|| {
            api_rate_limit::take_slot(
                api_rate_limit::unix_now(),
                token.window_started_at,
                token.window_count,
                limit,
            )
        });

        if let Some((start, count, Some(retry_after))) = slot {
            update!(token {
                window_started_at: Some(start),
                window_count: Some(count)
            })
            .await?;

            return Ok(Admission::RateLimited {
                limit,
                retry_after,
                alert: alert.map(Box::new),
            });
        }

        let window = slot.map(|(start, count, _)| (start, count));
        update!(token {
            last_used_at: Some(used_at),
            last_used_ip: ip,
            last_used_client: client,
            window_started_at: window.map(|(start, _)| start),
            window_count: window.map(|(_, count)| count),
            budget_used: Some(token.budget_used.unwrap_or(0) + 1)
        })
        .await?;

        Ok(Admission::Admitted {
            token: Box::new(token),
            limit,
            count: window.map(|(_, count)| count),
            alert: alert.map(Box::new),
        })
    })
    .await
}
