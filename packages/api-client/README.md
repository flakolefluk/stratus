# API client

Generated from `packages/api/openapi.yaml`. Do not hand-edit `src/schema.d.ts`.

```sh
cd packages/api-client
npm install
npm run generate     # refresh src/schema.d.ts from the OpenAPI document
npm run typecheck
```

```ts
import { createClient } from '@stratus/api-client';

const request = createClient({ baseUrl: 'https://stratus.example.com', token: process.env.STRATUS_TOKEN });
const deployments = await request('get', '/environments/staging/deployments');
```

`src/index.ts` exports the generated `paths` types for narrowing responses.
The CLI and MCP server are hand-written Rust clients; this package targets
TypeScript integrations.

## Rust client

`packages/api-client/rust` is generated from the same OpenAPI document:

```sh
python3 packages/api-client/generate-rust.py
cargo test --manifest-path packages/api-client/rust/Cargo.toml
```

One async method per `operationId`. Operations with a JSON response schema
return a generated `serde` model (32 models / 43 methods today); the rest
return `serde_json::Value`. The crate is standalone (excluded from the root
workspace) and has a `smoke` example for a live control plane:

```sh
STRATUS_API_URL=http://127.0.0.1:8000 STRATUS_TOKEN=... \
STRATUS_ORGANIZATION=local \
  cargo run --manifest-path packages/api-client/rust/Cargo.toml --example smoke
```

The CI workflow regenerates the client and fails if the checked-in file drifts;
`make ci` runs that check locally along with the rest of the suite.
