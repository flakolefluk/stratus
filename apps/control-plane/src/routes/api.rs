use laravel::http::middleware::Timeout;
use laravel::prelude::*;
use laravel::time::ToSpan;

use crate::http::handlers::{
    applications, approvals, audit_logs, audit_subscriptions, backups, bitbucket, buckets, build_plans, caches, canary,
    clusters, commands, custom_roles, database_users, databases, deploy, deploy_hooks, deployments, domains,
    environment_members, environments, failed_jobs, github, gitlab, health, importers, invitations, maintenance,
    memberships, metrics, notifications, ops, organizations, previews, queues, registry, resource_grants, reverb,
    routes, scheduled_runs, search, tokens, usage, users,
};

pub fn routes(route: &mut Router) {
    route.get("/clusters", clusters::index_json);
    route.post("/clusters", clusters::store);
    route.delete("/clusters/{cluster}", clusters::destroy);
    route.get("/clusters/{cluster}/health", clusters::health);

    route.get("/applications", applications::index_json);
    route.post("/applications", applications::store);
    route.get("/applications/export", applications::export_applications);
    route.post("/applications/import", applications::import);
    route.post("/applications/import/preview", applications::import_preview);
    route.get("/metrics", metrics::index);
    route.post("/metrics/prune", metrics::prune);
    route.get("/routes", routes::index_json);
    route.get("/routes/export", routes::export);
    route.get("/certificates/export", routes::export_certificates);
    route.get("/routes/{host}/activity.csv", routes::host_activity_csv);
    route.get("/search", search::index_json);
    route.get("/routes/traffic/export", routes::traffic_export);
    route.get("/routes/wakes", routes::wakes);
    route.post("/routes/sample", routes::sample);
    route.post("/routes/alerts", routes::alerts);
    route.get("/routes/alerts/history", routes::alerts_history);
    route.get("/routes/alerts/states", routes::alert_states);
    route.delete("/routes/alerts/states", routes::clear_all_alert_states);
    route.delete("/routes/alerts/states/{host}", routes::clear_alert_state);
    route.post("/certificates/alerts", domains::alerts);
    route
        .post("/routes/{host}/issue", routes::issue_certificate)
        .middleware(Timeout::after(2.minutes()));
    route.delete("/routes/{host}/certificate", routes::remove_certificate);
    route.get("/scheduled-runs", scheduled_runs::index_json);
    route.get("/scheduled-runs/export", scheduled_runs::export);
    route.get(
        "/scheduled-runs/retention-preview",
        scheduled_runs::retention_preview_json,
    );
    route.post("/scheduled-runs/{task}/run", scheduled_runs::run);
    route.get("/health", health::health);
    route.post("/health/alerts", environments::health_alerts);
    route.get("/usage", usage::index);
    route.get("/usage/export", usage::export);
    route.get("/resources/{kind}/{name}/grants", resource_grants::index);
    route.post("/resources/{kind}/{name}/grants", resource_grants::store);
    route.delete("/resources/{kind}/{name}/grants/{grant}", resource_grants::destroy);
    route.get("/usage/current", usage::live);
    route.get("/usage/api", usage::api_index);
    route.get("/usage/api/export", usage::api_export);
    route.get("/usage/environments", usage::environment_index);
    route.get("/usage/environments/export", usage::environment_export);
    route.get("/usage/api/spikes", usage::api_spikes);
    route.get("/usage/api/spikes/export", usage::api_spikes_export);
    route.get("/usage/api/series/export", usage::api_series_export);
    route.get("/usage/api/series", usage::api_series);
    route.get("/audit-logs", audit_logs::index);
    route.get("/notifications", notifications::index_json);
    route.get("/audit-logs/export", audit_logs::export);
    route.post("/audit-logs/prune", audit_logs::prune);
    route.post("/audit-logs/checkpoint", audit_logs::checkpoint);
    route.get("/audit-logs/verify", audit_logs::verify);
    route.post("/usage/alerts", usage::alerts);
    route.post("/usage/digest", usage::digest);

    route.get("/maintenance", ops::status);
    route.post("/maintenance/log-sink", ops::log_sink_run);
    route.post("/maintenance/log-sink/prune", ops::log_sink_prune);
    route.post("/maintenance/build-cache/prune", ops::build_cache_prune);
    route.post("/maintenance/secrets/reseal", ops::secrets_reseal);

    route.get("/organizations", organizations::index_json);
    route.post("/organizations", organizations::store);
    route.get("/organizations/export", organizations::export_organizations);
    route.get("/organizations/{organization}", organizations::show_json);
    route.get("/organizations/{organization}/overview", organizations::overview);
    route.get("/organizations/{organization}/roles", custom_roles::index_json);
    route.post("/organizations/{organization}/roles", custom_roles::store);
    route.patch(
        "/organizations/{organization}/roles/{role}",
        custom_roles::update_permissions,
    );
    route.delete("/organizations/{organization}/roles/{role}", custom_roles::destroy);
    route.get("/organizations/{organization}/secrets", organizations::index_secrets);
    route.put("/organizations/{organization}/secrets", organizations::update_secrets);
    route.delete(
        "/organizations/{organization}/secrets/{key}",
        organizations::destroy_secret,
    );
    route.get(
        "/organizations/{organization}/activity.csv",
        crate::http::handlers::dashboard::organization_activity_csv,
    );
    route.get("/organizations/{organization}/github", github::status);
    route.put("/organizations/{organization}/github", github::connect);
    route.delete("/organizations/{organization}/github", github::disconnect);
    route.get(
        "/organizations/{organization}/github/repositories",
        github::repositories,
    );
    route.get("/organizations/{organization}/github/branches", github::branches);
    route.get("/organizations/{organization}/github/detection", github::detection);
    route.get("/organizations/{organization}/gitlab", gitlab::status);
    route.put("/organizations/{organization}/gitlab", gitlab::connect);
    route.delete("/organizations/{organization}/gitlab", gitlab::disconnect);
    route.get("/organizations/{organization}/gitlab/projects", gitlab::projects);
    route.get("/organizations/{organization}/gitlab/branches", gitlab::branches);
    route.get("/organizations/{organization}/bitbucket", bitbucket::status);
    route.put("/organizations/{organization}/bitbucket", bitbucket::connect);
    route.delete("/organizations/{organization}/bitbucket", bitbucket::disconnect);
    route.get(
        "/organizations/{organization}/bitbucket/repositories",
        bitbucket::repositories,
    );
    route.get("/organizations/{organization}/bitbucket/branches", bitbucket::branches);
    route.post(
        "/organizations/{organization}/importers/forge/preview",
        importers::forge_preview,
    );
    route.post(
        "/organizations/{organization}/importers/forge/import",
        importers::forge_import,
    );
    route.post(
        "/organizations/{organization}/importers/heroku/preview",
        importers::heroku_preview,
    );
    route.post(
        "/organizations/{organization}/importers/heroku/import",
        importers::heroku_import,
    );
    route.post(
        "/organizations/{organization}/importers/laravel-cloud/preview",
        importers::cloud_preview,
    );
    route.post(
        "/organizations/{organization}/importers/laravel-cloud/import",
        importers::cloud_import,
    );
    route.patch("/organizations/{organization}", organizations::update);
    route.post(
        "/organizations/{organization}/webhook-test",
        organizations::webhook_test,
    );
    route.delete("/organizations/{organization}", organizations::destroy);

    route.get("/users", users::index_json);
    route.get("/users/export", users::export);
    route.post("/users", users::store);
    route.get("/users/{user}", users::show);
    route.patch("/users/{user}", users::update);
    route.delete("/users/{user}", users::destroy);
    route.get("/organizations/{organization}/members", memberships::index_json);
    route.get(
        "/organizations/{organization}/members/export",
        memberships::export_members,
    );
    route.get("/organizations/{organization}/invitations", invitations::index_json);
    route.get("/organizations/{organization}/invitations/export", invitations::export);
    route.get(
        "/organizations/{organization}/audit-subscriptions",
        audit_subscriptions::index,
    );
    route.post(
        "/organizations/{organization}/audit-subscriptions",
        audit_subscriptions::store,
    );
    route.patch(
        "/organizations/{organization}/audit-subscriptions/{subscription}",
        audit_subscriptions::update,
    );
    route.delete(
        "/organizations/{organization}/audit-subscriptions/{subscription}",
        audit_subscriptions::destroy,
    );
    route.get(
        "/organizations/{organization}/audit-subscriptions/{subscription}/deliveries",
        audit_subscriptions::deliveries,
    );
    route.get(
        "/organizations/{organization}/audit-deliveries/export",
        audit_subscriptions::deliveries_export,
    );
    route.post(
        "/organizations/{organization}/audit-subscriptions/{subscription}/test",
        audit_subscriptions::test,
    );
    route.post(
        "/organizations/{organization}/audit-subscriptions/{subscription}/dispatch",
        audit_subscriptions::dispatch,
    );
    route.post(
        "/organizations/{organization}/audit-subscriptions/{subscription}/redeliver",
        audit_subscriptions::redeliver,
    );
    route.post("/organizations/{organization}/invitations", invitations::store);
    route.delete(
        "/organizations/{organization}/invitations/{invitation}",
        invitations::destroy,
    );
    route.post(
        "/organizations/{organization}/invitations/{invitation}/resend",
        invitations::resend,
    );
    route.post("/organizations/{organization}/members", memberships::store);
    route.patch(
        "/organizations/{organization}/members/{membership}",
        memberships::update,
    );
    route.delete(
        "/organizations/{organization}/members/{membership}",
        memberships::destroy,
    );
    route.get("/tokens", tokens::index_json);
    route.get("/tokens/export", tokens::export_tokens);
    route.post("/tokens", tokens::store);
    route.patch("/tokens/{api_token}", tokens::update);
    route.delete("/tokens/{api_token}", tokens::destroy);
    route.post("/tokens/{api_token}/rotate", tokens::rotate);
    route.get("/applications/{application}/activity.csv", applications::activity_csv);
    route.post(
        "/applications/{application}/resources/{kind}/{name}/preview",
        applications::resource_preview,
    );
    route.patch("/applications/{application}", applications::update);
    route.post(
        "/applications/{application}/route-alerts/test",
        applications::test_route_alert,
    );
    route.delete("/applications/{application}", applications::destroy);

    route.get("/applications/{application}/build-plan", build_plans::show);
    route.get("/applications/{application}/overview", applications::overview);
    route.get("/applications/{application}/members", applications::index_members);
    route.post("/applications/{application}/members", applications::store_member);
    route.delete(
        "/applications/{application}/members/{member}",
        applications::destroy_member,
    );
    route.post("/applications/{application}/log-drain/run", applications::run_log_drain);
    route.get("/applications/{application}/notifications", applications::notifications);
    route.get(
        "/applications/{application}/notifications/export",
        applications::notifications_export,
    );
    route.get("/applications/{application}/export", applications::export);
    route.post(
        "/applications/{application}/notifications/test",
        applications::test_notification,
    );
    route.post(
        "/notification-deliveries/{delivery}/retry",
        applications::retry_notification,
    );

    route.get("/applications/{application}/environments", environments::index_json);
    route.get(
        "/applications/{application}/environments/export",
        environments::export_environments,
    );
    route.post("/applications/{application}/environments", environments::store);
    route.post("/applications/{application}/duplicate", applications::duplicate);
    route.delete("/environments/{environment}", environments::destroy);
    route.get("/environments/{environment}/activity.csv", environments::activity_csv);
    route.patch("/environments/{environment}", environments::update);
    route.post("/environments/{environment}/clone", environments::clone);
    route.post("/environments/health/sample", environments::sample_health);
    route.get(
        "/environments/{environment}/health-history",
        environments::health_history,
    );
    route.get(
        "/environments/{environment}/health-history/export",
        environments::health_export,
    );
    route.get("/environments/{environment}/events/export", environments::events_export);
    route.post("/environments/{environment}/restart", environments::restart);
    route.post("/environments/{environment}/scheduler/run", environments::run_scheduler);
    route.post("/environments/{environment}/pause", environments::pause);
    route.post("/environments/{environment}/lock", environments::lock);
    route.post("/environments/{environment}/unlock", environments::unlock);
    route.post("/environments/{environment}/resume", environments::resume);
    route.get("/environments/{environment}/status", environments::status);
    route.get("/environments/{environment}/reverb", reverb::show);
    route.post("/environments/{environment}/reverb", reverb::attach);
    route.delete("/environments/{environment}/reverb", reverb::detach);
    route.get("/environments/{environment}/deploy-hook", deploy_hooks::show);
    route.post("/environments/{environment}/deploy-hook", deploy_hooks::rotate);
    route.post("/environments/{environment}/purge-cache", environments::purge_cache);
    route.delete("/environments/{environment}/deploy-hook", deploy_hooks::revoke);
    route.post("/webhooks/deploy/{token}", deploy::hook);
    route.post("/reverbs/prune", reverb::prune);
    route.post("/registry/prune", registry::prune);
    route.get("/environments/{environment}/failed-jobs", failed_jobs::index_json);
    route.post(
        "/environments/{environment}/failed-jobs/retry-all",
        failed_jobs::retry_all,
    );
    route.post("/environments/{environment}/failed-jobs/purge", failed_jobs::purge);
    route.post(
        "/environments/{environment}/failed-jobs/{job}/retry",
        failed_jobs::retry,
    );
    route.post(
        "/environments/{environment}/failed-jobs/{job}/forget",
        failed_jobs::forget,
    );
    route.post("/environments/{environment}/protection", environments::protect);
    route.delete("/environments/{environment}/protection", environments::unprotect);
    route.put("/environments/{environment}/registry", environments::set_registry);
    route.put(
        "/environments/{environment}/registry/ecr",
        environments::set_registry_ecr,
    );
    route.delete("/environments/{environment}/registry", environments::clear_registry);
    route.get("/environments/{environment}/doctor", environments::doctor);
    route.get("/environments/{environment}/pending", environments::pending_changes);
    route.delete("/environments/{environment}/pending", environments::discard_pending);
    route.get("/environments/{environment}/variables", environments::index_variables);
    route.get(
        "/environments/{environment}/variables/export",
        environments::export_variables,
    );
    route.get(
        "/environments/{environment}/variables/diff",
        environments::diff_variables,
    );
    route.post(
        "/environments/{environment}/variables/import",
        environments::import_variables,
    );
    route.put("/environments/{environment}/variables", environments::update_variables);
    route.delete(
        "/environments/{environment}/variables/{key}",
        environments::destroy_variable,
    );
    route.get("/environments/{environment}/secrets", environments::index_secrets);
    route.post(
        "/environments/{environment}/secrets/promote",
        environments::promote_secrets,
    );
    route.put("/environments/{environment}/secrets", environments::update_secrets);
    route.delete(
        "/environments/{environment}/secrets/{key}",
        environments::destroy_secret,
    );
    route.get("/environments/{environment}/domains", domains::index_json);
    route.get(
        "/environments/{environment}/members",
        environment_members::index_members,
    );
    route.get(
        "/environments/{environment}/members/export",
        environment_members::export_members,
    );
    route.post("/environments/{environment}/members", environment_members::store_member);
    route.delete(
        "/environments/{environment}/members/{member}",
        environment_members::destroy_member,
    );
    route
        .post("/environments/{environment}/domains", domains::store)
        .middleware(Timeout::after(2.minutes()));
    route.get("/domains/{domain}/certificate", domains::certificate);
    route
        .post("/domains/{domain}/certificate", domains::issue_certificate)
        .middleware(Timeout::after(2.minutes()));
    route.post("/domains/{domain}/verify", domains::verify);
    route.delete("/domains/{domain}", domains::destroy);
    route.get("/environments/{environment}/logs", environments::logs);
    route.get("/environments/{environment}/logs/stream", environments::logs_stream);
    route.post("/environments/{environment}/logs/archive", environments::logs_archive);
    route.get(
        "/environments/{environment}/logs/archive",
        environments::logs_archive_index,
    );
    route.get(
        "/environments/{environment}/logs/archive/search",
        environments::logs_archive_search,
    );
    route.get(
        "/environments/{environment}/logs/archive/export",
        environments::logs_archive_export,
    );
    route.get(
        "/environments/{environment}/logs/archive/{archive}",
        environments::logs_archive_show,
    );
    route.delete(
        "/environments/{environment}/logs/archive",
        environments::logs_archive_prune,
    );
    route.get("/environments/{environment}/events", environments::events_json);
    route.get("/environments/{environment}/pods", environments::pods);
    route.get("/environments/{environment}/metrics", environments::metrics);
    route.get("/environments/{environment}/maintenance", maintenance::show);
    route.post("/environments/{environment}/maintenance", maintenance::enable);
    route.delete("/environments/{environment}/maintenance", maintenance::disable);
    route.get("/environments/{environment}/canary", canary::show);
    route.post("/environments/{environment}/canary", canary::start);
    route.post("/environments/{environment}/canary/promote", canary::promote);
    route.delete("/environments/{environment}/canary", canary::abort);
    route.get("/environments/{environment}/commands", commands::index_json);
    route.post("/environments/{environment}/schedule", commands::schedule);
    route.post("/environments/{environment}/commands", commands::store);
    route.get("/environments/{environment}/commands/{name}/logs", commands::logs);
    route.delete("/environments/{environment}/commands/{name}", commands::destroy);

    route.get("/applications/{application}/previews", previews::index_json);
    route.post("/applications/{application}/previews", previews::store);
    route.post(
        "/applications/{application}/previews/webhook",
        github::setup_preview_webhook,
    );
    route.patch("/previews/{preview}", previews::update);
    route.post("/previews/{preview}/database/refresh", previews::refresh_database);
    route.post("/previews/prune", previews::prune);
    route.delete("/previews/{preview}", previews::destroy);

    route.get("/applications/{application}/buckets", buckets::index_json);
    route.post("/applications/{application}/buckets", buckets::store);
    route.get("/applications/{application}/buckets/export", buckets::export);
    route.get("/buckets/{bucket}", buckets::show);
    route.get("/buckets/{bucket}/activity.csv", buckets::activity_csv);
    route.get("/buckets/{bucket}/objects", buckets::objects);
    route.put("/buckets/{bucket}/objects", buckets::put_object);
    route.post("/buckets/{bucket}/objects/copy", buckets::copy_object);
    route.post("/buckets/{bucket}/objects/delete-prefix", buckets::delete_prefix);
    route.get("/buckets/{bucket}/objects/download", buckets::download_object);
    route.get("/buckets/{bucket}/objects/presign", buckets::presign_object);
    route.get("/buckets/{bucket}/objects/presign-upload", buckets::presign_upload);
    route.get("/buckets/{bucket}/objects/preview", buckets::preview_object);
    route.put("/buckets/{bucket}/objects/raw", buckets::put_object_raw);
    route.delete("/buckets/{bucket}/objects", buckets::delete_object);
    route.patch("/buckets/{bucket}", buckets::update);
    route.delete("/buckets/{bucket}", buckets::destroy);
    route.get("/applications/{application}/databases", databases::index_json);
    route.post("/applications/{application}/databases", databases::store);
    route.get("/databases/{database}", databases::show);
    route.get("/databases/{database}/activity.csv", databases::activity_csv);
    route.get("/databases/{database}/stats", databases::stats);
    route.get("/databases/{database}/slow-queries", databases::slow_queries);
    route.get(
        "/databases/{database}/slow-queries/export",
        databases::slow_queries_export,
    );
    route.post(
        "/databases/{database}/slow-queries/reset",
        databases::reset_slow_queries,
    );
    route.post("/databases/{database}/maintenance", databases::maintenance);
    route.get("/databases/{database}/tables", databases::tables);
    route.get("/databases/{database}/parameters", databases::parameters);
    route.get("/databases/{database}/parameters/history", databases::parameter_history);
    route.put("/databases/{database}/parameters/{name}", databases::set_parameter);
    route.get("/databases/{database}/activity", databases::activity);
    route.post("/databases/{database}/activity/{pid}/terminate", databases::terminate);
    route.get("/databases/{database}/extensions", databases::extensions);
    route.get("/databases/{database}/users", database_users::index);
    route.post("/databases/{database}/users", database_users::store);
    route.post("/databases/{database}/users/{user}/rotate", database_users::rotate);
    route.delete("/databases/{database}/users/{user}", database_users::destroy);
    route.patch("/databases/{database}", databases::update);
    route.delete("/databases/{database}", databases::destroy);
    route.post("/databases/{database}/pause", databases::pause);
    route.post("/databases/{database}/restart", databases::restart);
    route.post("/databases/{database}/promote-replica", databases::promote_replica);
    route.post("/databases/{database}/resume", databases::resume);
    route.post("/databases/{database}/restore-to-time", databases::restore_to_time);
    route.post("/backups/alert", backups::alert);
    route.get("/databases/{database}/backups", backups::index);
    route.get("/databases/{database}/backups/export", backups::export);
    route.post("/databases/{database}/backups", backups::store);
    route.post("/databases/{database}/backups/cleanup", backups::cleanup);
    route.delete("/databases/{database}/backups/{backup}", backups::destroy);
    route.post("/databases/{database}/backups/{backup}/restore", backups::restore);
    route.post("/databases/{database}/backups/{backup}/clone", backups::clone);
    route.post("/databases/{database}/backups/{backup}/verify", backups::verify);
    route.post("/databases/{database}/backups/{backup}/upload", backups::upload);
    route.get("/databases/{database}/backups/schedule", backups::schedule);
    route.get("/databases/{database}/backups/{backup}/download", backups::download);

    route.get("/applications/{application}/caches", caches::index_json);
    route.post("/applications/{application}/caches", caches::store);
    route.get("/caches/{cache}", caches::show);
    route.get("/caches/{cache}/activity.csv", caches::activity_csv);
    route.get("/caches/{cache}/stats", caches::stats);
    route.post("/caches/{cache}/flush", caches::flush);
    route.post("/caches/{cache}/auto-upsize", caches::auto_upsize);
    route.patch("/caches/{cache}", caches::update);
    route.delete("/caches/{cache}", caches::destroy);
    route.post("/caches/history/sample", caches::sample);
    route.get("/caches/{cache}/history", caches::history);
    route.get("/caches/{cache}/keys", caches::keys);
    route.get("/caches/{cache}/keys/export", caches::keys_export);
    route.get("/caches/{cache}/keys/value", caches::value);
    route.delete("/caches/{cache}/keys", caches::delete_key);
    route.post("/caches/{cache}/keys/delete-pattern", caches::delete_pattern);
    route.post("/caches/{cache}/pause", caches::pause);
    route.post("/caches/{cache}/restart", caches::restart);
    route.post("/caches/{cache}/resume", caches::resume);

    route.get("/applications/{application}/queues", queues::index_json);
    route.post("/applications/{application}/queues", queues::store);
    route.get("/queues/alerts/states", queues::alert_states);
    route.get("/queues/alerts/states/export", queues::export_alert_states);
    route.delete("/queues/alerts/states", queues::clear_all_alert_states);
    route.delete("/queues/alerts/states/{queue}", queues::clear_alert_state);
    route.get("/queues/{queue}", queues::show);
    route.get("/queues/{queue}/activity.csv", queues::activity_csv);
    route.post("/queues/alerts", queues::alerts);
    route.post("/queues/history/sample", queues::sample);
    route.get("/queues/{queue}/history", queues::history);
    route.get("/queues/{queue}/history/export", queues::export_history);
    route.get("/queues/{queue}/scale-hint", queues::scale_hint);
    route.post("/queues/{queue}/purge", queues::purge);
    route.post("/queues/{queue}/pause", queues::pause);
    route.post("/queues/{queue}/resume", queues::resume);
    route.get("/queues/{queue}/depth", queues::depth);
    route.post("/queues/autoscale", queues::autoscale);
    route.patch("/queues/{queue}", queues::update);
    route.delete("/queues/{queue}", queues::destroy);

    route.post("/webhooks/github", previews::github_webhook);
    route.post("/webhooks/gitlab", previews::gitlab_webhook);
    route.post("/webhooks/bitbucket/{token}", previews::bitbucket_webhook);

    route.get("/environments/{environment}/deployments", deployments::index_json);
    route.get("/deployments", deployments::fleet_json);
    route.get(
        "/environments/{environment}/deployments/export",
        deployments::export_environment,
    );
    route.get(
        "/environments/{environment}/deployments/durations",
        deployments::durations,
    );
    route.get(
        "/environments/{environment}/deployments/durations/export",
        deployments::durations_export,
    );
    route.get("/environments/{environment}/releases", deployments::releases);
    route.post("/deployments/prune", deployments::prune);
    route.get("/deployments/compare", deployments::compare);
    route.get("/deployments/{deployment}", deployments::show_json);
    route.get("/deployments/{deployment}/logs", deployments::logs);
    route.get("/deployments/{deployment}/logs/search", deployments::search_logs);
    route.post("/deployments/{deployment}/cancel", deployments::cancel);
    route.get("/approvals", approvals::index_json);
    route.get("/approvals/{approval}", approvals::show_json);
    route.post("/approvals/bulk", approvals::bulk_json);
    route.post("/approvals/{approval}/approve", approvals::approve);
    route.post("/approvals/{approval}/reject", approvals::reject);
    route.post("/approvals/{approval}/amend", approvals::amend);
    route.post("/approvals/{approval}/ask", approvals::ask);
    route.post("/deployments/{deployment}/approve", deploy::approve);
    route.post("/deployments/{deployment}/reject", deploy::reject);
    route.post("/deployments/{deployment}/retry", deploy::retry);
    route.post("/environments/{environment}/deploy", deploy::store);
    route.post("/environments/{environment}/rollback", deploy::rollback);
}
