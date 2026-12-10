use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;

use serde_json::json;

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

        let body = r#"{"pending":{},"summary":{"total":0}}"#;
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
    assert_eq!(value["summary"]["total"], json!(0));
    server.join().expect("server");
}
