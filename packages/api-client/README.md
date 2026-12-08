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
