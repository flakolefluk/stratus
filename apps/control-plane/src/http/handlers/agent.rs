use laravel::prelude::*;

/// Plain-text agent discovery document.
pub async fn llms() -> Response {
    let mut response = crate::services::agent_docs::llms_txt().into_response();
    response.headers_mut().insert(
        "content-type",
        "text/plain; charset=utf-8".parse().expect("valid header"),
    );

    response
}
