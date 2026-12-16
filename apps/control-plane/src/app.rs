use laravel::foundation::ApplicationBuilder;
use laravel::{Application, inertia};

use crate::http::middleware::{HandleInertiaRequests, require_api_token, track_http_metrics};
use crate::routes;

// Touching this file re-expands the `migrations!` macro after adding a
// migration file (Cargo does not track the directory itself). Loop 419 added
// the preview database branch column; loop 421 adds GitHub columns; loop 434
// adds GitLab columns; loop 435 adds Bitbucket; loop 448 adds a per-application
// BuildKit address; loop 491 adds organization custom roles; loop 494 adds
// organization token scope; loop 502 adds custom role permissions; loop 527
// adds login attempt throttling.
laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    init_error_tracking();

    Application::configure()
        .with_logging(|logging, _| {
            if sentry::Hub::current().client().is_some() {
                // The combined layer is the one that turns error events into
                // Sentry events; the new split layers capture transactions or
                // structured logs instead.
                #[allow(deprecated)]
                logging.layer(sentry_tracing::layer());
            }
        })
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_routing(|routing, _| {
            routing.web(routes::web::routes).api(routes::api::routes).health("/up");
        })
        .with_middleware(|middleware, _| {
            middleware.web(|web| {
                web.append(inertia::middleware(HandleInertiaRequests));
                web.prepend(track_http_metrics);
            });
            middleware.api(|api| {
                api.prepend(require_api_token);
                api.append(track_http_metrics);
            });
        })
}

/// Send panics and error-level events to Sentry when `SENTRY_DSN` is set.
///
/// The guard owns the transport thread; it lives for the process, so it is
/// intentionally leaked instead of being dropped after configuration.
fn init_error_tracking() {
    let configured = std::env::var("SENTRY_DSN")
        .ok()
        .is_some_and(|dsn| !dsn.trim().is_empty());

    if configured {
        std::mem::forget(sentry::init(()));
    }
}

pub fn create() -> Application {
    configure().create()
}
