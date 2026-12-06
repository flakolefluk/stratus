use laravel::inertia::{self, Props, props};
use laravel::prelude::*;

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, _request: &Request) -> laravel::Result<Props> {
        let csrf_token = laravel::session::csrf_token().unwrap_or_default();

        Ok(props! {
            app_name => laravel::config().app.name.clone(),
            version => env!("CARGO_PKG_VERSION"),
            csrf_token => csrf_token,
        })
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }
}
