use laravel::prelude::*;
use serde_json::json;

use crate::models::Application;
use crate::services::access::{self, Access};
use crate::services::quotas;

#[laravel::input]
#[validate(anyone)]
pub struct RestoreRequest {
    confirm: bool,
    target: Option<String>,
}

/// Resolve the cluster and namespace that hold a database's backups.
async fn backup_scope(database: &str) -> Result<crate::services::clusters::ResourceScope, Response> {
    match crate::services::clusters::locate_resource("Database", "databases", database).await {
        Ok(Some(located)) => {
            let mysql = located
                .object
                .pointer("/spec/engine")
                .and_then(|engine| engine.as_str())
                .is_some_and(|engine| engine.eq_ignore_ascii_case("mysql"));
            if mysql {
                return Err((
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "backups are not available for bundled MySQL yet",
                )
                    .into_response());
            }

            Ok(located.scope)
        }
        Ok(None) => Err((StatusCode::NOT_FOUND, "database not found").into_response()),
        Err(error) => Err((StatusCode::SERVICE_UNAVAILABLE, error).into_response()),
    }
}

pub async fn index(Params(database): Params<String>) -> Response {
    if let Err(response) = access::require_resource("Database", "databases", &database, Access::View).await {
        return response;
    }
    let scope = match backup_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let target = scope.backups();

    match target.list(&database).await {
        Ok(backups) => Json(backups).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Download a database's backups as CSV.
pub async fn export(Params(database): Params<String>) -> Response {
    if let Err(response) = access::require_resource("Database", "databases", &database, Access::View).await {
        return response;
    }
    let scope = match backup_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let target = scope.backups();
    let backups = match target.list(&database).await {
        Ok(backups) => backups,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    let mut csv = String::from("name,status,started_at\n");
    for backup in backups {
        csv.push_str(&format!(
            "{},{},{}\n",
            crate::services::exports::csv_field(backup["name"].as_str().unwrap_or_default()),
            crate::services::exports::csv_field(backup["status"].as_str().unwrap_or_default()),
            crate::services::exports::csv_field(backup["started_at"].as_str().unwrap_or_default()),
        ));
    }

    crate::services::exports::csv_download(csv, &format!("{database}-backups.csv"))
}

pub async fn store(Params(database): Params<String>) -> Response {
    if let Err(response) = access::require_resource("Database", "databases", &database, Access::Write).await {
        return response;
    }
    let scope = match backup_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let target = scope.backups();

    match target.create(&database).await {
        Ok(name) => Json(json!({ "backup": name, "status": "running" })).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Email organizations whose databases have failed or stale backups.
pub async fn alert() -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }

    match crate::services::backups::send_alerts().await {
        Ok(sent) => {
            crate::services::audit::record("backup.alerts_sent", "backup", "alerts", json!({ "sent": sent })).await;

            Json(json!({ "sent": sent })).into_response()
        }
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn cleanup(Params(database): Params<String>) -> Response {
    if let Err(response) = access::require_resource("Database", "databases", &database, Access::Write).await {
        return response;
    }
    let scope = match backup_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let target = scope.backups();

    match target.cleanup(&database).await {
        Ok(deleted) => Json(json!({ "database": database, "deleted": deleted })).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn schedule(Params(database): Params<String>) -> Response {
    if let Err(response) = access::require_resource("Database", "databases", &database, Access::View).await {
        return response;
    }
    let scope = match backup_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let target = scope.backups();

    match target.schedule(&database).await {
        Ok(Some(schedule)) => Json(schedule).into_response(),
        Ok(None) => (StatusCode::NOT_FOUND, "no backup schedule for this database").into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Restore a dump into a scratch database and verify it.
pub async fn verify(Params((database, backup)): Params<(String, String)>) -> Response {
    if let Err(response) = access::require_resource("Database", "databases", &database, Access::Write).await {
        return response;
    }
    let scope = match backup_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let target = scope.backups();

    match target.verify(&database, &backup).await {
        Ok(result) => Json(result).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Verify from the dashboard, then return to the backups page.
pub async fn verify_web(Params((database, backup)): Params<(String, String)>) -> Response {
    let response = verify(Params((database.clone(), backup))).await;

    if response.status().is_success() {
        Redirect::to(format!("/databases/{database}/backups")).into_response()
    } else {
        response
    }
}

pub async fn download(Params((database, backup)): Params<(String, String)>) -> Response {
    if let Err(response) = access::require_resource("Database", "databases", &database, Access::View).await {
        return response;
    }
    let scope = match backup_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let target = scope.backups();

    match target.download(&database, &backup).await {
        Ok(bytes) => {
            let mut response = (StatusCode::OK, bytes).into_response();
            let headers = response.headers_mut();
            headers.insert("content-type", "application/sql".parse().expect("valid header"));
            headers.insert(
                "content-disposition",
                format!("attachment; filename=\"{backup}.sql\"")
                    .parse()
                    .expect("valid header"),
            );
            response
        }
        Err(error) if error.contains("not found") || error.contains("does not belong") => {
            (StatusCode::NOT_FOUND, error).into_response()
        }
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn restore(
    Params((database, backup)): Params<(String, String)>,
    Valid(form): Valid<RestoreRequest>,
) -> Response {
    if let Err(response) = access::require_resource("Database", "databases", &database, Access::Write).await {
        return response;
    }
    let scope = match backup_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    if !form.confirm {
        return (StatusCode::BAD_REQUEST, "restore requires confirm: true").into_response();
    }

    let target = scope.backups();

    match target.restore(&database, &backup, form.target.as_deref()).await {
        Ok(name) => Json(json!({ "restore": name, "status": "running" })).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Delete a backup from the dashboard, then return to the list.
pub async fn destroy_web(Params((database, backup)): Params<(String, String)>) -> Response {
    let response = destroy(Params((database.clone(), backup))).await;

    if response.status().is_success() {
        Redirect::to(format!("/databases/{database}/backups")).into_response()
    } else {
        response
    }
}

pub async fn destroy(Params((database, backup)): Params<(String, String)>) -> Response {
    if let Err(response) = access::require_resource("Database", "databases", &database, Access::Write).await {
        return response;
    }
    let scope = match backup_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };

    let target = scope.backups();

    match target.delete(&backup).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct CloneBackup {
    /// Name of the new managed database.
    #[validate(required, max_length(63))]
    name: String,
    #[validate(min_value(1))]
    storage_gb: Option<u32>,
    /// Must be true; creates a database and restores this dump into it.
    confirm: bool,
}

/// Create a new managed database from a finished backup.
pub async fn clone(Params((database, backup)): Params<(String, String)>, Valid(form): Valid<CloneBackup>) -> Response {
    if !form.confirm {
        return (StatusCode::UNPROCESSABLE_ENTITY, "confirm must be true").into_response();
    }

    let name = form.name.trim().to_string();
    if !valid_database_name(&name) {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "name must be lowercase letters, digits, or hyphens (max 63, no leading/trailing hyphen)",
        )
            .into_response();
    }

    let scope = match backup_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let resources = scope.resources();
    let source = match resources.get("Database", "databases", &database).await {
        Ok(Some(source)) => source,
        Ok(None) => return (StatusCode::NOT_FOUND, "database not found").into_response(),
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    let slug = source
        .pointer("/spec/application")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string();
    let application = match Application::query()
        .filter(Application::slug.eq(slug.clone()))
        .first()
        .await
    {
        Ok(Some(application)) => application,
        Ok(None) => return (StatusCode::NOT_FOUND, "application not found").into_response(),
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    if let Err(response) = access::require_application(&application, Access::Write).await {
        return response;
    }
    let scope = match backup_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    if let Err(error) = quotas::enforce_resources(&application, "Database").await {
        return (StatusCode::CONFLICT, error).into_response();
    }
    if let Err(error) = quotas::enforce_usage(&application, quotas::UsageKind::Database).await {
        return (StatusCode::CONFLICT, error).into_response();
    }

    match resources.get("Database", "databases", &name).await {
        Ok(Some(_)) => return (StatusCode::CONFLICT, format!("database {name} already exists")).into_response(),
        Ok(None) => {}
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }

    let backups = scope.backups();
    if let Err(error) = backups.ready(&backup).await {
        return (StatusCode::CONFLICT, error).into_response();
    }

    let storage = form.storage_gb.unwrap_or_else(|| {
        source
            .pointer("/spec/storageGb")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(1) as u32
    });
    let spec = json!({
        "application": slug,
        "engine": source.pointer("/spec/engine").and_then(serde_json::Value::as_str).unwrap_or("postgres"),
        "version": source.pointer("/spec/version").and_then(serde_json::Value::as_str).unwrap_or("17"),
        "storageGb": storage,
        "extensions": source.pointer("/spec/extensions").cloned().unwrap_or_else(|| json!([])),
    });

    if let Err(error) = resources.apply("Database", "databases", &name, spec).await {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    match backups.restore(&database, &backup, Some(&name)).await {
        Ok(job) => {
            crate::services::audit::record(
                "database.cloned",
                "database",
                &name,
                json!({ "source": database, "backup": backup, "restore": job }),
            )
            .await;

            Json(json!({
                "clone": name,
                "source": database,
                "backup": backup,
                "restore": job,
                "status": "running",
            }))
            .into_response()
        }
        Err(error) => {
            let _ = resources.delete("Database", "databases", &name).await;
            (StatusCode::SERVICE_UNAVAILABLE, error).into_response()
        }
    }
}

pub async fn clone_web(
    Params((database, backup)): Params<(String, String)>,
    Valid(form): Valid<CloneBackup>,
) -> Response {
    let response = clone(Params((database.clone(), backup)), Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(format!("/databases/{database}/backups")).into_response()
    } else {
        response
    }
}

pub fn valid_database_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 63
        && !name.starts_with('-')
        && !name.ends_with('-')
        && name
            .chars()
            .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-')
}

#[laravel::input]
#[validate(anyone)]
pub struct UploadBackup {
    #[validate(required, max_length(63))]
    bucket: String,
}

pub async fn upload(
    Params((database, backup)): Params<(String, String)>,
    Valid(form): Valid<UploadBackup>,
) -> Response {
    if let Err(response) = access::require_resource("Database", "databases", &database, Access::Write).await {
        return response;
    }
    let scope = match backup_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };

    let target = scope.backups();

    match target.upload(&database, &backup, &form.bucket).await {
        Ok(key) => Json(json!({ "backup": backup, "bucket": form.bucket, "key": key })).into_response(),
        Err(error) => (StatusCode::BAD_GATEWAY, error).into_response(),
    }
}

pub async fn upload_web(
    Params((database, backup)): Params<(String, String)>,
    Valid(form): Valid<UploadBackup>,
) -> Response {
    let response = upload(Params((database.clone(), backup)), Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(format!("/databases/{database}/backups")).into_response()
    } else {
        response
    }
}

#[cfg(test)]
mod clone_tests {
    use super::valid_database_name;

    #[test]
    fn validates_clone_names() {
        assert!(valid_database_name("siren-db-clone"));
        assert!(valid_database_name("db2"));
        assert!(!valid_database_name(""));
        assert!(!valid_database_name("Siren"));
        assert!(!valid_database_name("-db"));
        assert!(!valid_database_name("db-"));
        assert!(!valid_database_name("db_name"));
        assert!(!valid_database_name(&"a".repeat(64)));
    }
}
