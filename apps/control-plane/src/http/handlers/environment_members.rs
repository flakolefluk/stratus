use laravel::model::{create, update};
use laravel::prelude::*;

use crate::models::{Environment, EnvironmentMember, User};
use crate::services::access::{self, ApplicationRole};

#[laravel::input]
#[validate(anyone)]
pub struct AddEnvironmentMember {
    #[validate(required, max_length(255))]
    user: String,
    #[validate(max_length(16))]
    role: Option<String>,
}

fn rows(members: Vec<EnvironmentMember>, users: Vec<User>) -> Vec<serde_json::Value> {
    members
        .into_iter()
        .map(|member| {
            let user = users.iter().find(|user| user.id == member.user_id);
            serde_json::json!({
                "id": member.id,
                "user_id": member.user_id,
                "role": member.role,
                "user": user,
            })
        })
        .collect()
}

/// List explicit environment grants.
pub async fn index_members(environment: Environment) -> Response {
    if let Err(response) = access::require_environment_members(&environment).await {
        return response;
    }

    let members = match EnvironmentMember::query()
        .filter(EnvironmentMember::environment_id.eq(environment.id))
        .get()
        .await
    {
        Ok(members) => members,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };
    let users = match User::query().get().await {
        Ok(users) => users,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    Json(rows(members, users)).into_response()
}

/// Download explicit environment member grants as CSV.
pub async fn export_members(environment: Environment) -> Response {
    if let Err(response) = access::require_environment_members(&environment).await {
        return response;
    }
    let members = match EnvironmentMember::query()
        .filter(EnvironmentMember::environment_id.eq(environment.id))
        .get()
        .await
    {
        Ok(members) => members,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };
    let users = match User::query().get().await {
        Ok(users) => users,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    let mut csv = String::from("user_id,name,email,role\n");
    for member in members {
        let user = users.iter().find(|user| user.id == member.user_id);
        csv.push_str(&format!(
            "{},{},{},{}\n",
            member.user_id,
            crate::services::exports::csv_field(user.map(|user| user.name.as_str()).unwrap_or_default()),
            crate::services::exports::csv_field(user.map(|user| user.email.as_str()).unwrap_or_default()),
            crate::services::exports::csv_field(&member.role),
        ));
    }

    crate::services::exports::csv_download(csv, &format!("{}-members.csv", environment.slug))
}

/// Grant or update access to one environment.
pub async fn store_member(environment: Environment, Valid(form): Valid<AddEnvironmentMember>) -> Response {
    if let Err(response) = access::require_environment_members(&environment).await {
        return response;
    }

    let role = match form.role.as_deref() {
        Some(value) => match ApplicationRole::parse(value) {
            Some(role) => role,
            None => {
                return (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "role must be viewer, developer, or admin",
                )
                    .into_response();
            }
        },
        None => ApplicationRole::Developer,
    };

    let Some(user) = (match crate::http::handlers::users::resolve_user(&form.user).await {
        Ok(user) => user,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }) else {
        return (StatusCode::NOT_FOUND, "user not found").into_response();
    };

    if let Ok(Some(mut existing)) = EnvironmentMember::query()
        .filter(EnvironmentMember::environment_id.eq(environment.id))
        .filter(EnvironmentMember::user_id.eq(user.id))
        .first()
        .await
    {
        if let Err(error) = update!(existing {
            role: role.as_str().to_string()
        })
        .await
        {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    } else if let Err(error) = create!(EnvironmentMember {
        environment_id: environment.id,
        user_id: user.id,
        role: role.as_str().to_string(),
    })
    .await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    crate::services::audit::record(
        "environment.member_set",
        "environment",
        &environment.slug,
        serde_json::json!({ "user": user.email, "role": role.as_str() }),
    )
    .await;

    Json(serde_json::json!({ "user": user, "role": role.as_str() })).into_response()
}

/// Remove an environment grant.
pub async fn destroy_member(environment: Environment, Params((_, member)): Params<(String, i64)>) -> Response {
    if let Err(response) = access::require_environment_members(&environment).await {
        return response;
    }

    let member = match EnvironmentMember::query()
        .filter(EnvironmentMember::environment_id.eq(environment.id))
        .filter(EnvironmentMember::id.eq(member))
        .first()
        .await
    {
        Ok(Some(member)) => member,
        Ok(None) => return (StatusCode::NOT_FOUND, "environment member not found").into_response(),
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };
    let user_id = member.user_id;

    if let Err(error) = member.delete().await {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    crate::services::audit::record(
        "environment.member_removed",
        "environment",
        &environment.slug,
        serde_json::json!({ "user_id": user_id }),
    )
    .await;

    StatusCode::NO_CONTENT.into_response()
}

pub async fn store_member_web(environment: Environment, Valid(form): Valid<AddEnvironmentMember>) -> Response {
    let slug = environment.slug.clone();
    let response = store_member(environment, Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(&format!("/environments/{slug}")).into_response()
    } else {
        response
    }
}

pub async fn destroy_member_web(environment: Environment, Params((_, member)): Params<(String, i64)>) -> Response {
    let slug = environment.slug.clone();
    let response = destroy_member(environment, Params((String::new(), member))).await;

    if response.status().is_success() {
        Redirect::to(&format!("/environments/{slug}")).into_response()
    } else {
        response
    }
}
