# Stratus MCP server

Rust MCP server over stdio or Streamable HTTP, backed by the control-plane API.

**291 tools.** Beyond the list below: deployment approvals, canaries (header
and weighted), maintenance/pause/deploy-lock, one-off commands, database users/stats/slow-queries/tables/activity/terminate/extensions/maintenance/restart/backup-clone, cache stats/history/flush/restart/key browsing/value preview/pattern delete, bucket object list/put/get/delete/preview/copy/prefix-delete, invitations (resend), custom organization roles with explicit permission sets (create/update), resource preview toggles, usage digest/alerts, backup alerts, notification delivery filters, failed-job list/retry/forget, read replicas with promotion,
post-deploy commands, queue pause/resume/purge, worker bounds, backlog history, and depth alerts, scheduler run-now, deployment-history and notification retry/test, instance sizing, and JSON resources for usage,
organizations, buckets, events, logs, and organization audit webhook subscriptions
with per-action filters.

Tools:

- `status`
- `list_applications`
- `list_environments` (`application`)
- `list_previews` (`application`)
- `create_preview` (`application`, `pull_request`, `branch`, optional `host`,
  `image`, `environment`, `env`)
- `delete_preview` (`preview`)
- `deploy` (`environment`, optional `image`, `idempotency_key`)
- `list_deployments` (`environment`), `logs`, `get_metrics`
- `logs` (`environment`, optional `tail`, `container`)
- `update_environment` (`environment`, optional `branch`, `image`, `host`,
  `replicas`, `scale_to_zero`, `sleep_timeout_seconds`, `env`, `secrets`,
  `scheduler`, `scheduler_command`)
- `list_databases` / `create_database` (optional `idempotency_key`) / `delete_database`
- `list_caches` / `create_cache` / `delete_cache`
- `list_queues` / `create_queue` / `delete_queue`
- `create_backup` / `list_backups` / `delete_backup`
- `get_deployment` / `rollback_environment` / `cancel_deployment`
- `list_releases` / `clone_environment`
- `list_env_vars` (`reveal` shows sensitive values; needs manage access)
- `diff_env_vars` / `set_env_var` / `unset_env_var`
- `list_env_secrets` / `set_env_secret` / `unset_env_secret`
- `get_environment_status` / `update_queue`
- `prune_previews` / `retry_deployment` / filtered `list_audit_logs`
- `update_preview` / `update_database` / `cleanup_backups` / `update_cache`
- `update_environment` health/scale fields, including scheduled replicas; database `backup_schedule`
- `prune_audit_logs`; `limit`/`offset` on list tools
- `create_preview` with `database_branch`
- `list_organizations` / `create_organization` / `update_organization` / `delete_organization`
- `get_github_connection` / `connect_github` / `disconnect_github` / `list_github_repositories` / `list_github_branches` / `detect_github_repository`
- `preview_forge_import` / `import_forge_site`
- `preview_heroku_import` / `import_heroku_app`
- `preview_laravel_cloud_import` / `import_laravel_cloud_application`
- `get_gitlab_connection` / `connect_gitlab` / `disconnect_gitlab` / `list_gitlab_projects` / `list_gitlab_branches`
- `get_bitbucket_connection` / `connect_bitbucket` / `disconnect_bitbucket` / `list_bitbucket_repositories` / `list_bitbucket_branches`
- `get_maintenance_status` / `run_log_sink` / `prune_log_sink` / `prune_build_cache` / `reseal_secrets`
- `create_api_token` / `delete_api_token` / `rotate_api_token`
- `list_approvals` / `get_approval` / `decide_approval`
- Resources `stratus://approvals` and `stratus://approvals/{id}`; prompt
  `review_approvals` (summarize, never decide unprompted)
- `duplicate_application`
- `list_audit_subscriptions` / `create_audit_subscription` / `update_audit_subscription`
- `delete_audit_subscription` / `test_audit_subscription` / `dispatch_audit_subscription`
- `preview_retention` (audit, deployment, preview, and metric dry-run counts)
- `list_audit_subscription_deliveries` / `rotate_database_user`
- `get_application_overview` / `get_organization_overview`; `update_application` organization moves
- `get_deployment_logs`
- `search_deployment_logs` / `list_environment_pods`
- `get_database` / `get_cache` / `get_queue`
- `get_queue_depth`; organization quota fields
- `list_notification_deliveries` / `get_backup_schedule` / `get_environment_metrics`
- `get_domain_certificate` / `issue_domain_certificate` (local CA, auto-issue on domain add)
- `list_application_members` / `set_application_member` / `remove_application_member`
- `get_usage` (hourly compute/storage/cache/queue totals)
- `get_environment_usage` (compute replica-seconds + environment-scoped API requests per environment, plus unattributed requests)
- `list_environment_members` / `set_environment_member` / `remove_environment_member`
- `list_resource_grants` / `set_resource_grant` / `remove_resource_grant`
- `verify_backup` (restore into a scratch database and count tables)
- `update_environment` `deploy_command` (one-shot command before traffic switches)
- `list_buckets` / `create_bucket` / `delete_bucket` (external S3 attachments)
- `logs` with `grep` and `since_seconds` filters
- `export_usage` (CSV)
- `list_environment_events`
- `update_environment` `awake_start_utc`/`awake_end_utc`
- `update_organization` `notification_url` (usage alerts)
- `export_resource_activity` (`kind`, `name`) — CSV audit timeline for a database, cache, queue, bucket, or environment
- `export_organization_activity` (`organization`) — CSV audit stream for an organization
- `redeliver_audit_subscription` (`organization`, `subscription`, optional `event_id`) — re-send a matching audit event
- `update_audit_subscription` accepts `actors` filters such as `system:*`
- `list_audit_logs` `days` filter
- `refresh_preview_database`; `delete_organization` with `force`
- `verify_domain`
- `pause_database` / `resume_database` / `pause_cache` / `resume_cache`
- `restore_database_to_time`
- `autoscale_queues`
- `get_reverb` / `enable_reverb` (host, replicas, allowed origins) / `disable_reverb` / `prune_reverbs`
- `environment_doctor`
- `promote_environment_secrets`
- `list_org_secrets` / `set_org_secret` / `unset_org_secret`
- `purge_environment_cache` (`tag` or `path` purges one tag/URL instead of the host)
- `get_deploy_hook` / `rotate_deploy_hook` / `revoke_deploy_hook`
- `protect_environment` / `unprotect_environment`
- `list_users` / `create_user` (optional `password`) / `delete_user`
- `list_members` / `add_member` / `remove_member`
- `update_application` (including `notifications_secret` for HMAC-signed webhooks)
- `auto_upsize_cache` (dry-run aware)
- `send_certificate_alerts` (`days` override)
- `send_environment_health_alerts`
- `list_queue_alert_states` / `clear_queue_alert_state` / `clear_all_queue_alert_states` / `delete_application`
- `get_metrics`
- `prune_metric_samples` / `list_audit_logs`

Also exposes MCP resources (`stratus://applications`, environments, previews)
and prompts (`deploy_environment`, `create_preview`,
`troubleshoot_environment`).

Configuration: `STRATUS_API_URL`, `STRATUS_TOKEN`.

Run:

```sh
cargo run --manifest-path apps/mcp/Cargo.toml
```

- `approve_deployment` / `reject_deployment`
- `start_canary` / `get_canary` / `promote_canary` / `abort_canary`
- `enable_maintenance` / `get_maintenance` / `disable_maintenance`
- `pause_environment` / `resume_environment` / `lock_environment` / `unlock_environment`
- `run_command` / `list_commands` / `command_logs` / `delete_command`
- `get_database_stats` / `restart_database` / `list_database_users` /
  `create_database_user` / `delete_database_user`
- `get_cache_stats` / `flush_cache` / `restart_cache`
- `list_bucket_objects` / `put_bucket_object` / `get_bucket_object` /
  `delete_bucket_object`
- `invite_member` / `list_invitations` / `resend_invitation` / `revoke_invitation`
- `send_usage_digest` / `send_backup_alerts`
- `pause_queue` / `resume_queue`
- `run_scheduler`
- `get_queue_history`
- `queue_scale_hint`
- `export_queue_history` / `sample_queue_depths`
- `list_cache_keys` / `delete_cache_key`
- `send_usage_alerts`
- `prune_deployments`
- `retry_notification_delivery`
- `preview_bucket_object`
- `get_cache_key`
- `database_activity`
- `send_queue_alerts`
- `list_database_extensions`
- `purge_queue`
- `copy_bucket_object`
- `get_environment_health` / `sample_environment_health`
- `test_notification`
- `get_cache_history` / `sample_cache_stats`
- `database_maintenance`
- `database_parameters`
- `set_database_parameter`
- `database_parameter_history`
- `database_slow_queries`
- `reset_database_slow_queries`
- `terminate_database_query`
- `clone_database_from_backup`
- `export_application`
- `list_routes`
- `search_resources`
- `list_scheduled_runs`
- `run_scheduled_task`
- `issue_route_certificate`
- `sample_route_traffic`
- `send_route_alerts`
- `test_route_alert`
- `list_route_alerts`
- `list_route_alert_states`
- `clear_route_alert_state`
- `clear_all_route_alert_states`
- `export_route_traffic`
- `list_route_wakes`
- `remove_route_certificate`
- `import_application`
- `delete_cache_pattern`
- `compare_deployments`
- `delete_bucket_prefix`
- `presign_bucket_object`
- `presign_bucket_upload`
- `update_bucket`
- `promote_database_replica`
- `list_failed_jobs`, `retry_failed_job`, `retry_all_failed_jobs`, `forget_failed_job`
- `list_database_tables`
- Resources: `stratus://environments/{slug}/deployments|releases` and application databases/caches/queues/members and organization members/invitations alongside events, logs, usage, organizations, and buckets

## Remote MCP (Streamable HTTP)

Start the server with `--http <addr>` or `STRATUS_MCP_ADDR=<addr>`:

```sh
STRATUS_API_URL=http://127.0.0.1:8000 /tmp/stratus-mcp --http 127.0.0.1:8081
```

- `POST /mcp` speaks JSON-RPC (single request or batch); notifications return
  `202`. Every request needs `Authorization: Bearer <token>` and the token is
  validated against the control plane; missing or invalid tokens get `401`.
- `GET /mcp` returns `405` (POST-only, no SSE stream); `GET /healthz` returns
  `ok`.
- `STRATUS_MCP_ALLOWED_ORIGINS` (comma-separated) allows browser Origins;
  requests with any other Origin are rejected with `403`.
- Requests are stateless: no session id, no token storage. The server sends
  `X-Stratus-Client: stratus-mcp/<version>` so tokens and audit rows show the
  caller.
- `STRATUS_MCP_PROFILE` or `--profile` curates the catalog: `read` (read-only),
  `deploy` (read + deploy/rollback/cancel/canary/commands/preview-create/
  retry), `admin` (default, all 284). `tools/list` is filtered and
  out-of-profile calls are refused. Profiles filter discovery; token scopes,
  budgets, and the destructive gate remain the enforcement points.

Client setup (Claude Code):

```sh
claude mcp add --transport http stratus http://127.0.0.1:8081/mcp \
  --header "Authorization: Bearer $(cat /tmp/stratus-token)"
```

Generic JSON config:

```json
{
  "mcpServers": {
    "stratus": {
      "type": "http",
      "url": "http://127.0.0.1:8081/mcp",
      "headers": { "Authorization": "Bearer <token>" }
    }
  }
}
```

`STRATUS_TOKEN` is still used by the stdio mode; HTTP mode takes the token from
each request.

## Destructive tools and the effect gate

Every tool carries `readOnlyHint`, `destructiveHint`, and `openWorldHint`.
Destructive tools (`delete_*`, `prune_*`, `purge_*`, `cleanup_*`,
`terminate_*`, `reset_*`, `clear_*`, `revoke_*`, `remove_*`) require
`confirm: true`; `dry_run: true` asks for a plan.

The **control plane** is the authority. The server forwards
`X-Stratus-Confirm` / `X-Stratus-Dry-Run`, and an `actor=agent` token gets
`428` plus a plan for an unconfirmed destructive call. Create agent tokens with
`stratus token-create --name agent --actor agent` or
`create_api_token` (`actor: "agent"`). Scopes form a ladder:
`read` < `deploy` < `manage` < `admin` (`write` ranks as admin), and
`budget_requests` caps lifetime calls with a `429 budget_exhausted` error.`
