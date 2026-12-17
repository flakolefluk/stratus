use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::json;

use crate::models::{Application, Environment};
use crate::services::access::{self, Access};
use crate::services::commands::CommandTarget;
use crate::services::environments::EnvironmentTarget;

#[laravel::input]
#[validate(anyone)]
pub struct StoreCommand {
    /// Shell command, e.g. `./app migrate --force`.
    #[validate(required, max_length(2048))]
    command: String,
}

pub async fn store(environment: Environment, Valid(form): Valid<StoreCommand>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    let target = match EnvironmentTarget::for_environment(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };
    let spec = match target.spec(&environment.slug).await {
        Ok(spec) => spec,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    let commands = match CommandTarget::for_environment(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match commands.run(&environment.slug, &spec, form.command.trim()).await {
        Ok(name) => Json(json!({
            "name": name,
            "environment": environment.slug,
            "status": "queued",
        }))
        .into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Run the application's `schedule:list` and return the Job that prints it.
pub async fn schedule(environment: Environment) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    let target = match EnvironmentTarget::for_environment(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };
    let spec = match target.spec(&environment.slug).await {
        Ok(spec) => spec,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    let application = match Application::find_or_fail(environment.application_id).await {
        Ok(application) => application,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };
    let command =
        crate::services::runtime_commands::schedule_list_command(&application.runtime, &spec, &application.slug);
    let commands = match CommandTarget::for_environment(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match commands.run(&environment.slug, &spec, &command).await {
        Ok(name) => Json(json!({
            "name": name,
            "environment": environment.slug,
            "command": command,
            "status": "queued",
        }))
        .into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn schedule_web(environment: Environment) -> Response {
    let slug = environment.slug.clone();
    let response = schedule(environment).await;

    if response.status().is_success() {
        Redirect::to(format!("/environments/{slug}")).into_response()
    } else {
        response
    }
}

pub async fn index_json(environment: Environment) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }

    let commands = match CommandTarget::for_environment(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match commands.list(&environment.slug).await {
        Ok(commands) => Json(commands).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn logs(environment: Environment, Params((_, name)): Params<(String, String)>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }

    let commands = match CommandTarget::for_environment(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match commands.logs(&environment.slug, &name).await {
        Ok(logs) => logs.into_response(),
        Err(error) => (StatusCode::NOT_FOUND, error).into_response(),
    }
}

pub async fn destroy(environment: Environment, Params((_, name)): Params<(String, String)>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    let commands = match CommandTarget::for_environment(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match commands.delete(&environment.slug, &name).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn store_web(environment: Environment, Valid(form): Valid<StoreCommand>) -> Response {
    let slug = environment.slug.clone();
    let response = store(environment, Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(format!("/environments/{slug}")).into_response()
    } else {
        response
    }
}

pub async fn logs_page(environment: Environment, Params((_, name)): Params<(String, String)>) -> laravel::Result<Page> {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return Err(laravel::abort_with(
            response.status(),
            "you do not have access to this environment",
        ));
    }

    let logs = match CommandTarget::for_environment(&environment).await {
        Ok(target) => target
            .logs(&environment.slug, &name)
            .await
            .unwrap_or_else(|error| format!("No logs: {error}")),
        Err(error) => format!("No logs: {error}"),
    };

    Ok(inertia::render(
        "Environments/CommandLogs",
        props! { environment => environment, name => name, logs => logs },
    ))
}

pub async fn destroy_web(environment: Environment, Params((_, name)): Params<(String, String)>) -> Response {
    let slug = environment.slug.clone();
    let response = destroy(environment, Params((slug.clone(), name))).await;

    if response.status().is_success() {
        Redirect::to(format!("/environments/{slug}")).into_response()
    } else {
        response
    }
}
