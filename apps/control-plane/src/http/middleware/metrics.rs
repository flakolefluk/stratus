use laravel::http::{Next, Request, Response, middleware};

/// Count requests, status classes, duration, and in-flight requests.
#[middleware]
pub async fn track_http_metrics(request: Request, next: Next) -> laravel::Result<Response> {
    let started = crate::services::http_metrics::begin();
    let response = next.run(request).await;
    crate::services::http_metrics::finish(started, response.status().as_u16());
    Ok(response)
}
