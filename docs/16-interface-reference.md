# Interface reference

> Generated from `packages/api/openapi.yaml`, the running MCP server, and
> `stratus --help`.
> Counts: **363 REST operations**, **291 MCP tools**, **14 static + 14 templated
> resources**, **11 prompts**, **265 OpenAPI component definitions** (257 schemas),
> **307 CLI commands**.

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
| POST | `/applications/{application}/previews/webhook` |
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
| GET | `/deployments` |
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
| GET | `/usage/environments` |
| GET | `/usage/environments/export` |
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
| `stratus://applications` | All Stratus applications |
| `stratus://environments` | All environments with app, replicas, and scale-to-zero settings |
| `stratus://deployments` | The 50 most recent deployments across applications |
| `stratus://usage` | Usage totals for the last 7 days |
| `stratus://usage/current` | Live resource usage |
| `stratus://usage/api` | API requests attributed to each token and client over 7 days |
| `stratus://usage/environments` | Compute and API requests attributed per environment over 7 days |
| `stratus://usage/api/spikes` | Tokens whose last 24 hours dwarf their prior week |
| `stratus://usage/api/series` | Daily API request totals for the last 7 days |
| `stratus://tokens` | API token inventory with scopes, budgets, and 24h/30d request counts |
| `stratus://audit` | The 50 most recent audit events |
| `stratus://notifications` | The 50 most recent webhook deliveries across applications |
| `stratus://organizations` | All organizations |
| `stratus://approvals` | Pending decision requests, each bound to an artifact digest |
| `stratus://approvals/{id}` | One pending approval by id |
| `stratus://applications/{slug}/environments` | Environments for the application |
| `stratus://applications/{slug}/previews` | Pull-request previews for the application |
| `stratus://applications/{slug}/buckets` | Object storage buckets for the application |
| `stratus://applications/{slug}/databases` | Managed databases for the application |
| `stratus://applications/{slug}/caches` | Managed caches for the application |
| `stratus://applications/{slug}/queues` | Queue workers for the application |
| `stratus://applications/{slug}/members` | Explicit members for the application |
| `stratus://environments/{environment}/events` | Recent Kubernetes events for the environment |
| `stratus://environments/{environment}/logs` | Recent logs for the environment (text/plain) |
| `stratus://environments/{environment}/deployments` | Recent deployments for the environment |
| `stratus://environments/{environment}/releases` | Succeeded releases for the environment |
| `stratus://organizations/{slug}/members` | Members of the organization |
| `stratus://organizations/{slug}/invitations` | Pending invitations for the organization |

Resource URIs under `applications/{slug}`, `environments/{environment}`,
`organizations/{slug}`, and `approvals/{id}` are listed dynamically for the
organizations, applications, environments, and pending approvals visible to
the token.

## MCP prompts

| Prompt | Arguments |
| --- | --- |
| `deploy_environment` | environment |
| `create_preview` | application, pull_request, branch |
| `inspect_usage` | days |
| `review_deployments` | — |
| `review_environments` | — |
| `troubleshoot_environment` | environment |
| `review_approvals` | — |
| `review_webhook_failures` | — |
| `review_audit` | limit |
| `review_token_hygiene` | — |
| `review_fleet_usage` | days |

## MCP tools

Profiles filter discovery only: `read` exposes read-only tools, `deploy` adds
deploy/rollback/restart/env operations, and `admin` (default) exposes all.
Server-side scopes, effect gates, budgets, approvals, client and IP pins are
always enforced.

<details><summary>291 tool names</summary>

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
- `get_environment_usage`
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
| `STRATUS_AUTH_REQUIRED` | `false` (Helm chart sets `true`) | Require bearer tokens on `/api` and `/mcp` |
| `STRATUS_DASHBOARD_PASSWORD` | `unset` | Dashboard password gate |
| `STRATUS_API_RATE_LIMIT_PER_MINUTE` | `600` | Default per-token minute limit (0 disables) |
| `STRATUS_TOKEN_ROTATION_GRACE_HOURS` | `24` | Old hash overlap after rotation (0 disables) |
| `STRATUS_TOKEN_EXPIRY_ALERT_DAYS` | `7` | Expiry webhook/email window |
| `STRATUS_APPROVAL_TTL_HOURS` | `48` | Approval lifetime |
| `STRATUS_APPROVAL_REMINDER_HOURS` | `12` | Stale-approval reminder window |
| `STRATUS_WEBHOOK_SECRET` | `unset` | Fallback HMAC for organization webhooks |
| `STRATUS_API_COST_MICROS_PER_1K_REQUESTS` | `0` | API request pricing (micro-USD per 1,000 requests) |
| `STRATUS_COMPUTE_COST_MICROS_PER_REPLICA_HOUR` | `0` | Compute pricing (micro-USD per replica-hour) |
| `STRATUS_SCHEDULER_COST_MICROS_PER_HOUR` | `0` | Scheduler pricing (micro-USD per cronjob-hour) |
| `STRATUS_QUEUE_COST_MICROS_PER_WORKER_HOUR` | `0` | Queue pricing (micro-USD per worker-hour) |
| `STRATUS_DATABASE_COST_MICROS_PER_GIB_HOUR` | `0` | Database storage pricing (micro-USD per GiB-hour) |
| `STRATUS_CACHE_COST_MICROS_PER_MIB_HOUR` | `0` | Cache storage pricing (micro-USD per MiB-hour) |
| `STRATUS_API_USAGE_METERING` | `on` | Turn request metering off with 0 |
| `STRATUS_API_USAGE_SPIKE_FACTOR` | `3` | Spike multiplier vs prior week |
| `STRATUS_API_USAGE_SPIKE_MIN_REQUESTS` | `50` | Spike floor |
| `STRATUS_USAGE_RETENTION_DAYS` | `90` | Default usage bucket retention |
| `STRATUS_USAGE_RETENTION_MAX_DAYS` | `365` | Maximum organization usage retention |
| `STRATUS_NOTIFICATION_RETENTION_DAYS` | `30` | Webhook delivery retention |
| `STRATUS_AUDIT_RETENTION_DAYS` | `90` | Default audit retention |
| `STRATUS_AUDIT_RETENTION_MAX_DAYS` | `365` | Maximum organization audit retention |
| `STRATUS_MCP_PROFILE` | `admin` | MCP discovery profile (read/deploy/admin) |

## Full variable index

See `docs/17-environment-variables.md` for all 232 variables and their source
files.

## Client models

265 OpenAPI component definitions (257 schemas plus
parameters, responses, and security schemes) back the spec and generated
Rust/TS clients.

<details><summary>Component names</summary>

- `ScimBearer`
- `bearerAuth`
- `ApplicationSlug`
- `OrganizationSlug`
- `EnvironmentSlug`
- `Limit`
- `Offset`
- `ValidationError`
- `Organization`
- `CreateOrganization`
- `UpdateOrganization`
- `Application`
- `Cluster`
- `User`
- `Membership`
- `Invitation`
- `Domain`
- `PendingSummary`
- `PendingChanges`
- `FailedJobs`
- `EnvironmentReplicas`
- `DeploymentStatus`
- `EnvironmentStatus`
- `PodMetrics`
- `LatestDeployment`
- `EnvironmentMetrics`
- `HealthHistory`
- `ApplicationMemberSummary`
- `Command`
- `OverviewApplication`
- `OverviewEnvironment`
- `OverviewLatestDeployment`
- `OverviewDeployments`
- `OverviewResources`
- `ApplicationOverview`
- `OrganizationUsage`
- `OverviewOrganization`
- `OrganizationOverviewApplication`
- `OrganizationOverviewTotals`
- `OrganizationOverview`
- `OrganizationRole`
- `TokenSummary`
- `TokenCreated`
- `CreateApplication`
- `BuildPlan`
- `Environment`
- `CreateEnvironment`
- `UpdateEnvironment`
- `ManagedResource`
- `CreateDatabase`
- `BulkApprovalDecision`
- `BulkDecisionResult`
- `Pricing`
- `UsageTotal`
- `UsageReport`
- `CurrentUsage`
- `ApiUsageClient`
- `ApiUsageToken`
- `ApiUsagePoint`
- `ApiUsageSpike`
- `ApiUsageReport`
- `EnvironmentUsage`
- `EnvironmentUsageReport`
- `Bucket`
- `ResourceGrant`
- `EnvironmentMember`
- `ApplicationMember`
- `DomainCertificate`
- `CreateCache`
- `Backup`
- `Preview`
- `CreatePreview`
- `DeployRequest`
- `Deployment`
- `ScheduledTaskResult`
- `ScheduledRun`
- `ScheduledRuns`
- `RetentionMatch`
- `RetentionDeployments`
- `RetentionPreviews`
- `RetentionMetricSamples`
- `OrganizationRetention`
- `RetentionPreview`
- `CertificateSummary`
- `Route`
- `RoutePage`
- `RouteWake`
- `RouteWakes`
- `AuditEntry`
- `RouteAlertState`
- `RouteAlertStates`
- `RouteAlertHistory`
- `RouteAlertCleared`
- `HostAlertCleared`
- `RouteAlertsSent`
- `RouteSampleResult`
- `EnvironmentPauseState`
- `EnvironmentLockState`
- `EnvironmentPendingDiscarded`
- `EnvironmentMaintenance`
- `CanaryStatus`
- `CanarySummary`
- `CanaryStartResult`
- `CanaryPromoted`
- `CommandQueued`
- `Pod`
- `EnvironmentEvent`
- `SchedulerRun`
- `EnvironmentRestart`
- `DeployHook`
- `NotificationDeliveryRecord`
- `NotificationTest`
- `NotificationRetry`
- `DoctorCheck`
- `DoctorCounts`
- `DoctorReport`
- `RuntimeSummary`
- `EnvironmentDoctor`
- `CachePurge`
- `LogDrainRun`
- `HealthSample`
- `ApplicationMemberSet`
- `DatabaseRestore`
- `DatabaseMaintenanceResult`
- `DatabaseExtension`
- `DatabaseActivity`
- `DatabaseParameter`
- `DatabaseParameters`
- `AuditChange`
- `DatabaseParameterHistory`
- `DatabaseTable`
- `DatabaseTerminate`
- `DatabaseReset`
- `SlowQuery`
- `SlowQueries`
- `DatabaseStats`
- `DatabaseUser`
- `DatabaseRestart`
- `DatabasePromote`
- `BackupCleanup`
- `BackupSchedule`
- `BackupUpload`
- `BackupClone`
- `BackupRestore`
- `BackupVerify`
- `CacheStats`
- `CacheKey`
- `CacheKeys`
- `CacheValue`
- `CachePatternDelete`
- `CacheKeyDelete`
- `CacheFlush`
- `CacheRestart`
- `CacheSample`
- `CacheStatSample`
- `CacheHistory`
- `CacheUpsize`
- `QueueChange`
- `QueueChanges`
- `QueueScaleHint`
- `QueueDepthSample`
- `QueueAlertState`
- `QueueAlertStates`
- `QueueAlertCleared`
- `QueueAlertStateCleared`
- `QueueAlertsSent`
- `QueueSample`
- `QueuePurged`
- `QueueDepth`
- `CertificateAlerts`
- `BucketObject`
- `BucketObjects`
- `BucketUpload`
- `BucketRawUpload`
- `BucketPrefixDelete`
- `BucketCopy`
- `BucketPreview`
- `BucketPresign`
- `EnvironmentMemberRow`
- `EnvironmentProtection`
- `RegistryAttach`
- `ReverbStatus`
- `ReverbPrune`
- `FailedJobRetry`
- `FailedJobForget`
- `FailedJobError`
- `FailedJobRetryAll`
- `EnvironmentVariables`
- `EnvironmentSecrets`
- `VariablePair`
- `VariableChange`
- `SecretDiff`
- `EnvironmentVariableDiff`
- `SecretsPromote`
- `PreviewDatabase`
- `PreviewPruneRow`
- `PreviewPrune`
- `PreviewWebhook`
- `ImportApplication`
- `ImportDomain`
- `ImportEnvironment`
- `ImportResource`
- `ImportBucket`
- `ImportReverb`
- `ImportPreview`
- `ImportSkipped`
- `ApplicationImport`
- `MembershipAdd`
- `MembershipUpdate`
- `InvitationCreated`
- `AuditLogRecord`
- `AuditPrune`
- `AuditSubscription`
- `AuditDelivery`
- `AuditTestResult`
- `AuditDispatchResult`
- `OrganizationSecrets`
- `GitConnection`
- `GithubRepository`
- `GitlabProject`
- `BitbucketRepository`
- `Branch`
- `RepositoryDetection`
- `ForgeSite`
- `ForgePreview`
- `HerokuApp`
- `HerokuPreview`
- `CloudApp`
- `CloudPreview`
- `DeploymentSummary`
- `ConfigChange`
- `ConfigChanges`
- `DeploymentCompare`
- `DeploymentPrune`
- `LogMatch`
- `LogGroupLine`
- `LogGroup`
- `DeploymentLogSearch`
- `DeployAccepted`
- `Approval`
- `DeploymentDurations`
- `MaintenanceLogSink`
- `MaintenanceBuildCache`
- `MaintenanceStatus`
- `LogSinkReport`
- `LogSinkPrune`
- `BuildCachePrune`
- `SecretsReseal`
- `Release`
- `RegistryPruneReport`
- `RegistryPrune`
- `SentCount`
- `ScimList`
- `ScimName`
- `ScimEmail`
- `ScimRoleGroup`
- `ScimMeta`
- `ScimUser`
- `ScimGroupMember`
- `ScimGroup`
- `ScimCapability`
- `ScimAuthScheme`
- `ScimServiceConfig`
- `AuditCheckpointResult`
- `AuditVerifyResult`

</details>

## CLI command index

| Command | Description |
| --- | --- |
| `status` | Show control-plane health |
| `search` | Search applications, environments, resources, buckets, and domains |
| `routes` | List gateway routes (host -> application/environment) |
| `routes-issue` | Issue or renew the certificate for a routed host |
| `routes-remove-tls` | Remove a routed host's certificate without deleting its domain |
| `routes-sample` | Record a traffic sample for every routed host now |
| `routes-alerts` | Send gateway threshold alerts now |
| `health-alerts` | Alert application owners about unready environments |
| `certificates-alerts` | Email/webhook owners about certificates close to expiry |
| `routes-alerts-history` | List recent route alert deliveries |
| `routes-alerts-states` | Show current route alert dedupe windows |
| `routes-alert-state-clear` | Clear a host's route alert dedupe window |
| `routes-alert-states-clear-all` | Clear every route alert dedupe window |
| `routes-wakes` | List recent scale-to-zero wakes |
| `routes-traffic-export` | Download sampled gateway traffic as CSV |
| `schedules` | Show the last run of each scheduled maintenance task |
| `schedules-retention-preview` | Preview what retention tasks would delete without deleting anything |
| `schedules-run` | Run one scheduled maintenance task now |
| `auth` | Authenticate this machine with a control plane |
| `users` | List users |
| `user-create` | Create a user |
| `user-password` | Set a user's dashboard password |
| `user-delete` | Delete a user and their memberships |
| `members` | List organization members |
| `roles` | List custom roles for an organization |
| `role-create` | Create a named custom role backed by a built-in role |
| `role-update` | Replace a custom role's permissions |
| `role-delete` | Delete a custom role that no member or invitation uses |
| `member-add` | Add a user to an organization |
| `member-role` | Change a member's role |
| `member-remove` | Remove a member from an organization |
| `invite` | Invite someone to an organization; prints the one-time link |
| `invitations` | List pending organization invitations |
| `invitation-revoke` | Revoke a pending invitation |
| `invitation-resend` | Regenerate a pending invitation's one-time link |
| `audit-subscriptions` | List an organization's audit webhook subscriptions |
| `audit-subscription-create` | Create an audit webhook subscription |
| `audit-subscription-update` | Update an audit webhook subscription |
| `audit-subscription-delete` | Delete an audit webhook subscription |
| `audit-subscription-deliveries` | List recent delivery attempts for an audit webhook |
| `audit-subscription-test` | Send a sample event to an audit webhook |
| `audit-subscription-dispatch` | Deliver pending audit events to a subscription now |
| `audit-subscription-redeliver` | Re-send the newest matching audit event to one subscription |
| `clusters` | List registered clusters |
| `cluster-add` | Register a Kubernetes cluster from a kubeconfig file |
| `cluster-remove` | Remove a registered cluster |
| `cluster-health` | Check a registered cluster |
| `tokens` | List API tokens |
| `token-create` | Create an API token (plaintext is printed once) |
| `token-update` | Change a token's scopes, budget, expiry, clients, or approval policy |
| `token-delete` | Delete an API token |
| `token-rotate` | Rotate a token, returning the new plaintext once |
| `ship` | Create an application, environment, and first deployment |
| `deploy` | Deploy an environment |
| `rollback` | Roll an environment back to its last succeeded image |
| `releases` | List succeeded releases for an environment |
| `deployments-prune` | Delete terminal deployment history older than the retention window |
| `env-clone` | Clone an environment |
| `mcp-config` | Print a ready-to-paste MCP client configuration for this install |
| `approvals` | List approval requests |
| `approval-show` | Show one approval, its digest, expiry, and signed link |
| `approval-decide` | Decide an approval: approve, reject, amend, or ask |
| `approval-bulk` | Decide several approvals at once: approve or reject |
| `deploy-approve` | Approve a deployment that is awaiting approval |
| `deploy-reject` | Reject a deployment that is awaiting approval |
| `restart` | Restart an environment's pods |
| `scheduler-run` | Run the environment's scheduler command once as a Job |
| `doctor` | Check an environment's configuration against the runtime rules |
| `secrets-promote` | Move sensitive variables from the environment spec into its Secret |
| `org-secrets` | Organization-wide secrets injected into every environment |
| `org-secret-set` | Set an organization secret |
| `org-secret-delete` | Remove an organization secret |
| `github-status` | Show the organization's GitHub connection status |
| `github-connect` | Connect a GitHub token (validated, sealed at rest) |
| `github-disconnect` | Disconnect the organization's GitHub token |
| `github-repos` | List GitHub repositories the token can push to |
| `github-branches` | List branches for a repository (owner/name) |
| `github-detect` | Detect the runtime from a repository's root files |
| `forge-preview` | Preview sites on a Laravel Forge server |
| `ops-status` | Show platform maintenance settings |
| `log-sink-run` | Copy retained logs to the sink now (or dry-run) |
| `log-sink-prune` | Delete sink objects beyond retention (or dry-run) |
| `build-cache-prune` | Measure and prune the shared BuildKit cache |
| `secrets-reseal` | Re-seal secrets at rest with the current key |
| `gitlab-status` | Show the organization's GitLab connection status |
| `gitlab-connect` | Connect a GitLab token (validated, sealed at rest) |
| `gitlab-disconnect` | Disconnect the organization's GitLab token |
| `gitlab-projects` | List GitLab projects the token can see |
| `gitlab-branches` | List branches for a GitLab project |
| `bitbucket-status` | Show the organization's Bitbucket connection status |
| `bitbucket-connect` | Connect a Bitbucket access token (validated, sealed at rest) |
| `bitbucket-disconnect` | Disconnect the organization's Bitbucket token |
| `bitbucket-repos` | List Bitbucket repositories the token can see |
| `bitbucket-branches` | List branches for a Bitbucket repository |
| `forge-import` | Import one Laravel Forge site as an application |
| `heroku-preview` | Preview Heroku apps and their config var counts |
| `heroku-import` | Import one Heroku app with its config vars |
| `cloud-preview` | Preview Laravel Cloud applications and environment counts |
| `cloud-import` | Import one Laravel Cloud application with its environments |
| `purge-cache` | Purge the gateway's cached responses for an environment |
| `deploy-hook` | Show, rotate, or revoke an environment's public deploy hook |
| `reverb-prune` | Delete Reverb resources whose environment no longer exists |
| `reverb` | Show, enable, or disable managed Reverb for an environment |
| `env-health` | Show readiness samples and uptime for an environment |
| `env-health-sample` | Record readiness samples for every environment now |
| `env-export` | Download non-secret environment variables as a `.env` file |
| `env-import` | Merge a `.env` file into an environment |
| `protect` | Require HTTP Basic auth for an environment's hosts |
| `unprotect` | Remove HTTP Basic auth from an environment |
| `registry-set` | Attach private registry credentials for an environment's image |
| `registry-clear` | Remove an environment's registry credentials |
| `registry-ecr` | Attach AWS ECR credentials; temporary tokens refresh automatically |
| `registry-prune` | Report or delete old image tags from the registry |
| `domains` | List custom domains for an environment |
| `domain-add` | Attach a custom domain |
| `domain-remove` | Remove a custom domain |
| `domain-verify` | Check DNS resolution for a custom domain |
| `domain-certificate` | Show a domain's certificate |
| `domain-certificate-issue` | Issue or renew a domain certificate |
| `deployment` | Show a deployment |
| `deployment-logs` | Print build logs for a deployment, optionally filtering by text |
| `deployment-cancel` | Cancel a queued or running deployment |
| `deployments-durations` | Summarize deployment durations for an environment |
| `deployments-durations-export` | Download per-deployment durations as CSV |
| `deploy-compare` | Compare two deployments' image, digest, and commit |
| `logs` | Stream logs for an environment |
| `logs-archive` | Capture an environment's current logs into the archive |
| `logs-archives` | List archived log chunks (metadata only) |
| `logs-archive-export` | Download retained log chunks as newline-delimited JSON |
| `logs-archive-search` | Search retained log chunks for a case-insensitive substring |
| `logs-archive-show` | Print one archived log chunk |
| `logs-archive-prune` | Delete archived logs older than N days |
| `metrics` | Show Prometheus metrics |
| `metrics-prune` | Prune old metric samples (dry run unless --confirm) |
| `events` | Show recent Kubernetes events for an environment |
| `usage` | Show hourly usage totals |
| `resource-grants` | List explicit grants on a database, cache, or queue |
| `resource-grant-add` | Grant a user access to one managed resource |
| `resource-grant-remove` | Remove a managed-resource grant |
| `usage-export` | Download the usage report as CSV |
| `usage-api` | Show API requests attributed to each token and client |
| `usage-api-series` | Show daily API request totals |
| `usage-api-spikes` | Show tokens whose API usage spiked versus the prior week |
| `usage-environments` | Show compute and API requests attributed per environment |
| `usage-api-export` | Download the per-token/client API usage report as CSV |
| `fleet` | One-screen agent-fleet overview: usage, approvals, spikes, expiring tokens |
| `notification-deliveries` | List recent notification deliveries across applications |
| `audit` | Show recent audit events |
| `audit-export` | Download the audit log as CSV |
| `resource-activity` | Download one resource's audit timeline as CSV |
| `org-activity` | Download an organization's audit stream as CSV |
| `audit-checkpoint` | Hash and store the audit rows since the newest checkpoint |
| `audit-verify` | Recompute the newest audit checkpoint and report whether it matches |
| `audit-prune` | Dry-run or delete audit events older than N days |
| `previews-prune` | Dry-run or delete previews older than N days |
| `deployment-retry` | Retry a deployment using its stored image |
| `orgs` | List organizations |
| `org-create` | Create an organization |
| `org-overview` | Show usage summary for an organization |
| `org-update` | Update an organization's name, slug, or quotas |
| `org-webhook-test` | Send a sample event to the organization webhook |
| `org-delete` | Delete an empty organization |
| `apps` | List applications |
| `app-update` | Update an application's repository or branch |
| `app-route-alert-test` | Send a sample route alert to the application's notification channels |
| `app-duplicate` | Copy an application's configuration and environments |
| `app-overview` | Show usage and deployment summary for an application |
| `app-members` | List explicit members for an application |
| `app-member-add` | Add or update an application member |
| `app-member-remove` | Remove an application member |
| `notifications` | List recent notification deliveries for an application |
| `app-import` | Import an application manifest: app config plus paused environments |
| `app-export` | Export an application manifest as JSON |
| `app-delete` | Delete an application and its environments |
| `envs` | List environments for an application |
| `env-members` | List explicit grants for an environment |
| `env-member-add` | Grant a user access to one environment |
| `env-member-remove` | Remove an environment grant |
| `env-create` | Create an environment and its Kubernetes objects |
| `env-delete` | Delete an environment and its Kubernetes objects |
| `env-vars` | List an environment's non-secret variables |
| `env-vars-diff` | Compare non-secret variables with another environment |
| `env-status` | Show environment deployment and linked-resource readiness with captured scheduled wake times and next wake time |
| `env-pods` | List pods for an environment |
| `env-metrics` | Show a metrics summary for an environment |
| `env-run` | Run a one-off command in an environment |
| `env-commands` | List recent one-off commands for an environment |
| `env-command-logs` | Print logs for a one-off command |
| `env-command-delete` | Delete a one-off command Job |
| `env-canary` | Show the canary image and readiness for an environment |
| `env-canary-start` | Start a canary Deployment with a candidate image |
| `env-canary-promote` | Promote the canary image to the environment |
| `env-canary-abort` | Discard the canary Deployment |
| `env-lock` | Refuse deploys, rollbacks, retries, and canary promotes |
| `env-unlock` | Allow deployments again |
| `env-pause` | Scale an environment to zero and serve a paused page |
| `env-resume` | Resume a paused environment |
| `env-maintenance` | Show maintenance mode for an environment |
| `env-maintenance-on` | Serve a maintenance page from the gateway |
| `env-maintenance-off` | Disable maintenance mode |
| `env-set` | Set environment variables (merged): KEY=VALUE ... |
| `env-unset` | Remove an environment variable |
| `env-secrets` | List secret keys for an environment (values are never returned) |
| `env-secret-set` | Set environment secrets (merged): KEY=VALUE ... |
| `env-secret-unset` | Remove one environment secret |
| `databases` | List managed databases for an application |
| `database-create` | Create a managed database |
| `database-delete` | Delete a managed database |
| `database-restart` | Restart a managed database's pods |
| `database-promote-replica` | Promote a read replica to primary (one-way; stops the old primary) |
| `database-pause` | Stop a managed database, keeping its data |
| `database-resume` | Start a paused database |
| `database` | Show one managed database |
| `database-update` | Update a database's storage, extensions, or backup retention |
| `database-users` | List extra database users |
| `database-user-create` | Create a read-only or read-write database user |
| `database-user-rotate` | Rotate a database user's password and return the new URL |
| `database-user-delete` | Drop a database user |
| `usage-digest` | Email the 30-day usage digest to organizations with a notification email |
| `usage-alerts` | Send usage threshold alerts now |
| `notification-retry` | Re-send a stored notification delivery |
| `notification-test` | Send a test notification for an application |
| `backups-alert` | Email organizations whose databases have failed or stale backups |
| `database-stats` | Show a database's size, connections, tables, and cache-hit statistics |
| `database-slow-queries-reset` | Clear pg_stat_statements for a managed database |
| `database-slow-queries` | List the slowest statements by total execution time |
| `database-tables` | List tables with row counts and sizes |
| `database-parameters` | List editable PostgreSQL parameters |
| `database-parameter-set` | Set an editable PostgreSQL parameter |
| `database-parameter-history` | Show recent parameter changes for a database |
| `database-activity` | List active database queries with state and duration |
| `database-terminate` | Terminate one active backend by PID |
| `database-extensions` | List installed PostgreSQL extensions |
| `database-maintenance` | Run VACUUM (ANALYZE) or ANALYZE on a database or table |
| `cache-restart` | Restart a cache's pods |
| `cache-stats` | Show a cache's live memory, key, and hit statistics |
| `cache-keys` | List keys matching a pattern with their type and TTL |
| `cache-key-get` | Show a key's type, TTL, and value preview |
| `cache-history` | Show sampled memory/key history for a cache |
| `cache-sample` | Record a stat sample for every cache now |
| `cache-key-delete` | Delete one key from a cache |
| `cache-delete-pattern` | Delete up to a limit of keys matching a glob pattern |
| `cache-flush` | Delete all keys in a cache |
| `cache-auto-upsize` | Grow a cache when its sampled memory stays above 90% |
| `database-backup-cleanup` | Apply the database's backup retention now |
| `database-backup-schedule` | Show the database's automatic backup schedule |
| `database-backup` | Run an on-demand backup of a managed database |
| `database-backups` | List backups for a managed database |
| `database-backup-verify` | Restore a backup into a scratch database and verify it |
| `database-restore` | Restore a backup into a managed database |
| `database-clone-backup` | Create a new managed database from a finished backup |
| `database-backup-delete` | Delete a backup Job and its file |
| `database-backup-upload` | Copy a finished backup to an attached S3 bucket |
| `database-restore-time` | Recover a copy of a database as of an RFC3339 time using the WAL archive |
| `database-backup-download` | Download a backup file to disk |
| `buckets` | List object storage buckets for an application |
| `bucket-create` | Attach an external S3-compatible bucket |
| `bucket-delete` | Detach an object storage bucket |
| `bucket-objects` | List objects in an attached bucket |
| `bucket-put` | Upload a text object to a bucket |
| `bucket-object-delete` | Delete an object from a bucket |
| `bucket-put-file` | Upload a local file to a bucket |
| `bucket-object-get` | Download an object (stdout, or --output PATH) |
| `bucket-update` | Update a bucket's endpoint, region, name, path-style flag, or credentials |
| `bucket-delete-prefix` | Delete every object under a prefix |
| `bucket-presign` | Create a presigned download URL for a bucket object |
| `bucket-presign-upload` | Create a presigned upload URL for a bucket object |
| `bucket-object-copy` | Copy or move an object to another key |
| `bucket-object-preview` | Preview a text object (truncated to 64 KiB) |
| `caches` | List managed caches for an application |
| `cache-create` | Create a managed cache |
| `resource-preview` | Attach or skip a resource in preview environments |
| `cache-delete` | Delete a managed cache |
| `cache-pause` | Stop a managed cache, keeping its volume |
| `cache-resume` | Start a paused cache |
| `cache` | Show one managed cache |
| `cache-update` | Update a cache's size or eviction policy |
| `queues` | List queue workers for an application |
| `queue-create` | Create a queue worker |
| `queue-delete` | Delete a queue worker |
| `queue` | Show one queue worker |
| `queue-depth` | Show the pending job depth for a queue |
| `queue-history` | Show the sampled backlog history for a queue |
| `queue-scale-hint` | Suggest a worker count from the current backlog and 24h history |
| `queue-history-export` | Download a queue's sampled backlog as CSV |
| `queue-sample` | Record a backlog sample for every queue now |
| `queue-alerts` | Send queue backlog alerts now |
| `queues-alerts-states` | List queue backlog alert dedupe windows |
| `queue-alert-state-clear` | Clear one queue's backlog alert dedupe window |
| `queue-alert-states-clear-all` | Clear every queue backlog alert dedupe window |
| `queue-pause` | Stop a queue's workers without deleting the queue |
| `queue-resume` | Resume a paused queue's workers |
| `queue-purge` | Delete every pending job in a queue |
| `failed-jobs` | List failed jobs from an environment's database |
| `failed-job-retry` | Push a failed job's payload back onto its queue |
| `failed-jobs-purge` | Delete the oldest failed jobs without retrying them |
| `failed-jobs-retry-all` | Retry the oldest failed jobs in an environment |
| `failed-job-forget` | Delete a failed job without retrying it |
| `queue-autoscale` | Recompute worker counts from backlog depth |
| `queue-update` | Update a queue worker's replicas, queue, command, FIFO, or keep-awake |
| `env-update` | Update an environment's branch, image, host, replicas, or env vars |
| `previews-setup` | Configure the GitHub webhook for an application's PR previews and deploy-on-push |
| `previews` | List pull-request previews for an application |
| `preview-create` | Create or update a preview |
| `preview-delete` | Delete a preview |
| `preview-refresh` | Copy the base database into a fresh preview branch |
| `preview-update` | Update a preview's branch, host, image, base environment, or env vars |
| `help` | Print this message or the help of the given subcommand(s) |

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

## Queue backends

Queue workers default to the environment's managed Valkey/Redis backend. The
queue-create API (`POST /applications/{application}/queues`, CLI `queue-create`,
MCP `create_queue`) also accepts an external SQS backend: `backend: "sqs"`,
`queue_url`, `region`, optional `endpoint`, `access_key_id`, and
`secret_access_key`. Stratus does not provision SQS; it stores the credentials
in `<queue>-sqs` and the operator injects `SQS_QUEUE_URL`, `SQS_REGION`,
`QUEUE_BACKEND=sqs`, `AWS_ACCESS_KEY_ID`, and `AWS_SECRET_ACCESS_KEY` into the
worker Deployment. Depth, history, autoscaling, and alerts read SQS queue
attributes (`GetQueueAttributes`) for SQS-backed queues.

