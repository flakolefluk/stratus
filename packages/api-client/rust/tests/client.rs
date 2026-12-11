use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;

#[tokio::test]
async fn calls_the_generated_path_with_auth_and_query() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
    let address = listener.local_addr().expect("address");
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("connection");
        let mut buffer = [0u8; 4096];
        let read = stream.read(&mut buffer).expect("request");
        let request = String::from_utf8_lossy(&buffer[..read]).to_string();
        assert!(
            request.starts_with("GET /api/environments/staging/pending"),
            "{request}"
        );
        assert!(request.contains("authorization: Bearer test-token"), "{request}");

        let body = r#"{"environment":"staging","pending":{},"summary":{"total":0,"changed":false,"sections":[]}}"#;
        write!(
            stream,
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{}",
            body.len(),
            body
        )
        .expect("response");
    });

    let client = stratus_api::Client::new(format!("http://{address}"), "test-token");
    let value = client.get_pending_changes("staging").await.expect("pending changes");
    assert_eq!(value.summary.total, 0);
    assert!(!value.summary.changed);
    assert!(value.pending.is_object());
    server.join().expect("server");
}

#[tokio::test]
async fn decodes_a_typed_application_list() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
    let address = listener.local_addr().expect("address");
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("connection");
        let mut buffer = [0u8; 4096];
        let _ = stream.read(&mut buffer).expect("request");
        let body = r#"[{"id":7,"organization_id":1,"name":"Siren","slug":"siren","region":"local","repository":null,"branch":"main","runtime":"laravel-rust","preview_database_branch":false,"created_at":"2026-12-03T17:46:04Z","updated_at":"2026-12-10T03:55:41Z"}]"#;
        write!(
            stream,
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{}",
            body.len(),
            body
        )
        .expect("response");
    });

    let client = stratus_api::Client::new(format!("http://{address}"), "test-token");
    let applications = client.list_applications().await.expect("applications");
    assert_eq!(applications.len(), 1);
    assert_eq!(applications[0].slug, "siren");
    assert_eq!(applications[0].repository, None);
    server.join().expect("server");
}

#[test]
fn decodes_roles_and_tokens() {
    let role: stratus_api::OrganizationRole = serde_json::from_str(
        r#"{"id":6,"name":"Deploy Only","slug":"deploy-only","role":"custom:deploy-only","base_role":"viewer","permissions":["deployments:deploy"]}"#,
    )
    .expect("role");
    assert_eq!(role.permissions, vec!["deployments:deploy"]);

    let user: stratus_api::User = serde_json::from_str(
        r#"{"id":1,"name":"Alice Owner","email":"alice@example.test","two_factor_enabled":false,"session_version":0,"created_at":"2026-12-05T22:28:40Z","updated_at":"2026-12-05T22:28:40Z"}"#,
    )
    .expect("user");
    assert_eq!(user.email, "alice@example.test");

    let membership: stratus_api::Membership = serde_json::from_str(
        r#"{"id":1,"role":"owner","user_id":1,"user":{"id":1,"name":"Alice Owner","email":"alice@example.test","two_factor_enabled":false,"session_version":0}}"#,
    )
    .expect("membership");
    assert_eq!(membership.user.expect("nested user").name, "Alice Owner");

    let invitation: stratus_api::Invitation = serde_json::from_str(
        r#"{"id":3,"email":"new@example.test","role":"developer","expires_at":null,"accepted_at":null}"#,
    )
    .expect("invitation");
    assert_eq!(invitation.role, "developer");

    let domain: stratus_api::Domain = serde_json::from_str(
        r#"{"id":2,"environment_id":3,"hostname":"app.example.test","kind":"custom","status":"active","created_at":"2026-12-10T00:00:00Z","updated_at":"2026-12-10T00:00:00Z"}"#,
    )
    .expect("domain");
    assert_eq!(domain.hostname, "app.example.test");

    let failed: stratus_api::FailedJobs =
        serde_json::from_str(r#"{"available":true,"total":0,"jobs":[]}"#).expect("failed jobs");
    assert!(failed.available);
    assert_eq!(failed.total, 0);

    let status: stratus_api::EnvironmentStatus = serde_json::from_str(
        r#"{"environment":"staging","ready":true,"hosts":["staging.siren.local"],"url":"staging.siren.local","replicas":{"desired":1,"scale_to_zero":false},"deployment":{"found":true,"desired":1,"generation":82,"observed_generation":82,"ready_replicas":1,"available_replicas":1,"updated_replicas":1,"unavailable_replicas":0,"rollout":"complete","ready":true},"resources":[]}"#,
    )
    .expect("status");
    assert!(status.ready);
    assert_eq!(status.hosts, vec!["staging.siren.local"]);

    let metrics: stratus_api::EnvironmentMetrics = serde_json::from_str(
        r#"{"environment":"staging","pods":{"total":1,"ready":1,"restarts":3},"deployment":{"found":true,"desired":1,"generation":82,"observed_generation":82,"ready_replicas":1,"available_replicas":1,"updated_replicas":1,"unavailable_replicas":0,"rollout":"complete","ready":true},"latest_deployment":{"id":218,"status":"succeeded","image":"siren:1"},"generated_at":"2026-12-11T01:45:57Z"}"#,
    )
    .expect("metrics");
    assert_eq!(metrics.pods.restarts, 3);
    assert_eq!(metrics.latest_deployment.expect("deployment").id, 218);

    let health: stratus_api::HealthHistory =
        serde_json::from_str(r#"{"environment":"staging","hours":6,"samples":[],"uptime_percent":null}"#)
            .expect("health history");
    assert_eq!(health.uptime_percent, None);

    let command: stratus_api::Command = serde_json::from_str(
        r#"{"name":"siren-staging-command-1","command":"php artisan migrate","status":"succeeded","started_at":"2026-12-10T01:00:00Z","finished_at":"2026-12-10T01:00:20Z"}"#,
    )
    .expect("command");
    assert_eq!(command.status, "succeeded");

    let token: stratus_api::TokenSummary = serde_json::from_str(
        r#"{"id":19,"name":"resume184","scopes":"read,write","last_used_at":null,"last_used_ip":null,"expires_at":null,"days_remaining":null,"days_since_used":0,"stale":false,"organization":null,"application":null,"environment":null,"created_at":"2026-12-07T01:25:36Z"}"#,
    )
    .expect("token");
    assert_eq!(token.scopes, "read,write");
    assert_eq!(token.days_since_used, 0);
    assert!(!token.stale);
}

#[test]
fn decodes_scheduled_runs_and_retention_preview() {
    let runs: stratus_api::ScheduledRuns = serde_json::from_str(
        r#"{"runs":[{"task":"prune_audit","label":"Audit retention","status":"succeeded","started_at":"2026-12-08T03:00:00Z","finished_at":"2026-12-08T03:00:02Z","error":null},{"task":"verify_backups","label":"Backup verification","status":"never","started_at":null,"finished_at":null,"error":null}]}"#,
    )
    .expect("scheduled runs");
    assert_eq!(runs.runs.len(), 2);
    assert_eq!(runs.runs[0].task, "prune_audit");
    assert_eq!(runs.runs[1].status, "never");

    let preview: stratus_api::RetentionPreview = serde_json::from_str(
        r#"{"days":30,"dry_run":true,"audit":{"matched":4},"deployments":{"matched":12,"would_delete":2,"kept_latest":10},"previews":{"matched":1,"rows":[]},"metric_samples":{"matched":40,"tables":{"route_traffic_samples":40}},"idempotency_keys":{"matched":0},"organization_retention":[{"organization":"local","days":30}]}"#,
    )
    .expect("retention preview");
    assert!(preview.dry_run);
    assert_eq!(preview.deployments.would_delete, 2);
    assert_eq!(preview.organization_retention.len(), 1);

    let result: stratus_api::ScheduledTaskResult =
        serde_json::from_str(r#"{"task":"prune_audit","status":"succeeded"}"#).expect("task result");
    assert_eq!(result.status, "succeeded");

    let routes: stratus_api::RoutePage = serde_json::from_str(
        r#"{"routes":[{"host":"pr-7.siren.local","application":"siren","environment":"siren-pr-7","paused":false,"scale_to_zero":true,"ready_replicas":0,"tls":{"hostname":"pr-7.siren.local","issuer":"stratus-ca","expires_at":"2027-03-07T05:19:19Z","days_remaining":86,"state":"ok"},"domain_status":null,"requests":1,"last_request_at":"2026-12-11T02:43:02Z","wake_ms":12071,"errors_5xx":0}],"total":1,"page":1,"per_page":50,"pages":1}"#,
    )
    .expect("routes");
    assert_eq!(routes.routes[0].tls.state, "ok");
    assert_eq!(routes.routes[0].tls.days_remaining, Some(86));

    let wakes: stratus_api::RouteWakes = serde_json::from_str(
        r#"{"hours":24,"wakes":[{"host":"siren.local","wake_ms":3027,"sampled_at":"2026-12-11T02:43:39Z"}]}"#,
    )
    .expect("wakes");
    assert_eq!(wakes.wakes[0].wake_ms, 3027);

    let states: stratus_api::RouteAlertStates = serde_json::from_str(
        r#"{"states":[{"host":"lab.example.test","kind":"errors_5xx","last_value":8,"alerted_at":"2026-12-07T18:17:28Z"}]}"#,
    )
    .expect("states");
    assert_eq!(states.states[0].last_value, 8);

    let history: stratus_api::RouteAlertHistory = serde_json::from_str(
        r#"{"alerts":[{"action":"route.alert_sent","subject_type":"host","subject_id":"lab.example.test","actor":"system:route_alerts","metadata":{"errors_5xx":8},"created_at":"2026-12-07T18:17:28Z"}]}"#,
    )
    .expect("history");
    assert_eq!(history.alerts[0].action, "route.alert_sent");

    let certificate: stratus_api::CertificateSummary = serde_json::from_str(
        r#"{"hostname":"staging.siren.local","issuer":"stratus-ca","expires_at":"2027-03-07T05:19:19Z","days_remaining":86,"state":"ok"}"#,
    )
    .expect("certificate");
    assert_eq!(certificate.state, "ok");

    let paused: stratus_api::EnvironmentPauseState =
        serde_json::from_str(r#"{"environment":"staging","paused":true}"#).expect("pause");
    assert!(paused.paused);
    let locked: stratus_api::EnvironmentLockState =
        serde_json::from_str(r#"{"environment":"staging","deploy_locked":false}"#).expect("lock");
    assert!(!locked.deploy_locked);
    let discarded: stratus_api::EnvironmentPendingDiscarded =
        serde_json::from_str(r#"{"environment":"staging","discarded":true}"#).expect("discard");
    assert!(discarded.discarded);

    let maintenance: stratus_api::EnvironmentMaintenance =
        serde_json::from_str(r#"{"environment":"staging","enabled":false,"message":null}"#).expect("maintenance");
    assert!(!maintenance.enabled);

    let canary: stratus_api::CanarySummary = serde_json::from_str(
        r#"{"canary":{"image":null,"replicas":1,"weight":0,"auto_promote":false,"active":false},"ready":0,"analysis":null}"#,
    )
    .expect("canary");
    assert!(!canary.canary.active);
    assert_eq!(canary.canary.replicas, 1);

    let started: stratus_api::CanaryStartResult = serde_json::from_str(
        r#"{"canary":{"image":"siren:canary","replicas":1,"weight":10,"auto_promote":false,"active":true},"hint":"send x-stratus-canary: 1"}"#,
    )
    .expect("canary start");
    assert_eq!(started.canary.image.as_deref(), Some("siren:canary"));

    let promoted: stratus_api::CanaryPromoted =
        serde_json::from_str(r#"{"environment":"staging","promoted":"siren:canary"}"#).expect("promoted");
    assert_eq!(promoted.promoted, "siren:canary");

    let queued: stratus_api::CommandQueued =
        serde_json::from_str(r#"{"name":"siren-staging-command-7","environment":"staging","status":"queued"}"#)
            .expect("command queued");
    assert_eq!(queued.status, "queued");

    let pods: Vec<stratus_api::Pod> = serde_json::from_str(
        r#"[{"name":"staging-685dd5d74d-rc8kf","phase":"Running","node":"stratus-control-plane","ready":true,"restarts":3,"images":["docker.io/library/siren:linux"],"started_at":"2026-12-08T23:43:53Z"}]"#,
    )
    .expect("pods");
    assert!(pods[0].ready);
    assert_eq!(pods[0].restarts, 3);

    let events: Vec<stratus_api::EnvironmentEvent> = serde_json::from_str(
        r#"[{"name":"staging.abc","type":"Warning","reason":"FailedMount","message":"MountVolume.SetUp failed","count":2,"involved_kind":"Pod","involved_name":"staging-1","first_seen":"2026-12-08T23:40:00Z","last_seen":"2026-12-08T23:41:00Z"}]"#,
    )
    .expect("events");
    assert_eq!(events[0].reason.as_deref(), Some("FailedMount"));

    let scheduler: stratus_api::SchedulerRun =
        serde_json::from_str(r#"{"status":"queued","job":"siren-staging-scheduler-7","command":"./app schedule:run"}"#)
            .expect("scheduler");
    assert_eq!(scheduler.command, "./app schedule:run");

    let restart: stratus_api::EnvironmentRestart =
        serde_json::from_str(r#"{"status":"restarting","environment":"staging"}"#).expect("restart");
    assert_eq!(restart.status, "restarting");

    let hook: stratus_api::DeployHook = serde_json::from_str(
        r#"{"enabled":true,"url":"http://127.0.0.1:8000/api/webhooks/deploy/deploy_test","created_at":"2026-12-08T20:20:58Z","rate_limit_per_minute":10}"#,
    )
    .expect("hook");
    assert!(hook.enabled);
    assert_eq!(hook.rate_limit_per_minute, Some(10));

    let deliveries: Vec<stratus_api::NotificationDeliveryRecord> = serde_json::from_str(
        r#"[{"id":26,"application":"siren","event":"environment.healthy","url":"http://127.0.0.1:8093/hook","status":"delivered","attempts":1,"response_code":200,"error":null,"payload":"{}","created_at":"2026-12-07T20:05:15Z","updated_at":"2026-12-07T20:05:15Z"}]"#,
    )
    .expect("deliveries");
    assert_eq!(deliveries[0].status, "delivered");

    let retry: stratus_api::NotificationRetry = serde_json::from_str(
        r#"{"delivery":31,"retried":26,"url":"http://127.0.0.1:8093/hook","event":"environment.healthy"}"#,
    )
    .expect("retry");
    assert_eq!(retry.retried, 26);

    let doctor: stratus_api::EnvironmentDoctor = serde_json::from_str(
        r#"{"environment":"staging","doctor":{"status":"warnings","counts":{"blockers":0,"warnings":1,"info":2},"checks":[{"id":"secret_in_spec","severity":"warning","message":"move it to a secret"}]}}"#,
    )
    .expect("doctor");
    assert_eq!(doctor.doctor.counts.warnings, 1);
    assert_eq!(doctor.doctor.checks[0].id, "secret_in_spec");

    let purge: stratus_api::CachePurge =
        serde_json::from_str(r#"{"purged":true,"environment":"staging","tag":null,"path":null}"#).expect("purge");
    assert!(purge.purged);
}
