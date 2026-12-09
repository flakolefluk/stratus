# Contributing to Stratus

Stratus is a self-hosted Laravel Cloud: a control plane, CLI, MCP server,
operator, gateway, and resource manager, all in Rust. The project is built in
short vertical loops, and contributions are expected to leave the tree green.

## Before you start

- Read `AGENTS.md` (conventions and loop discipline) and
  `docs/08-current-state.md` (where the project is and how to resume).
- For anything irreversible — a new resource type, a storage or tenancy
  decision, a compatibility contract — open an ADR in `docs/adr/` first.
- v0.1 targets Laravel Rust applications only. Do not add another runtime
  without an ADR.

## Development

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
make yaml            # parse deploy/ and packages/ YAML
sh -n deploy/install/k3s.sh
```

`make test` runs the domain crate; `make check-light` covers CLI, MCP, and the
gateway; `make check-heavy` covers the control plane and operator. Frontend
checks live in `apps/control-plane`:

```sh
npm run types:check
npm run check
npm run build
```

A live validation environment is described in `docs/08-current-state.md`
(kind + port-forwards + the dev control plane). Prefer verifying a change
against it over unit tests alone.

## Code

- Match the surrounding code; do not introduce a second way to do something.
- Resource-oriented handlers (`index`, `show`, `store`, `update`, `destroy`),
  domain actions in `src/actions`, thin console callbacks.
- Keep a model, its enums, policy, and factory in one file.
- New migrations are forward-only; add the file and touch
  `apps/control-plane/src/app.rs` so the `migrations!` macro re-expands.
- Every user-visible change updates the matching doc (`docs/06`, `docs/07`,
  `docs/08`, OpenAPI under `packages/api`, and the CLI/MCP READMEs).

## Tests

- HTTP behavior gets a feature test.
- Jobs, listeners, and scheduled logic get direct tests.
- Fakes (`queue::fake`, `FakeBuildBackend`, in-memory exporters) are preferred
  over sleeping or real infrastructure.
- Every platform service needs a conformance test.

## Pull requests

- One vertical slice per PR; include the verification output (commands, status
  codes, pod state) and the doc updates.
- Do not commit secrets, tokens, kubeconfigs, or generated build artifacts.
- CI must be green; `cargo fmt --check` and clippy with `-D warnings` are
  mandatory.

## Reporting security issues

Do not open a public issue. See `SECURITY.md`.
