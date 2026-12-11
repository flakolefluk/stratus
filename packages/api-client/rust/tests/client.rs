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
