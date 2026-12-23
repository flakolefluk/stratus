# Stratus CLI

Rust CLI (`clap`) over the control-plane API.

```sh
cargo run --manifest-path apps/cli/Cargo.toml -- --help
```

Implemented:

```sh
# Optional `.stratus` in your repo:
#   env = staging
#   api_url = http://127.0.0.1:8000

stratus status
stratus auth --name cli
stratus ship --name Siren --slug siren --region local \
  --environment production --host siren.local --image siren:linux
stratus apps
stratus envs <application>
stratus previews-setup <application>   # create/update the GitHub webhook automatically
stratus previews <application>
stratus preview-create <application> --pull-request 9 --branch pr-9 \
  --host pr-9.siren.local --image siren:linux \
  --env APP_URL=http://pr-9.siren.local:18084
stratus preview-delete <preview-id>
stratus env-create <application> --name Staging --slug staging --branch main \
  --host staging.siren.local --image siren:linux --env APP_URL=http://...
stratus env-delete <environment>
stratus env-update <environment> [--branch] [--image] [--host] [--replicas] \
  [--scale-to-zero] [--sleep-timeout-seconds] [--env KEY=VALUE] \
  [--secret KEY=VALUE] [--scheduler] [--scheduler-command CMD]
stratus logs <environment> [--tail 200] [--follow] [--type app]
stratus logs-archive <environment>
stratus logs-archives <environment> [--limit 20]
stratus logs-archive-show <environment> <archive>
stratus logs-archive-prune <environment> [--older-than-days 7]
stratus deploy <environment> [--image IMAGE] [--commit SHA]
stratus deployment <id>
stratus releases <environment>
stratus deploy-compare --from 91 --to 90
stratus deployments-prune --older-than-days 30 [--dry-run]
stratus env-clone <environment> --name Clone --slug clone --host clone.siren.local
stratus env-vars <environment> [--reveal]
stratus env-set <environment> FEATURE_FLAG on
stratus env-unset <environment> FEATURE_FLAG
stratus env-secrets <environment>
stratus env-secret-set <environment> API_TOKEN secret
stratus env-secret-unset <environment> API_TOKEN
stratus env-status <environment>
stratus queue-update <queue> --max-workers 2 --keep-awake
stratus previews-prune --older-than-days 7 --apply
stratus deployment-retry <id>
stratus audit --action deployment.retried --limit 10
stratus audit-prune --older-than-days 30 --apply
stratus apps --limit 10 --offset 20
stratus orgs
stratus org-create --name Acme --slug acme
stratus org-overview local
stratus app-update siren --organization acme
stratus app-overview siren
stratus env-pods staging
stratus deployment-logs 62
stratus database <name>
stratus cache <name>
stratus queue <name>
stratus queue-depth <name>
stratus queue-history <name> --hours 24
stratus queue-sample
stratus queue-alerts
stratus queue-pause <name>
stratus queue-resume <name>
stratus queue-purge <name> --confirm
stratus database-backup-download <database> <backup> --output dump.sql
stratus org-update acme --max-databases 5
stratus notifications <application>
stratus notification-retry <delivery>
stratus notification-test <application>
stratus database-backup-schedule <database>
stratus env-metrics <environment>
stratus preview-refresh <preview>
stratus org-delete <org> --confirm --force
stratus users / user-create [--password] / user-password / user-delete
stratus members <org> / roles <org> / role-create <org> --name "Release manager" --base-role developer --permission deployments:deploy / role-update <org> <role> --permission applications:write / role-delete <org> <role>
stratus database-backup-upload siren-db siren-db-backup-123 --bucket siren-bucket
stratus bucket-put-file siren-bucket --key images/logo.png --file ./logo.png
stratus bucket-object-get siren-bucket --key notes.txt
stratus bucket-objects siren-bucket --prefix images/ --limit 100
stratus bucket-put siren-bucket --key notes.txt --content hello
stratus invite <org> --email carol@example.test --role member
stratus invitation-resend <org> --invitation 3
stratus audit-subscriptions <org>
stratus audit-subscription-create <org> --url https://hooks.example.com/audit --actions 'deployment.*,token.rotated' --secret s3cret
stratus audit-subscription-update <org> 1 --actions 'database.*' --inactive
stratus audit-subscription-deliveries <org> 1 --limit 20
stratus database-user-rotate rotate-lab --user lab_user
stratus cache-auto-upsize upsize-lab --dry-run
stratus certificates-alerts --days 14
stratus health-alerts
stratus queues-alerts-states
stratus queue-alert-state-clear alert-lab --confirm
stratus queue-alert-states-clear-all --confirm
stratus audit-subscription-test <org> 1
stratus audit-subscription-dispatch <org> 1
stratus audit-subscription-delete <org> 1
stratus env-clone staging --name StagingCopy --slug staging-copy --copy-secrets
stratus env-update production --require-approval
stratus deploy-approve 42
stratus deploy-reject 43
stratus env-lock production
stratus env-unlock production
stratus org-update local --notification-email ops@example.com --usage-alert-threshold 70 --max-compute-seconds 3600
stratus app-update siren --notifications-email ops@example.com
stratus app-update siren --root-directory apps/siren --build-commands $'echo one\necho two'
stratus app-update siren --preview-database-branch
stratus github-connect local --token ghp_...
stratus github-repos local
stratus github-branches local --repository acme/app
stratus github-detect local --repository acme/app
stratus forge-preview local --token forge_... --server 1
stratus forge-import local --token forge_... --server 1 --site 7
stratus heroku-preview local --token hrku_...
stratus heroku-import local --token hrku_... --app acme-api
stratus cloud-preview local --token lc_...
stratus cloud-import local --token lc_... --application acme-cloud
stratus gitlab-connect local --token glpat-...
stratus gitlab-projects local
stratus bitbucket-connect local --token bb-...
stratus bitbucket-repos local
stratus ops-status
stratus log-sink-run --dry-run
stratus build-cache-prune --dry-run
stratus token-create --name ci --scopes read --application siren
stratus app-duplicate siren --name "Siren Copy" --slug siren-copy
stratus usage-digest
stratus schedules-retention-preview --days 30
stratus usage-alerts
stratus backups-alert
stratus database-restart siren-db
stratus cache-restart siren-cache
stratus database-stats siren-db
stratus database-slow-queries siren-db --limit 10
stratus database-slow-queries-reset siren-db --confirm
stratus cache-delete-pattern siren-cache --pattern 'session:*' --confirm
stratus database-tables siren-db
stratus database-activity siren-db
stratus database-extensions siren-db
stratus database-maintenance siren-db --operation vacuum --table public.users
stratus database-terminate siren-db 4242 --confirm
stratus database-promote-replica siren-db --replica 0 --confirm
stratus database-clone-backup siren-db siren-db-backup-1 --name siren-db-copy --confirm
stratus failed-jobs staging --limit 20
stratus failed-job-retry staging 42
stratus failed-job-forget staging 42 --confirm
stratus failed-jobs-retry-all staging --limit 50 --confirm
stratus notifications siren --status failed --days 7
stratus routes --tls ok
stratus routes-issue staging.siren.local
stratus routes-remove-tls staging.siren.local
stratus env-vars-diff staging --with production
stratus bucket-presign my-bucket path/to/file.txt --expires 600
stratus bucket-presign-upload my-bucket big.tar --expires 600 --content-type application/gzip
stratus schedules
stratus schedules-run queue_history --confirm
stratus schedules-run prune_idempotency --confirm
stratus resource-activity environment staging
stratus resource-activity database siren-db --output db-activity.csv
stratus audit-subscription-redeliver local 1 --event-id 1234
stratus org-update local --audit-retention-days 45
stratus audit-subscription-create local --url https://hooks.example.com/audit --actions "cache.*" --actors "system:*"
stratus org-activity local --output org-activity.csv
stratus app-export siren --output siren.json
stratus app-import --organization-id 1 --file siren.json --slug siren-copy --prefix copy- --confirm
stratus app-import --organization-id 1 --file siren.json --slug siren-copy --prefix copy- --dry-run
stratus cache-stats siren-cache
stratus cache-keys siren-cache --pattern 'user:*'
stratus cache-history siren-cache --hours 24
stratus cache-sample
stratus cache-key-get siren-cache user:1
stratus cache-key-delete siren-cache user:1
stratus cache-flush siren-cache
stratus database-user-create siren-db --name reader --privileges read-only
stratus database-users siren-db
stratus env-pause staging
stratus env-resume staging
stratus env-update staging --post-deploy-command './siren cache:clear' --security-headers true --allowed-cidrs '203.0.113.0/24' --rate-limit-per-second 20 --rate-limit-burst 40 --force-https
stratus env-canary-start staging --image registry/siren:next --replicas 1
stratus env-canary staging
stratus env-canary-promote staging
stratus env-run staging --command '/app/siren --help'
stratus env-commands staging
stratus env-command-logs staging --name staging-command-123
stratus invitations <org>
stratus invitation-revoke <org> --invitation 3 / member-add / member-role / member-remove
stratus tokens
stratus token-rotate <id>
stratus domain-verify <hostname>
stratus domain-certificate <hostname>
stratus domain-certificate-issue <hostname>
stratus app-members <application> / app-member-add / app-member-remove
stratus usage [--days 7] [--organization <slug>]
stratus env-members <environment> / env-member-add / env-member-remove
stratus resource-grants <kind> <name> / resource-grant-add / resource-grant-remove
stratus database-backup-verify <database> <backup>
stratus env-update <environment> --deploy-command '...'
stratus buckets <application> / bucket-create [--idempotency-key KEY] / bucket-delete
stratus database-create <app> --name <db> --pool-size 10 --read-replicas 1
stratus logs <environment> [--grep text] [--since-seconds N] [--type app] [--tail 200]
stratus usage-export [--days 7] [--output file.csv]
stratus events <environment> [--limit 100]
stratus env-update <environment> --awake-start-utc 08:00 --awake-end-utc 18:00
stratus org-update <org> --notification-url https://hooks.example.com/usage
stratus audit --days 7 --limit 200
stratus database-restore-time <database> --to <rfc3339> [--target <db>]
stratus database-pause <database>
stratus database-resume <database>
stratus cache-pause <cache>
stratus cache-resume <cache>
stratus queue-autoscale [--dry-run]
stratus audit-export [--output audit-log.csv] [--limit 5000]
stratus env-update <environment> --min-replicas 1 --max-replicas 3 --cpu-target 65
stratus env-update staging --scheduled-replicas 3 --schedule-start-utc 08:00 --schedule-end-utc 18:00
stratus env-update staging --scheduled-replicas 0
stratus env-update <environment> --no-autoscaling
stratus env-export <environment> [--output .env]
stratus env-import <environment> --file .env
stratus protect <environment> --username <user> --password <pass>
stratus unprotect <environment>
stratus preview-create siren --pull-request 12 --branch feature --database-branch
stratus preview-update <preview> --branch feature --host pr-1.example.com
stratus database-update <database> --retention 3 --storage-gb 2 --backup-schedule '0 2 * * *'
stratus env-update <environment> --health-path /up --health-period-seconds 5
stratus database-backup-cleanup <database>
stratus database-restore <database> <backup> --target <other> --confirm
stratus cache-update <cache> --size-mb 384 --eviction-policy volatile-lru
stratus app-update <app> --notifications-url https://example.com/hook --webhook-secret s3cret
stratus app-update <app> --clear-webhook-secret
stratus auth --name reader --scope read --expires-in-days 30
stratus rollback <environment>
stratus rollback <environment> --release 42
stratus restart <environment>
stratus doctor <environment>
stratus secrets-promote <environment>
stratus org-secrets <organization>
stratus resource-preview <application> <databases|caches|queues> <name> [--skip]
stratus org-secret-set <organization> <key> <value>
stratus org-secret-delete <organization> <key>
stratus purge-cache <environment> [--tag <cache-tag> | --path <url-path>]
stratus deploy-hook <environment>
stratus deploy-hook <environment> --rotate
stratus deploy-hook <environment> --revoke
stratus reverb <environment>
stratus reverb <environment> --enable --host ws.example.com --replicas 2 \
  --allowed-origins app.example.com,*.example.com
stratus reverb <environment> --disable
stratus reverb-prune
stratus scheduler-run <environment>
stratus env-health <environment> --hours 24
stratus env-health-sample
stratus domains <environment>
stratus domain-add <environment> <hostname>
stratus domain-remove <hostname>
stratus app-update <application> --repository owner/repo --branch main
stratus app-delete <application> --confirm
stratus databases <application>
stratus database-create <application> --name siren-db --storage-gb 1 --extension vector --read-replicas 1 [--idempotency-key KEY]
stratus database-backup siren-db
stratus database-backups siren-db
stratus database-restore siren-db <backup> --confirm
stratus database-backup-delete siren-db <backup>
stratus database-delete <database>
stratus queues <application>
stratus queue-create <application> --name siren-worker --environment staging --min-workers 1 --max-workers 3 --alert-depth 100 [--idempotency-key KEY]
stratus queue-create siren --name siren-sqs --environment production --backend sqs --queue-url https://sqs.us-east-1.amazonaws.com/123456789012/siren-jobs --region us-east-1 --access-key-id "$AWS_ACCESS_KEY_ID" --secret-access-key "$AWS_SECRET_ACCESS_KEY"
stratus queue-delete <queue>
stratus metrics
stratus audit --limit 50
stratus deployment-cancel <id>
stratus caches <application>
stratus cache-create <application> --name siren-cache --size-mb 256 [--idempotency-key KEY]
stratus cache-delete <cache>
stratus metrics
stratus deploy <environment> [--image IMAGE] [--no-wait] [--idempotency-key KEY]
```

`stratus mcp-config --client claude|codex|cursor|opencode|json
[--url MCP_URL] [--profile read|deploy|admin]` prints a ready-to-paste MCP
client configuration. The endpoint defaults to `STRATUS_MCP_URL`, then
`<api>/mcp`.

`--json` is global. Authenticate with `stratus auth --name cli` and export
`STRATUS_TOKEN`. `auth` creates a token; all other configured commands send it.

Configuration comes from `STRATUS_API_URL` and `STRATUS_TOKEN`. The CLI sends
`X-Stratus-Client: stratus-cli/<version>` on every request.
