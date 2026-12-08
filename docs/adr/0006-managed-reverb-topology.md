# ADR-0006: Managed Reverb is per environment in v0.1

- Status: Accepted
- Date: 2026-12-08
- Deciders: project owner

## Context

Applications on the platform need a Pusher-compatible WebSocket server. The
reference products solve this differently:

- **Laravel Cloud** sells org-level **WebSocket clusters**. A cluster has a
  region and a concurrent-connection ceiling, hosts one or more **WebSocket
  applications** (each with its own `REVERB_APP_ID/KEY/SECRET`, allowed origins,
  and connection allocation), and is attached to environments. Attaching injects
  `BROADCAST_CONNECTION=reverb`, the server `REVERB_*` variables, the browser
  `VITE_REVERB_*` variables, and `PUSHER_*` for non-Laravel stacks. One cluster
  can serve many apps; detaching does not delete it. The public host looks like
  `ws-<id>-reverb.laravel.cloud`.
- **Coolify** runs Reverb as a service inside its own container and routes
  `/app/*` on the main proxy (or a separate realtime hostname).
- **Ploi** runs `reverb:start` as a worker on the application server.

Stratus is Kubernetes-native and already models environments, databases,
caches, and queues as CRs reconciled by the operator. Reverb is a `Reverb` CR
today: the operator turns it into a Deployment and Service, and the gateway
routes the CR's hosts with WebSocket fan-out.

Two constraints shape the decision:

- v0.1 has no cross-environment shared state for Reverb presence. A shared
  cluster would still pin presence to one pod (sticky routing) and adds a
  capacity-allocation model before the crate supports Redis scaling.
- The platform is optimized for isolation and a small, readable surface, not
  for selling reserved connection capacity.

## Decision

Provision **one `Reverb` server per environment** in v0.1:

- The control plane owns a `Reverb` CR named `<environment>-reverb` and creates
  it on enable, deletes it on disable/destroy, and sweeps orphans hourly.
- Credentials are reused from the environment when present and otherwise
  generated; they are injected as `REVERB_*`, `VITE_REVERB_*`, and `PUSHER_*`,
  matching Laravel Cloud's variable surface.
- Allowed origins are an optional per-server list. Values are normalized to the
  `Origin` host Reverb compares, so both `https://app.example.com` and
  `app.example.com` work.
- Host policy: prefer the short `ws.<base domain>`; if another Reverb CR claims
  it, use `ws.<environment>.<base domain>`. An explicit host that another CR
  claims returns **409**.
- Cloning an environment or importing an application provisions a fresh server
  with fresh credentials and a unique host.

## Consequences

- Isolation and a simple mental model: each environment's WebSocket server
  lives and dies with it, and one environment cannot exhaust another's
  connections.
- More Deployments than a shared-cluster design, and no cross-environment
  presence sharing yet.
- The public URL is per environment, not a cluster-wide `ws-<id>` host. A
  shared hostname can be layered on later without changing the injected
  variables.
- When `laravel-rust-reverb` gains Redis-backed presence, revisit this decision
  and introduce an org-level `ReverbCluster` CR with per-application
  credentials and connection allocations. That is additive: the per-environment
  `Reverb` CR can become an attachment to a cluster.
- External providers (Pusher, Ably) remain possible by setting their variables
  manually, as in Laravel Cloud.

## Alternatives considered

- **Org-level cluster CRD now.** Closer to Laravel Cloud, but requires a new
  CRD, allocation UI, and a shared-host routing model before the crate can
  share presence. Deferred.
- **Run Reverb inside the application container.** Removes a CR but couples
  WebSocket restarts to the app and makes scaling/health checks harder.
- **Do not manage Reverb.** Users bring Pusher/Ably. Works, but breaks the
  "batteries included" dogfood story and the Siren acceptance target.
