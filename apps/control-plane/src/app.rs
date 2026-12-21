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
// adds login attempt throttling; loop 857 adds preview build fields.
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
            if let Some(hosts) = trusted_hosts() {
                middleware.trust_hosts(hosts);
            }
            middleware.web(|web| {
                web.append(inertia::middleware(HandleInertiaRequests));
                web.prepend(track_http_metrics);
            });
            middleware.api(|api| {
                api.prepend(require_api_token);
                api.append(track_http_metrics);
            });
        })
        .booted(async |_| {
            // `booted` also runs for CLI commands (`schedule:run` is spawned
            // every minute by the scheduler sidecar), so startup recovery and
            // the boot certificate backfill only belong to the bare HTTP
            // server invocation.
            let server_process = std::env::args().nth(1).is_none();
            if server_process {
                // A control plane restart abandons in-flight deploy tasks;
                // cancel those rows and clean their build Jobs before the
                // scheduler's next five-minute tick. Tests/dev without API
                // auth skip this.
                if std::env::var("STRATUS_AUTH_REQUIRED").is_ok_and(|value| value == "true" || value == "1") {
                    laravel::task::spawn(async {
                        if let Err(error) = crate::console::maintenance::recover_abandoned_on_startup().await {
                            tracing::warn!(%error, "startup deployment recovery failed");
                        }
                    });
                }
                crate::services::certificates::kick_backfill();
            }
            Ok(())
        })
}

/// Hosts trusted for absolute URL generation, extending the default `APP_URL`
/// host with `STRATUS_TRUSTED_HOSTS` (comma-separated hostnames/patterns).
///
/// In-cluster clients such as the chart-managed MCP server call the control
/// plane by Service DNS name, which must be explicitly trusted when the public
/// `APP_URL` is a different domain. Returns `None` to keep the framework default
/// (`APP_URL` host and its subdomains) when nothing is configured.
fn trusted_hosts() -> Option<Vec<String>> {
    let configured = std::env::var("STRATUS_TRUSTED_HOSTS").unwrap_or_default();
    let extra: Vec<String> = configured
        .split(',')
        .map(str::trim)
        .filter(|host| !host.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    if extra.is_empty() {
        return None;
    }

    let mut hosts = Vec::new();
    if let Ok(app_url) = std::env::var("APP_URL")
        && let Some(host) = url_host(&app_url)
    {
        hosts.push(host.to_ascii_lowercase());
        hosts.push(format!("*.{}", host.to_ascii_lowercase()));
    }
    hosts.extend(extra);
    Some(hosts)
}

/// Extract the hostname from an absolute URL, ignoring scheme, port, and path.
fn url_host(url: &str) -> Option<String> {
    let rest = url.split_once("://").map_or(url, |(_, after)| after);
    let authority = rest.split('/').next()?;
    let host = if let Some(bracketed) = authority.strip_prefix('[') {
        bracketed.split(']').next()?
    } else {
        authority.split(':').next()?
    };

    (!host.is_empty()).then(|| host.to_string())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_hosts_from_absolute_urls() {
        assert_eq!(
            url_host("https://console.apps.example.com").as_deref(),
            Some("console.apps.example.com")
        );
        assert_eq!(url_host("http://127.0.0.1:8000/path").as_deref(), Some("127.0.0.1"));
        assert_eq!(url_host("https://[::1]:8000").as_deref(), Some("::1"));
        assert_eq!(url_host(""), None);
    }
}
