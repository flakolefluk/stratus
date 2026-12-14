# Interface reference

> Generated from `packages/api/openapi.yaml` and the running MCP server.
> Counts: **360 REST operations**, **290 MCP tools**, **12 resources**, **10 prompts**.

## HTTP API

All routes are under `/api`; `/docs` serves the browsable reference and
`/docs/openapi.yaml` the raw document. Authentication is a bearer token when
`STRATUS_AUTH_REQUIRED=true` (webhooks authenticate with their own signatures).

| Method | Path |
| --- | --- |
| POST | `/certificates/alerts` |
| POST | `/routes/{host}/issue` |
| GET | `/routes/wakes` |
| GET | `/routes/traffic/export` |
| POST | `/applications/{application}/route-alerts/test` |
| GET | `/routes/alerts/states` |
| DELETE | `/routes/alerts/states` |
| DELETE | `/routes/alerts/states/{host}` |
| GET | `/routes/alerts/history` |
| POST | `/routes/alerts` |
| POST | `/routes/sample` |
| DELETE | `/routes/{host}/certificate` |
| POST | `/scheduled-runs/{task}/run` |
| GET | `/scheduled-runs` |
| GET | `/scheduled-runs/retention-preview` |
| GET | `/routes` |
| GET | `/organizations` |
| POST | `/organizations` |
| GET | `/organizations/{organization}` |
| PATCH | `/organizations/{organization}` |
| DELETE | `/organizations/{organization}` |
| POST | `/organizations/{organization}/webhook-test` |
| GET | `/organizations/{organization}/overview` |
| GET | `/applications` |
| POST | `/applications` |
| PATCH | `/applications/{application}` |
| GET | `/clusters` |
| POST | `/clusters` |
| DELETE | `/clusters/{cluster}` |
| GET | `/clusters/{cluster}/health` |
| GET | `/applications/{application}/members` |
| POST | `/applications/{application}/members` |
| DELETE | `/applications/{application}/members/{member}` |
| GET | `/applications/{application}/overview` |
| POST | `/applications/{application}/notifications/test` |
| POST | `/notification-deliveries/{delivery}/retry` |
| GET | `/applications/{application}/notifications/export` |
| POST | `/applications/{application}/log-drain/run` |
| GET | `/applications/{application}/notifications` |
| POST | `/applications/import/preview` |
| POST | `/applications/import` |
| GET | `/applications/{application}/export` |
| GET | `/applications/{application}/build-plan` |
| POST | `/applications/{application}/duplicate` |
| GET | `/applications/{application}/environments` |
| POST | `/applications/{application}/environments` |
| POST | `/environments/{environment}/deploy` |
| DELETE | `/environments/{environment}` |
| PATCH | `/environments/{environment}` |
| GET | `/environments/{environment}/metrics` |
| POST | `/environments/{environment}/lock` |
| POST | `/environments/{environment}/unlock` |
| POST | `/environments/{environment}/pause` |
| POST | `/environments/{environment}/resume` |
| GET | `/environments/{environment}/maintenance` |
| POST | `/environments/{environment}/maintenance` |
| DELETE | `/environments/{environment}/maintenance` |
| GET | `/environments/{environment}/canary` |
| POST | `/environments/{environment}/canary` |
| DELETE | `/environments/{environment}/canary` |
| POST | `/environments/{environment}/canary/promote` |
| GET | `/environments/{environment}/logs/stream` |
| GET | `/environments/{environment}/commands` |
| POST | `/environments/{environment}/commands` |
| GET | `/environments/{environment}/commands/{name}/logs` |
| DELETE | `/environments/{environment}/commands/{name}` |
| GET | `/environments/{environment}/pods` |
| GET | `/environments/{environment}/events` |
| GET | `/environments/{environment}/logs` |
| POST | `/environments/{environment}/logs/archive` |
| GET | `/environments/{environment}/logs/archive` |
| DELETE | `/environments/{environment}/logs/archive` |
| GET | `/environments/{environment}/logs/archive/export` |
| GET | `/environments/{environment}/logs/archive/search` |
| GET | `/environments/{environment}/logs/archive/{archive}` |
| POST | `/environments/{environment}/rollback` |
| POST | `/environments/health/sample` |
| GET | `/environments/{environment}/health-history` |
| POST | `/environments/{environment}/scheduler/run` |
| POST | `/environments/{environment}/restart` |
| GET | `/environments/{environment}/pending` |
| DELETE | `/environments/{environment}/pending` |
| GET | `/environments/{environment}/doctor` |
| POST | `/environments/{environment}/purge-cache` |
| GET | `/environments/{environment}/deploy-hook` |
| POST | `/environments/{environment}/deploy-hook` |
| DELETE | `/environments/{environment}/deploy-hook` |
| POST | `/webhooks/deploy/{token}` |
| POST | `/reverbs/prune` |
| POST | `/registry/prune` |
| GET | `/environments/{environment}/reverb` |
| POST | `/environments/{environment}/reverb` |
| DELETE | `/environments/{environment}/reverb` |
| POST | `/environments/{environment}/protection` |
| DELETE | `/environments/{environment}/protection` |
| PUT | `/environments/{environment}/registry` |
| DELETE | `/environments/{environment}/registry` |
| PUT | `/environments/{environment}/registry/ecr` |
| GET | `/environments/{environment}/failed-jobs` |
| POST | `/environments/{environment}/failed-jobs/retry-all` |
| POST | `/environments/{environment}/failed-jobs/{job}/retry` |
| POST | `/environments/{environment}/failed-jobs/{job}/forget` |
| GET | `/environments/{environment}/status` |
| GET | `/environments/{environment}/members` |
| POST | `/environments/{environment}/members` |
| DELETE | `/environments/{environment}/members/{member}` |
| GET | `/environments/{environment}/domains` |
| POST | `/environments/{environment}/domains` |
| POST | `/domains/{domain}/verify` |
| GET | `/domains/{domain}/certificate` |
| POST | `/domains/{domain}/certificate` |
| DELETE | `/domains/{domain}` |
| GET | `/environments/{environment}/deployments/durations/export` |
| GET | `/environments/{environment}/deployments/durations` |
| GET | `/environments/{environment}/deployments` |
| POST | `/environments/{environment}/deployments` |
| GET | `/applications/{application}/previews` |
| POST | `/applications/{application}/previews` |
| PATCH | `/previews/{preview}` |
| DELETE | `/previews/{preview}` |
| POST | `/previews/{preview}/database/refresh` |
| POST | `/previews/prune` |
| GET | `/applications/{application}/buckets` |
| POST | `/applications/{application}/buckets` |
| GET | `/buckets/{bucket}` |
| DELETE | `/buckets/{bucket}` |
| PATCH | `/buckets/{bucket}` |
| PUT | `/buckets/{bucket}/objects/raw` |
| POST | `/buckets/{bucket}/objects/delete-prefix` |
| POST | `/buckets/{bucket}/objects/copy` |
| GET | `/buckets/{bucket}/objects/preview` |
| GET | `/buckets/{bucket}/objects/presign-upload` |
| GET | `/buckets/{bucket}/objects/presign` |
| GET | `/buckets/{bucket}/objects/download` |
| GET | `/buckets/{bucket}/objects` |
| PUT | `/buckets/{bucket}/objects` |
| DELETE | `/buckets/{bucket}/objects` |
| GET | `/applications/{application}/databases` |
| POST | `/applications/{application}/databases` |
| GET | `/databases/{database}` |
| PATCH | `/databases/{database}` |
| DELETE | `/databases/{database}` |
| POST | `/databases/{database}/restore-to-time` |
| POST | `/databases/{database}/maintenance` |
| GET | `/databases/{database}/extensions` |
| GET | `/databases/{database}/activity` |
| GET | `/databases/{database}/parameters` |
| GET | `/databases/{database}/parameters/history` |
| PUT | `/databases/{database}/parameters/{name}` |
| GET | `/databases/{database}/tables` |
| POST | `/databases/{database}/activity/{pid}/terminate` |
| POST | `/databases/{database}/slow-queries/reset` |
| GET | `/databases/{database}/slow-queries` |
| GET | `/databases/{database}/stats` |
| GET | `/databases/{database}/users` |
| POST | `/databases/{database}/users` |
| POST | `/databases/{database}/users/{user}/rotate` |
| DELETE | `/databases/{database}/users/{user}` |
| POST | `/databases/{database}/restart` |
| POST | `/databases/{database}/promote-replica` |
| POST | `/databases/{database}/pause` |
| POST | `/databases/{database}/resume` |
| GET | `/databases/{database}/backups` |
| POST | `/databases/{database}/backups` |
| POST | `/databases/{database}/backups/cleanup` |
| GET | `/databases/{database}/backups/schedule` |
| POST | `/databases/{database}/backups/{backup}/upload` |
| GET | `/databases/{database}/backups/{backup}/download` |
| DELETE | `/databases/{database}/backups/{backup}` |
| POST | `/databases/{database}/backups/{backup}/clone` |
| POST | `/databases/{database}/backups/{backup}/restore` |
| POST | `/databases/{database}/backups/{backup}/verify` |
| GET | `/caches/{cache}/stats` |
| POST | `/caches/history/sample` |
| GET | `/caches/{cache}/history` |
| GET | `/caches/{cache}/keys/value` |
| POST | `/caches/{cache}/keys/delete-pattern` |
| GET | `/caches/{cache}/keys` |
| DELETE | `/caches/{cache}/keys` |
| POST | `/caches/{cache}/auto-upsize` |
| POST | `/caches/{cache}/flush` |
| GET | `/applications/{application}/caches` |
| POST | `/applications/{application}/caches` |
| GET | `/caches/{cache}` |
| PATCH | `/caches/{cache}` |
| DELETE | `/caches/{cache}` |
| GET | `/deployments/compare` |
| POST | `/deployments/prune` |
| GET | `/deployments/{deployment}` |
| GET | `/applications/{application}/queues` |
| POST | `/applications/{application}/queues` |
| POST | `/caches/{cache}/restart` |
| POST | `/caches/{cache}/pause` |
| POST | `/caches/{cache}/resume` |
| POST | `/queues/autoscale` |
| POST | `/queues/{queue}/purge` |
| POST | `/queues/{queue}/pause` |
| POST | `/queues/{queue}/resume` |
| GET | `/queues/alerts/states` |
| DELETE | `/queues/alerts/states` |
| DELETE | `/queues/alerts/states/{queue}` |
| POST | `/queues/alerts` |
| POST | `/queues/history/sample` |
| GET | `/queues/{queue}/scale-hint` |
| GET | `/queues/{queue}/history/export` |
| GET | `/queues/{queue}/history` |
| GET | `/queues/{queue}/depth` |
| GET | `/queues/{queue}` |
| PATCH | `/queues/{queue}` |
| DELETE | `/queues/{queue}` |
| GET | `/resources/{kind}/{name}/grants` |
| POST | `/resources/{kind}/{name}/grants` |
| DELETE | `/resources/{kind}/{name}/grants/{grant}` |
| POST | `/approvals/bulk` |
| GET | `/usage` |
| POST | `/backups/alert` |
| GET | `/usage/api` |
| GET | `/usage/api/series` |
| GET | `/usage/api/spikes` |
| GET | `/usage/api/series/export` |
| GET | `/usage/api/spikes/export` |
| GET | `/usage/api/export` |
| POST | `/usage/alerts` |
| POST | `/usage/digest` |
| GET | `/usage/export` |
| GET | `/usage/current` |
| GET | `/notifications` |
| GET | `/audit-logs` |
| GET | `/audit-logs/export` |
| POST | `/audit-logs/prune` |
| POST | `/audit-logs/checkpoint` |
| GET | `/audit-logs/verify` |
| GET | `/deployments/{deployment}/logs/search` |
| GET | `/deployments/{deployment}/logs` |
| POST | `/deployments/{deployment}/retry` |
| GET | `/approvals` |
| GET | `/approvals/{approval}` |
| POST | `/approvals/{approval}/approve` |
| POST | `/approvals/{approval}/reject` |
| POST | `/approvals/{approval}/amend` |
| POST | `/approvals/{approval}/ask` |
| POST | `/deployments/{deployment}/approve` |
| POST | `/deployments/{deployment}/reject` |
| POST | `/deployments/{deployment}/cancel` |
| GET | `/users` |
| POST | `/users` |
| GET | `/users/{user}` |
| PATCH | `/users/{user}` |
| DELETE | `/users/{user}` |
| GET | `/organizations/{organization}/audit-subscriptions` |
| POST | `/organizations/{organization}/audit-subscriptions` |
| PATCH | `/organizations/{organization}/audit-subscriptions/{subscription}` |
| DELETE | `/organizations/{organization}/audit-subscriptions/{subscription}` |
| GET | `/organizations/{organization}/audit-subscriptions/{subscription}/deliveries` |
| POST | `/organizations/{organization}/audit-subscriptions/{subscription}/test` |
| POST | `/organizations/{organization}/audit-subscriptions/{subscription}/dispatch` |
| GET | `/organizations/{organization}/roles` |
| POST | `/organizations/{organization}/roles` |
| PATCH | `/organizations/{organization}/roles/{role}` |
| DELETE | `/organizations/{organization}/roles/{role}` |
| GET | `/organizations/{organization}/secrets` |
| PUT | `/organizations/{organization}/secrets` |
| DELETE | `/organizations/{organization}/secrets/{key}` |
| GET | `/organizations/{organization}/github` |
| PUT | `/organizations/{organization}/github` |
| DELETE | `/organizations/{organization}/github` |
| GET | `/organizations/{organization}/github/repositories` |
| GET | `/organizations/{organization}/github/branches` |
| GET | `/organizations/{organization}/github/detection` |
| POST | `/organizations/{organization}/importers/forge/preview` |
| POST | `/organizations/{organization}/importers/forge/import` |
| POST | `/organizations/{organization}/importers/heroku/preview` |
| POST | `/organizations/{organization}/importers/heroku/import` |
| POST | `/organizations/{organization}/importers/laravel-cloud/preview` |
| POST | `/organizations/{organization}/importers/laravel-cloud/import` |
| POST | `/webhooks/bitbucket/{token}` |
| GET | `/maintenance` |
| POST | `/maintenance/log-sink` |
| POST | `/maintenance/log-sink/prune` |
| POST | `/maintenance/build-cache/prune` |
| POST | `/maintenance/secrets/reseal` |
| GET | `/organizations/{organization}/gitlab` |
| PUT | `/organizations/{organization}/gitlab` |
| DELETE | `/organizations/{organization}/gitlab` |
| GET | `/organizations/{organization}/gitlab/projects` |
| GET | `/organizations/{organization}/gitlab/branches` |
| GET | `/organizations/{organization}/bitbucket` |
| PUT | `/organizations/{organization}/bitbucket` |
| DELETE | `/organizations/{organization}/bitbucket` |
| GET | `/organizations/{organization}/bitbucket/repositories` |
| GET | `/organizations/{organization}/bitbucket/branches` |
| GET | `/organizations/{organization}/members` |
| POST | `/organizations/{organization}/members` |
| GET | `/organizations/{organization}/invitations` |
| POST | `/organizations/{organization}/invitations` |
| POST | `/organizations/{organization}/invitations/{invitation}/resend` |
| DELETE | `/organizations/{organization}/invitations/{invitation}` |
| PATCH | `/organizations/{organization}/members/{membership}` |
| DELETE | `/organizations/{organization}/members/{membership}` |
| GET | `/tokens` |
| POST | `/tokens` |
| POST | `/tokens/{token}/rotate` |
| PATCH | `/tokens/{token}` |
| DELETE | `/tokens/{token}` |
| GET | `/environments/{environment}/releases` |
| POST | `/environments/{environment}/clone` |
| GET | `/environments/{environment}/variables` |
| PUT | `/environments/{environment}/variables` |
| DELETE | `/environments/{environment}/variables/{key}` |
| GET | `/environments/{environment}/variables/export` |
| POST | `/environments/{environment}/variables/import` |
| GET | `/environments/{environment}/variables/diff` |
| POST | `/environments/{environment}/secrets/promote` |
| GET | `/environments/{environment}/secrets` |
| PUT | `/environments/{environment}/secrets` |
| DELETE | `/environments/{environment}/secrets/{key}` |
| POST | `/webhooks/gitlab` |
| POST | `/webhooks/github` |
| POST | `/applications/{application}/resources/{kind}/{name}/preview` |
| GET | `/applications/{application}/activity.csv` |
| GET | `/databases/{database}/activity.csv` |
| GET | `/caches/{cache}/activity.csv` |
| GET | `/queues/{queue}/activity.csv` |
| GET | `/buckets/{bucket}/activity.csv` |
| GET | `/environments/{environment}/activity.csv` |
| GET | `/organizations/{organization}/activity.csv` |
| GET | `/routes/{host}/activity.csv` |
| GET | `/environments/{environment}/health-history/export` |
| GET | `/environments/{environment}/events/export` |
| GET | `/databases/{database}/slow-queries/export` |
| GET | `/caches/{cache}/keys/export` |
| GET | `/applications/export` |
| GET | `/applications/{application}/environments/export` |
| GET | `/organizations/export` |
| GET | `/organizations/{organization}/invitations/export` |
| GET | `/organizations/{organization}/audit-deliveries/export` |
| GET | `/organizations/{organization}/members/export` |
| GET | `/environments/{environment}/members/export` |
| GET | `/environments/{environment}/deployments/export` |
| GET | `/users/export` |
| GET | `/tokens/export` |
| GET | `/databases/{database}/backups/export` |
| GET | `/applications/{application}/buckets/export` |
| GET | `/routes/export` |
| GET | `/certificates/export` |
| GET | `/scheduled-runs/export` |
| GET | `/queues/alerts/states/export` |
| GET | `/scim/v2/ServiceProviderConfig` |
| GET | `/scim/v2/ResourceTypes` |
| GET | `/scim/v2/Schemas` |
| GET | `/scim/v2/Users` |
| POST | `/scim/v2/Users` |
| GET | `/scim/v2/Users/{id}` |
| PUT | `/scim/v2/Users/{id}` |
| PATCH | `/scim/v2/Users/{id}` |
| DELETE | `/scim/v2/Users/{id}` |
| GET | `/scim/v2/Groups` |
| POST | `/scim/v2/Groups` |
| GET | `/scim/v2/Groups/{id}` |
| PATCH | `/scim/v2/Groups/{id}` |

## MCP resources

| URI | Contents |
| --- | --- |
| `stratus://applications` | All applications |
| `stratus://environments` | Environments with app, replicas, and scale-to-zero |
| `stratus://usage` | 7-day resource usage totals |
| `stratus://usage/current` | Live resource usage |
| `stratus://usage/api` | 7-day API attribution per token/client |
| `stratus://usage/api/series` | 7-day daily API request series |
| `stratus://usage/api/spikes` | Current token usage spikes |
| `stratus://tokens` | Token inventory with request counts |
| `stratus://approvals` | Pending approvals |
| `stratus://organizations` | Organizations |
| `stratus://audit` | 50 most recent audit events |
| `stratus://notifications` | 50 most recent webhook deliveries |

## MCP prompts

| Prompt | Arguments |
| --- | --- |
| `deploy_environment` | environment |
| `create_preview` | application, pull_request, branch |
| `inspect_usage` | days |
| `troubleshoot_environment` | environment |
| `review_approvals` | — |
| `review_token_hygiene` | — |
| `review_fleet_usage` | days |
| `review_audit` | limit |
| `review_environments` | — |
| `review_webhook_failures` | — |

## MCP tools

Profiles filter discovery only: `read` exposes read-only tools, `deploy` adds
deploy/rollback/restart/env operations, and `admin` (default) exposes all.
Server-side scopes, effect gates, budgets, approvals, client and IP pins are
always enforced.

<details><summary>290 tool names</summary>

- `abort_canary`
- `add_member`
- `approve_deployment`
- `archive_logs`
- `audit_checkpoint`
- `audit_verify`
- `auto_upsize_cache`
- `autoscale_queues`
- `bulk_decide_approvals`
- `cancel_deployment`
- `cleanup_backups`
- `clear_all_queue_alert_states`
- `clear_all_route_alert_states`
- `clear_environment_registry`
- `clear_queue_alert_state`
- `clear_route_alert_state`
- `clone_database_from_backup`
- `clone_environment`
- `cluster_health`
- `command_logs`
- `compare_deployments`
- `connect_bitbucket`
- `connect_github`
- `connect_gitlab`
- `copy_bucket_object`
- `create_api_token`
- `create_audit_subscription`
- `create_backup`
- `create_bucket`
- `create_cache`
- `create_cluster`
- `create_database`
- `create_database_user`
- `create_organization`
- `create_preview`
- `create_queue`
- `create_role`
- `create_user`
- `database_activity`
- `database_maintenance`
- `database_parameter_history`
- `database_parameters`
- `database_slow_queries`
- `decide_approval`
- `delete_api_token`
- `delete_application`
- `delete_audit_subscription`
- `delete_backup`
- `delete_bucket`
- `delete_bucket_object`
- `delete_bucket_prefix`
- `delete_cache`
- `delete_cache_key`
- `delete_cache_pattern`
- `delete_cluster`
- `delete_command`
- `delete_database`
- `delete_database_user`
- `delete_organization`
- `delete_preview`
- `delete_queue`
- `delete_role`
- `delete_user`
- `deploy`
- `deployment_durations`
- `detect_github_repository`
- `diff_env_vars`
- `disable_maintenance`
- `disable_reverb`
- `disconnect_bitbucket`
- `disconnect_github`
- `disconnect_gitlab`
- `dispatch_audit_subscription`
- `duplicate_application`
- `enable_maintenance`
- `enable_reverb`
- `environment_doctor`
- `export_application`
- `export_deployment_durations`
- `export_log_archives`
- `export_organization_activity`
- `export_queue_history`
- `export_resource_activity`
- `export_route_traffic`
- `export_usage`
- `flush_cache`
- `forget_failed_job`
- `get_api_usage`
- `get_api_usage_series`
- `get_api_usage_spikes`
- `get_application_overview`
- `get_approval`
- `get_backup_schedule`
- `get_bitbucket_connection`
- `get_bucket_object`
- `get_cache`
- `get_cache_history`
- `get_cache_key`
- `get_cache_stats`
- `get_canary`
- `get_database`
- `get_database_stats`
- `get_deploy_hook`
- `get_deployment`
- `get_deployment_logs`
- `get_domain_certificate`
- `get_environment_health`
- `get_environment_metrics`
- `get_environment_status`
- `get_github_connection`
- `get_gitlab_connection`
- `get_log_archive`
- `get_maintenance`
- `get_maintenance_status`
- `get_metrics`
- `get_organization_overview`
- `get_queue`
- `get_queue_depth`
- `get_queue_history`
- `get_reverb`
- `get_usage`
- `import_application`
- `import_forge_site`
- `import_heroku_app`
- `import_laravel_cloud_application`
- `invite_member`
- `issue_domain_certificate`
- `issue_route_certificate`
- `list_application_members`
- `list_applications`
- `list_approvals`
- `list_audit_logs`
- `list_audit_subscription_deliveries`
- `list_audit_subscriptions`
- `list_backups`
- `list_bitbucket_branches`
- `list_bitbucket_repositories`
- `list_bucket_objects`
- `list_buckets`
- `list_cache_keys`
- `list_caches`
- `list_clusters`
- `list_commands`
- `list_database_extensions`
- `list_database_tables`
- `list_database_users`
- `list_databases`
- `list_deployments`
- `list_env_secrets`
- `list_env_vars`
- `list_environment_events`
- `list_environment_members`
- `list_environment_pods`
- `list_environments`
- `list_failed_jobs`
- `list_github_branches`
- `list_github_repositories`
- `list_gitlab_branches`
- `list_gitlab_projects`
- `list_invitations`
- `list_log_archives`
- `list_members`
- `list_notification_deliveries`
- `list_org_secrets`
- `list_organizations`
- `list_previews`
- `list_queue_alert_states`
- `list_queues`
- `list_releases`
- `list_resource_grants`
- `list_roles`
- `list_route_alert_states`
- `list_route_alerts`
- `list_route_wakes`
- `list_routes`
- `list_scheduled_runs`
- `list_users`
- `lock_environment`
- `logs`
- `pause_cache`
- `pause_database`
- `pause_environment`
- `pause_queue`
- `presign_bucket_object`
- `presign_bucket_upload`
- `preview_bucket_object`
- `preview_forge_import`
- `preview_heroku_import`
- `preview_laravel_cloud_import`
- `preview_retention`
- `promote_canary`
- `promote_database_replica`
- `promote_environment_secrets`
- `protect_environment`
- `prune_audit_logs`
- `prune_build_cache`
- `prune_deployments`
- `prune_log_archives`
- `prune_log_sink`
- `prune_metric_samples`
- `prune_previews`
- `prune_registry`
- `prune_reverbs`
- `purge_environment_cache`
- `purge_failed_jobs`
- `purge_queue`
- `put_bucket_object`
- `queue_scale_hint`
- `redeliver_audit_subscription`
- `refresh_preview_database`
- `reject_deployment`
- `remove_application_member`
- `remove_environment_member`
- `remove_member`
- `remove_resource_grant`
- `remove_route_certificate`
- `reseal_secrets`
- `resend_invitation`
- `reset_database_slow_queries`
- `restart_cache`
- `restart_database`
- `restore_database_to_time`
- `resume_cache`
- `resume_database`
- `resume_environment`
- `resume_queue`
- `retry_all_failed_jobs`
- `retry_deployment`
- `retry_failed_job`
- `retry_notification_delivery`
- `revoke_deploy_hook`
- `revoke_invitation`
- `rollback_environment`
- `rotate_api_token`
- `rotate_database_user`
- `rotate_deploy_hook`
- `run_command`
- `run_log_sink`
- `run_scheduled_task`
- `run_scheduler`
- `sample_cache_stats`
- `sample_environment_health`
- `sample_queue_depths`
- `sample_route_traffic`
- `search_deployment_logs`
- `search_log_archives`
- `search_resources`
- `send_backup_alerts`
- `send_certificate_alerts`
- `send_environment_health_alerts`
- `send_queue_alerts`
- `send_route_alerts`
- `send_usage_alerts`
- `send_usage_digest`
- `set_application_member`
- `set_database_parameter`
- `set_env_secret`
- `set_env_var`
- `set_environment_member`
- `set_environment_registry`
- `set_environment_registry_ecr`
- `set_org_secret`
- `set_resource_grant`
- `set_resource_preview`
- `start_canary`
- `status`
- `terminate_database_query`
- `test_audit_subscription`
- `test_notification`
- `test_organization_webhook`
- `test_route_alert`
- `unlock_environment`
- `unprotect_environment`
- `unset_env_secret`
- `unset_env_var`
- `unset_org_secret`
- `update_application`
- `update_audit_subscription`
- `update_bucket`
- `update_cache`
- `update_database`
- `update_environment`
- `update_organization`
- `update_preview`
- `update_queue`
- `update_role`
- `update_token`
- `upload_backup`
- `verify_backup`
- `verify_domain`

</details>

## Agent-relevant environment variables

| Variable | Default | Purpose |
| --- | --- | --- |
| `STRATUS_AUTH_REQUIRED` | `false` | Require bearer tokens on `/api` |
| `STRATUS_DASHBOARD_PASSWORD` | `unset` | Dashboard password gate |
| `STRATUS_API_RATE_LIMIT_PER_MINUTE` | `600` | Default per-token minute limit (0 disables) |
| `STRATUS_TOKEN_ROTATION_GRACE_HOURS` | `24` | Old hash overlap after rotation (0 disables) |
| `STRATUS_TOKEN_EXPIRY_ALERT_DAYS` | `7` | Expiry webhook/email window |
| `STRATUS_APPROVAL_TTL_HOURS` | `48` | Approval lifetime |
| `STRATUS_APPROVAL_REMINDER_HOURS` | `12` | Stale-approval reminder window |
| `STRATUS_WEBHOOK_SECRET` | `unset` | Fallback HMAC for organization webhooks |
| `STRATUS_API_COST_MICROS_PER_1K_REQUESTS` | `0` | Optional usage pricing |
| `STRATUS_API_USAGE_METERING` | `on` | Turn request metering off with 0 |
| `STRATUS_API_USAGE_SPIKE_FACTOR` | `3` | Spike multiplier vs prior week |
| `STRATUS_API_USAGE_SPIKE_MIN_REQUESTS` | `50` | Spike floor |
| `STRATUS_USAGE_RETENTION_DAYS` | `90` | Usage bucket retention |
| `STRATUS_NOTIFICATION_RETENTION_DAYS` | `30` | Webhook delivery retention |
| `STRATUS_AUDIT_RETENTION_DAYS` | `90` | Audit retention |
| `STRATUS_MCP_PROFILE` | `admin` | MCP discovery profile (read/deploy/admin) |

## Full variable index

See `docs/17-environment-variables.md` for all 207 variables and their source
files.

## CLI highlights

| Area | Commands |
| --- | --- |
| Apps/deploys | `ship`, `deploy`, `rollback`, `deployment-retry`, `deploy-approve`, `deploy-reject` |
| Approvals | `approvals`, `approval-show`, `approval-decide`, `approval-bulk` |
| Tokens | `tokens`, `token-create`, `token-update`, `token-rotate`, `token-delete` |
| Fleet usage | `usage-api`, `usage-api-export`, `usage-api-series`, `usage-api-spikes` |
| Audit | `audit`, `audit-subscriptions`, `audit-subscription-create/update/delete` |
| Webhooks | `org-webhook-test`, `notification-deliveries` |
| Agent setup | `mcp-config`, `usage-api-spikes`, `doctor` |

