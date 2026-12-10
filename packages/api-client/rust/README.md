# Stratus Rust client

Generated from `packages/api/openapi.yaml`. Regenerate and check it with:

```sh
python3 packages/api-client/generate-rust.py
cargo test --manifest-path packages/api-client/rust/Cargo.toml
```

Methods mirror the OpenAPI `operationId`s and return `serde_json::Value`; the
generated code is intentionally dependency-light (reqwest + serde_json) so the
client can live outside the control plane.
