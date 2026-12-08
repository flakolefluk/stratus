# Gateway

Rust edge gateway (`axum`).

Implemented:

- `/healthz`
- `Host` → environment routing from `Environment` CRs
- HTTP proxying with `Host`/`X-Forwarded-*` preservation
- WebSocket upgrade proxying (Pusher/Reverb handshake and messages)
- Reverb CR routes + Pusher event fan-out across all replicas
- Sticky WebSocket routing to one endpoint for presence consistency
- scale-to-zero idle sleep + wake-on-request
- security headers, request IDs, and per-host/IP token-bucket rate limiting
- `www.` host aliases redirect permanently (308) to the routed apex host,
  preserving the scheme, port, path, and query
- TLS termination, per-domain certificates, and HTTP→HTTPS redirects
- 41 tests (routing, CR mapping, wake registry, upgrade detection,
  connection tracking, handshake key, header forwarding, event fan-out,
  sticky endpoint selection, rate limiter, www→apex redirect)

M2 adds static asset cache, path blocking, and request metrics.

Build:

```sh
cargo run --manifest-path services/gateway/Cargo.toml
```
