//! Smoke-test the generated client against a running control plane.
//!
//! ```sh
//! STRATUS_API_URL=http://127.0.0.1:8000 STRATUS_TOKEN=... \
//!   cargo run --manifest-path packages/api-client/rust/Cargo.toml --example smoke
//! ```

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let base = std::env::var("STRATUS_API_URL").unwrap_or_else(|_| "http://127.0.0.1:8000".to_string());
    let token = std::env::var("STRATUS_TOKEN").expect("STRATUS_TOKEN");
    let client = stratus_api::Client::new(base, token);

    let pending = client.get_pending_changes("staging").await?;
    println!("{}", serde_json::to_string_pretty(&pending)?);

    Ok(())
}
