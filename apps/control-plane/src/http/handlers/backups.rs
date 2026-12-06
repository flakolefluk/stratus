use laravel::prelude::*;
use serde_json::json;

use crate::services::access::{self, Access};
use crate::services::backups::BackupTarget;

#[laravel::input]
#[validate(anyone)]
pub struct RestoreRequest {
    confirm: bool,
    target: Option<String>,
}

fn namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

pub async fn index(Params(database): Params<String>) -> Response {
    let target = match BackupTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match target.list(&database).await {
        Ok(backups) => Json(backups).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn store(Params(database): Params<String>) -> Response {
    let target = match BackupTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match target.create(&database).await {
        Ok(name) => Json(json!({ "backup": name, "status": "running" })).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Email organizations whose databases have failed or stale backups.
pub async fn alert() -> Response {
    match crate::services::backups::send_alerts().await {
        Ok(sent) => {
            crate::services::audit::record("backup.alerts_sent", "backup", "alerts", json!({ "sent": sent })).await;

            Json(json!({ "sent": sent })).into_response()
        }
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn cleanup(Params(database): Params<String>) -> Response {
    let target = match BackupTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match target.cleanup(&database).await {
        Ok(deleted) => Json(json!({ "database": database, "deleted": deleted })).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn schedule(Params(database): Params<String>) -> Response {
    let target = match BackupTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match target.schedule(&database).await {
        Ok(Some(schedule)) => Json(schedule).into_response(),
        Ok(None) => (StatusCode::NOT_FOUND, "no backup schedule for this database").into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Restore a dump into a scratch database and verify it.
pub async fn verify(Params((database, backup)): Params<(String, String)>) -> Response {
    let target = match BackupTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match target.verify(&database, &backup).await {
        Ok(result) => Json(result).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Verify from the dashboard, then return to the backups page.
pub async fn verify_web(Params((database, backup)): Params<(String, String)>) -> Response {
    let response = verify(Params((database.clone(), backup))).await;

    if response.status().is_success() {
        Redirect::to(&format!("/databases/{database}/backups")).into_response()
    } else {
        response
    }
}

pub async fn download(Params((database, backup)): Params<(String, String)>) -> Response {
    let target = match BackupTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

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
    if !form.confirm {
        return (StatusCode::BAD_REQUEST, "restore requires confirm: true").into_response();
    }

    let target = match BackupTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match target.restore(&database, &backup, form.target.as_deref()).await {
        Ok(name) => Json(json!({ "restore": name, "status": "running" })).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Delete a backup from the dashboard, then return to the list.
pub async fn destroy_web(Params((database, backup)): Params<(String, String)>) -> Response {
    let response = destroy(Params((database.clone(), backup))).await;

    if response.status().is_success() {
        Redirect::to(&format!("/databases/{database}/backups")).into_response()
    } else {
        response
    }
}

pub async fn destroy(Params((_database, backup)): Params<(String, String)>) -> Response {
    let target = match BackupTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match target.delete(&backup).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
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

    let target = match BackupTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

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
        Redirect::to(&format!("/databases/{database}/backups")).into_response()
    } else {
        response
    }
}
