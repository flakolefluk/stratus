use laravel::http::middleware::{PreventRequestForgery, Timeout};
use laravel::prelude::*;
use laravel::time::ToSpan;

use crate::http::handlers::{
    agent, applications, approvals, audit_subscriptions, auth, backups, bitbucket, buckets, caches, canary, commands,
    custom_roles, dashboard, database_users, databases, deploy, deploy_hooks, deployments, domains,
    environment_members, environments, failed_jobs, github, gitlab, invitations, maintenance, memberships,
    notifications, ops, organizations, password_resets, previews, queues, resource_grants, reverb, routes, saml,
    scheduled_runs, scim, search, sso, tokens, two_factor, usage, users,
};
use crate::http::middleware::require_dashboard_session;

pub fn routes(route: &mut Router) {
    route.get("/metrics", crate::http::handlers::metrics::prometheus);
    route.get("/llms.txt", agent::llms);
    route.get("/docs", dashboard::api_docs);
    route.get("/docs/openapi.yaml", dashboard::openapi);
    route.get("/auth/oidc", sso::start);
    route.get("/auth/oidc/callback", sso::callback);
    route.get("/auth/saml", saml::start);
    route.get("/auth/saml/metadata", saml::metadata);
    route
        .post("/auth/saml/acs", saml::acs)
        .without_middleware::<PreventRequestForgery>();
    route
        .post("/auth/saml/slo", saml::slo)
        .without_middleware::<PreventRequestForgery>();
    route.get("/auth/saml/logout", saml::start_logout);
    route.get("/login", auth::show_login);
    route.post("/login", auth::login);
    route.get("/forgot-password", password_resets::show_forgot_password);
    route.post("/forgot-password", password_resets::send_reset_link);
    route.get("/reset-password/{token}", password_resets::show_reset_password);
    route.post("/reset-password", password_resets::reset_password);
    route.get("/two-factor", two_factor::show);
    route.post("/two-factor", two_factor::verify);
    route.post("/two-factor/resend", two_factor::resend);
    route.post("/two-factor/cancel", two_factor::cancel);
    route.get("/a/{approval}", approvals::public_page);
    route
        .post("/a/{approval}/approve", approvals::public_approve)
        .without_middleware::<PreventRequestForgery>();
    route
        .post("/a/{approval}/reject", approvals::public_reject)
        .without_middleware::<PreventRequestForgery>();
    route
        .post("/a/{approval}/amend", approvals::public_amend)
        .without_middleware::<PreventRequestForgery>();
    route
        .post("/a/{approval}/ask", approvals::public_ask)
        .without_middleware::<PreventRequestForgery>();
    route.get("/invitations/{token}", invitations::show_page);
    route.post("/invitations/{token}", invitations::accept);
    route.post("/logout", auth::logout);

    route.get("/scim/v2/ServiceProviderConfig", scim::config);
    route.get("/scim/v2/ResourceTypes", scim::resource_types);
    route.get("/scim/v2/Schemas", scim::schemas);
    route.get("/scim/v2/Users", scim::users);
    route
        .post("/scim/v2/Users", scim::create_user)
        .without_middleware::<PreventRequestForgery>();
    route
        .put("/scim/v2/Users/{id}", scim::replace_user)
        .without_middleware::<PreventRequestForgery>();
    route.get("/scim/v2/Groups", scim::groups);
    route
        .post("/scim/v2/Groups", scim::create_group)
        .without_middleware::<PreventRequestForgery>();
    route.get("/scim/v2/Groups/{id}", scim::group);
    route
        .patch("/scim/v2/Groups/{id}", scim::patch_group)
        .without_middleware::<PreventRequestForgery>();
    route.get("/scim/v2/Users/{id}", scim::user);
    route
        .patch("/scim/v2/Users/{id}", scim::patch_user)
        .without_middleware::<PreventRequestForgery>();
    route
        .delete("/scim/v2/Users/{id}", scim::delete_user)
        .without_middleware::<PreventRequestForgery>();

    route.middleware(require_dashboard_session).group(|route| {
        route.get("/auth/github", github::oauth_start);
        route.get("/auth/gitlab", gitlab::oauth_start);
        route.get("/auth/bitbucket", bitbucket::oauth_start);
        route.get("/auth/github/callback", github::oauth_callback);
        route.get("/auth/gitlab/callback", gitlab::oauth_callback);
        route.get("/auth/bitbucket/callback", bitbucket::oauth_callback);
        route.get("/", dashboard::index);
        route.get("/approvals", approvals::index_page);
        route.post("/approvals/bulk", approvals::bulk_web);
        route.get("/approvals/{approval}", approvals::show_page);
        route.post("/approvals/{approval}/approve", approvals::approve_web);
        route.post("/approvals/{approval}/reject", approvals::reject_web);
        route.post("/approvals/{approval}/amend", approvals::amend_web);
        route.post("/approvals/{approval}/ask", approvals::ask_web);
        route.get("/routes", routes::page);
        route.get("/routes/export", routes::export);
        route.get("/certificates/export", routes::export_certificates);
        route.get("/routes/{host}/activity.csv", routes::host_activity_csv);
        route.post("/routes/alerts/states/clear-all", routes::clear_all_alert_states_web);
        route.post("/routes/alerts/states/{host}/clear", routes::clear_alert_state_web);
        route.get("/search", search::page);
        route.get("/routes/traffic/export", routes::traffic_export);
        route
            .post("/routes/{host}/issue", routes::issue_certificate_web)
            .middleware(Timeout::after(2.minutes()));
        route.post("/routes/{host}/certificate/remove", routes::remove_certificate_web);
        route.get("/schedules", scheduled_runs::page);
        route.post("/maintenance/log-sink", ops::log_sink_web);
        route.post("/maintenance/build-cache", ops::build_cache_web);
        route.get("/schedules/export", scheduled_runs::export);
        route.post("/schedules/{task}/run", scheduled_runs::run_web);
        route.post("/schedules/prune-samples", scheduled_runs::prune_samples_web);
        route.get("/organizations", dashboard::organizations);
        route.get("/organizations/export", organizations::export_organizations);
        route.get("/organizations/{organization}", dashboard::organization_detail);
        route.get(
            "/organizations/{organization}/members/export",
            memberships::export_members,
        );
        route.get(
            "/organizations/{organization}/activity.csv",
            dashboard::organization_activity_csv,
        );
        route.post("/organizations/{organization}/github", github::connect_web);
        route.post("/organizations/{organization}/gitlab", gitlab::connect_web);
        route.post("/organizations/{organization}/bitbucket", bitbucket::connect_web);
        route.post(
            "/organizations/{organization}/bitbucket/disconnect",
            bitbucket::disconnect_web,
        );
        route.post(
            "/applications/{application}/bitbucket-repository",
            bitbucket::set_repository_web,
        );
        route.post(
            "/organizations/{organization}/gitlab/disconnect",
            gitlab::disconnect_web,
        );
        route.post("/applications/{application}/gitlab-project", gitlab::set_project_web);
        route.post(
            "/organizations/{organization}/github/disconnect",
            github::disconnect_web,
        );
        route.post(
            "/applications/{application}/github-repository",
            github::set_repository_web,
        );
        route.post("/organizations/{organization}/quotas", dashboard::update_quotas);
        route.post("/organizations/{organization}/secrets/add", dashboard::add_org_secret);
        route.post(
            "/organizations/{organization}/secrets/{key}/delete",
            dashboard::remove_org_secret,
        );
        route.post(
            "/organizations/{organization}/audit-subscriptions",
            audit_subscriptions::store_web,
        );
        route.post(
            "/organizations/{organization}/audit-subscriptions/{subscription}/update",
            audit_subscriptions::update_web,
        );
        route.post(
            "/organizations/{organization}/audit-subscriptions/{subscription}/toggle",
            audit_subscriptions::toggle_web,
        );
        route.post(
            "/organizations/{organization}/audit-subscriptions/{subscription}/delete",
            audit_subscriptions::destroy_web,
        );
        route.post(
            "/organizations/{organization}/audit-subscriptions/{subscription}/test",
            audit_subscriptions::test_web,
        );
        route.post(
            "/organizations/{organization}/audit-subscriptions/{subscription}/dispatch",
            audit_subscriptions::dispatch_web,
        );
        route.get(
            "/organizations/{organization}/audit-deliveries/export",
            audit_subscriptions::deliveries_export,
        );
        route.post(
            "/organizations/{organization}/audit-subscriptions/{subscription}/redeliver",
            audit_subscriptions::redeliver_web,
        );
        route.post("/organizations/{organization}/members", memberships::store_web);
        route.post("/organizations/{organization}/roles", custom_roles::store_web);
        route.post(
            "/organizations/{organization}/roles/{role}/permissions",
            custom_roles::update_web,
        );
        route.post(
            "/organizations/{organization}/roles/{role}/delete",
            custom_roles::destroy_web,
        );
        route.post("/organizations/{organization}/invitations", invitations::store_web);
        route.post(
            "/organizations/{organization}/invitations/{invitation}/revoke",
            invitations::destroy_web,
        );
        route.post(
            "/organizations/{organization}/invitations/{invitation}/resend",
            invitations::resend_web,
        );
        route.post(
            "/organizations/{organization}/members/{membership}",
            memberships::update_web,
        );
        route.post(
            "/organizations/{organization}/members/{membership}/delete",
            memberships::destroy_web,
        );
        route.get("/audit", dashboard::audit);
        route.get("/platform", dashboard::platform);
        route.get("/notifications", notifications::page);
        route.post("/audit/checkpoint", dashboard::audit_checkpoint_web);
        route.get("/usage", usage::page);
        route.get("/profile", users::profile_page);
        route.get("/profile/activity.csv", users::profile_activity_csv);
        route.post("/profile/password", users::change_password_web);
        route.post("/profile/two-factor", users::toggle_two_factor_web);
        route.post("/profile/sign-out-everywhere", users::sign_out_everywhere);
        route.get("/users", users::index_page);
        route.get("/users/export", users::export);
        route.get("/tokens", tokens::index_page);
        route.get("/tokens/export", tokens::export_tokens);
        route.post("/tokens", tokens::store_web);
        route.post("/tokens/{api_token}/rotate", tokens::rotate_web);
        route.post("/tokens/{api_token}/delete", tokens::destroy_web);
        route.post("/users", users::store_web);
        route.post("/users/{user}/password", users::password_web);
        route.post("/users/{user}/delete", users::destroy_web);
        route.post("/resources/{kind}/{name}/grants", resource_grants::store_web);
        route.post(
            "/resources/{kind}/{name}/grants/{grant}/delete",
            resource_grants::destroy_web,
        );
        route.get("/applications/{application}/buckets/export", buckets::export);
        route.get("/buckets/{bucket}", dashboard::bucket_detail);
        route.get("/buckets/{bucket}/activity.csv", buckets::activity_csv);
        route.post("/buckets/{bucket}/objects", buckets::put_object_web);
        route.get("/buckets/{bucket}/objects/download", buckets::download_object);
        route.get("/buckets/{bucket}/objects/presign", buckets::presign_object_web);
        route.get("/buckets/{bucket}/objects/presign-upload", buckets::presign_upload_text);
        route.put("/buckets/{bucket}/objects/raw", buckets::put_object_raw);
        route.post("/buckets/{bucket}/objects/delete", buckets::delete_object_web);
        route.post("/buckets/{bucket}/objects/copy", buckets::copy_object_web);
        route.post("/buckets/{bucket}/update", buckets::update_web);
        route.post("/buckets/{bucket}/objects/delete-prefix", buckets::delete_prefix_web);
        route.get("/buckets/{bucket}/objects/preview", buckets::preview_object_web);
        route.get("/databases/{database}", dashboard::database_detail);
        route.get("/databases/{database}/activity.csv", databases::activity_csv);
        route.post("/databases/{database}/users", database_users::store_web);
        route.post("/databases/{database}/users/{user}/rotate", database_users::rotate_web);
        route.post("/databases/{database}/users/{user}/delete", database_users::destroy_web);
        route.post("/databases/{database}/update", databases::update_web);
        route.post("/databases/{database}/maintenance", databases::maintenance_web);
        route.post(
            "/databases/{database}/slow-queries/reset",
            databases::reset_slow_queries_web,
        );
        route.post(
            "/databases/{database}/activity/{pid}/terminate",
            databases::terminate_web,
        );
        route.post("/databases/{database}/extensions", databases::update_extensions_web);
        route.post("/databases/{database}/delete", databases::destroy_web);
        route.post("/databases/{database}/parameters/{name}", databases::set_parameter_web);
        route.get(
            "/databases/{database}/slow-queries/export",
            databases::slow_queries_export,
        );
        route.get("/databases/{database}/backups", dashboard::database_backups);
        route.get("/databases/{database}/backups/export", backups::export);
        route.get("/organizations/{organization}/invitations/export", invitations::export);
        route.post("/databases/{database}/pause", dashboard::pause_database);
        route.post("/databases/{database}/restart", databases::restart_web);
        route.post("/databases/{database}/promote-replica", databases::promote_replica_web);
        route.post("/databases/{database}/resume", dashboard::resume_database);
        route.get("/caches/{cache}", dashboard::cache_detail);
        route.get("/caches/{cache}/keys/export", caches::keys_export);
        route.get("/caches/{cache}/activity.csv", caches::activity_csv);
        route.post("/caches/{cache}/update", caches::update_web);
        route.post("/caches/{cache}/delete", caches::destroy_web);
        route.post("/caches/{cache}/flush", caches::flush_web);
        route.post("/caches/{cache}/auto-upsize", caches::auto_upsize_web);
        route.post("/caches/{cache}/keys/delete", caches::delete_key_web);
        route.post("/caches/{cache}/keys/delete-pattern", caches::delete_pattern_web);
        route.post("/caches/{cache}/pause", dashboard::pause_cache);
        route.post("/caches/{cache}/restart", caches::restart_web);
        route.post("/caches/{cache}/resume", dashboard::resume_cache);
        route.get("/queues/{queue}", dashboard::queue_detail);
        route.get("/queues/alerts/states/export", queues::export_alert_states);
        route.get("/queues/{queue}/activity.csv", queues::activity_csv);
        route.get("/queues/{queue}/history/export", queues::export_history);
        route.post("/queues/{queue}/alert-state/clear", queues::clear_alert_state_web);
        route.post("/queues/{queue}/update", queues::update_web);
        route.post("/queues/{queue}/purge", queues::purge_web);
        route.post("/queues/{queue}/pause", queues::pause_web);
        route.post("/queues/{queue}/resume", queues::resume_web);
        route.post("/queues/{queue}/delete", queues::destroy_web);
        route.post("/queues/autoscale", dashboard::autoscale_queues_page);
        route.post("/databases/{database}/backups/{backup}/upload", backups::upload_web);
        route.get("/databases/{database}/backups/{backup}/download", backups::download);
        route.post("/databases/{database}/backups/{backup}/delete", backups::destroy_web);
        route.post("/databases/{database}/backups/{backup}/verify", backups::verify_web);
        route.post(
            "/databases/{database}/backups/{backup}/restore",
            dashboard::restore_backup,
        );

        route.post("/databases/{database}/backups/{backup}/clone", backups::clone_web);
        route.post(
            "/applications/{application}/notifications/test",
            applications::test_notification_web,
        );
        route.post(
            "/notification-deliveries/{delivery}/retry",
            applications::retry_notification_web,
        );
        route.get("/applications/import", applications::import_page);
        route.post("/applications/import/preview", applications::import_preview_web);
        route.post(
            "/applications/import/preview/download",
            applications::import_preview_download,
        );
        route.post("/applications/import/execute", applications::import_execute_web);
        route.get(
            "/applications/{application}/notifications/export",
            applications::notifications_export,
        );
        route.get(
            "/applications/{application}/notifications",
            applications::notifications_page,
        );
        route.post(
            "/applications/{application}/log-drain/run",
            applications::run_log_drain_web,
        );
        route.get("/applications/{application}/export", applications::export_web);
        route.get("/applications/{application}", applications::show);
        route.get("/applications/{application}/activity.csv", applications::activity_csv);
        route.get(
            "/applications/{application}/environments/export",
            environments::export_environments,
        );
        route.get("/applications/export", applications::export_applications);
        route.post("/applications/{application}/delete", applications::destroy_web);
        route.post("/applications/{application}/settings", applications::settings_web);
        route.post(
            "/applications/{application}/route-alerts/test",
            applications::test_route_alert_web,
        );
        route.post("/applications/{application}/move", applications::move_web);
        route.post("/applications/{application}/members", applications::store_member_web);
        route.post(
            "/applications/{application}/members/{member}/delete",
            applications::destroy_member_web,
        );
        route.get(
            "/applications/{application}/resources",
            dashboard::application_resources,
        );
        route.post("/applications", applications::store_web);

        route.post("/applications/{application}/environments", environments::store_web);
        route.post("/applications/{application}/previews", previews::store_web);
        route.post("/applications/{application}/buckets", buckets::store_web);
        route.post("/buckets/{bucket}/delete", buckets::destroy_web);
        route.post("/applications/{application}/databases", databases::store_web);
        route.post("/applications/{application}/caches", caches::store_web);
        route.post(
            "/applications/{application}/resources/{kind}/{name}/preview",
            applications::resource_preview_web,
        );
        route.post("/applications/{application}/queues", queues::store_web);
        route.get("/previews/{preview}", dashboard::preview_detail);
        route.post("/previews/{preview}/delete", previews::destroy_web);
        route.post("/previews/{preview}/database/refresh", previews::refresh_database_web);

        route.get("/environments/{environment}", environments::show);
        route.get(
            "/environments/{environment}/members/export",
            environment_members::export_members,
        );
        route.get(
            "/environments/{environment}/health-history/export",
            environments::health_export,
        );
        route.get("/environments/{environment}/activity.csv", environments::activity_csv);
        route.post("/environments/{environment}/delete", environments::destroy_web);
        route.post("/environments/{environment}/update", environments::update_web);
        route.post("/environments/{environment}/cidrs", environments::update_cidrs_web);
        route.post(
            "/environments/{environment}/blocked-paths",
            environments::update_blocked_paths_web,
        );
        route.post(
            "/environments/{environment}/scheduler/run",
            environments::run_scheduler_web,
        );
        route.post(
            "/environments/{environment}/resources",
            environments::update_resources_web,
        );
        route.post("/environments/{environment}/reverb", reverb::update_web);
        route.post("/environments/{environment}/deploy-hook", deploy_hooks::update_web);
        route.post("/environments/{environment}/purge-cache", environments::purge_cache_web);
        route
            .post("/environments/{environment}/domains", domains::store_web)
            .middleware(Timeout::after(2.minutes()));
        route.post(
            "/environments/{environment}/members",
            environment_members::store_member_web,
        );
        route.post(
            "/environments/{environment}/members/{member}/delete",
            environment_members::destroy_member_web,
        );
        route.post("/domains/{domain}/delete", domains::destroy_web);
        route
            .post("/domains/{domain}/certificate", domains::issue_certificate_web)
            .middleware(Timeout::after(2.minutes()));
        route.post("/domains/{domain}/verify", domains::verify_web);
        route.post("/environments/{environment}/clone", environments::clone_web);
        route.post(
            "/environments/{environment}/variables/add",
            environments::add_variable_web,
        );
        route.post(
            "/environments/{environment}/variables/{key}/delete",
            environments::destroy_variable_web,
        );
        route.post(
            "/environments/{environment}/pending/discard",
            environments::discard_pending_web,
        );
        route.post(
            "/environments/{environment}/secrets/promote",
            environments::promote_secrets_web,
        );
        route.get(
            "/environments/{environment}/variables/export",
            environments::export_variables,
        );
        route.get(
            "/environments/{environment}/variables/diff",
            environments::variables_diff_page,
        );
        route.post(
            "/environments/{environment}/variables/import",
            environments::import_variables_web,
        );
        route.get("/environments/{environment}/logs", environments::logs_page);
        route.get("/environments/{environment}/logs/stream", environments::logs_stream);
        route.post(
            "/environments/{environment}/logs/archive",
            environments::logs_archive_web,
        );
        route.get(
            "/environments/{environment}/logs/archive/{archive}",
            environments::logs_archive_content_web,
        );
        route.get("/environments/{environment}/events", environments::events_page);
        route.get("/environments/{environment}/metrics", dashboard::environment_metrics);
        route.get(
            "/environments/{environment}/deployments/compare",
            dashboard::compare_deployments,
        );
        route.get(
            "/environments/{environment}/deployments",
            dashboard::environment_deployments,
        );
        route.get(
            "/environments/{environment}/deployments/export",
            deployments::export_environment,
        );
        route.get(
            "/environments/{environment}/deployments/durations/export",
            deployments::durations_export,
        );
        route.post("/environments/{environment}/restart", dashboard::restart_environment);
        route.post(
            "/environments/{environment}/failed-jobs/retry-all",
            failed_jobs::retry_all_web,
        );
        route.post("/environments/{environment}/failed-jobs/purge", failed_jobs::purge_web);
        route.post(
            "/environments/{environment}/failed-jobs/{job}/retry",
            failed_jobs::retry_web,
        );
        route.post(
            "/environments/{environment}/failed-jobs/{job}/forget",
            failed_jobs::forget_web,
        );
        route.post("/environments/{environment}/protect", environments::protect_web);
        route.post("/environments/{environment}/unprotect", environments::unprotect_web);
        route.post("/environments/{environment}/registry", environments::set_registry_web);
        route.post(
            "/environments/{environment}/registry/remove",
            environments::clear_registry_web,
        );
        route.post("/environments/{environment}/deploy", deploy::store_web);
        route.post(
            "/environments/{environment}/maintenance/enable",
            maintenance::enable_web,
        );
        route.post(
            "/environments/{environment}/maintenance/disable",
            maintenance::disable_web,
        );
        route.post("/environments/{environment}/canary/start", canary::start_web);
        route.post("/environments/{environment}/canary/promote", canary::promote_web);
        route.post("/environments/{environment}/canary/abort", canary::abort_web);
        route.post("/environments/{environment}/commands", commands::store_web);
        route.post("/environments/{environment}/schedule", commands::schedule_web);
        route.get("/environments/{environment}/commands/{name}/logs", commands::logs_page);
        route.post(
            "/environments/{environment}/commands/{name}/delete",
            commands::destroy_web,
        );
        route.post("/environments/{environment}/rollback", deploy::rollback_web);
        route.delete("/environments/{environment}", environments::destroy);

        route.get("/deployments/{deployment}", deployments::show);
        route.post("/deployments/{deployment}/retry", dashboard::retry_deployment);
        route.post("/deployments/{deployment}/approve", deploy::approve_web);
        route.post("/deployments/{deployment}/reject", deploy::reject_web);
        route.get("/deployments/{deployment}/logs", deployments::logs_page);
        route.get("/deployments/{deployment}/logs/download", deployments::logs_download);
        route.post("/deployments/{deployment}/cancel", deployments::cancel_web);
    });

    route.fallback(async || laravel::abort(404));
}
