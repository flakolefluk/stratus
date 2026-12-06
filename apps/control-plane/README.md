# Stratus control plane

A Laravel Rust application (Axum/Tokio under the framework) that owns:

- organizations, applications, environments, deployments
- the deploy state machine and queue
- the dashboard (Inertia + React)
- the JSON:API surface
- resource and domain metadata

## Layout

```
src/
├─ app.rs                 Application::configure(), routing, middleware
├─ models/                models + relationships (Laravel Rust conventions)
├─ actions/               domain operations
├─ http/handlers/         resource-oriented handlers
├─ http/middleware/       Inertia shared props
├─ routes/                web + api
├─ services/              cluster access (trait)
└─ support/               small utilities
database/migrations/      forward-only migrations
resources/js/pages/       Inertia + React pages
```

## Local development

Requires Postgres 17 and the Laravel CLI.

```sh
docker run -d --name stratus-pg \
  -e POSTGRES_HOST_AUTH_METHOD=trust \
  -e POSTGRES_DB=stratus \
  -p 5432:5432 \
  -v stratus-pg-data:/var/lib/postgresql/data \
  postgres:17

export PATH="$HOME/.cargo/bin:$HOME/.laravel/bin:$PATH"
cp .env.example .env
laravel key:generate
laravel migrate
npm install
npm run build
laravel dev
```

Open <http://127.0.0.1:8000>.

> The M0 scaffold is written but not built on the current machine because the
> disk is nearly full. Use `cargo check` once dependencies are available.

## API

```
GET  /api/applications
POST /api/applications
GET  /api/applications/{application}/environments
POST /api/applications/{application}/environments
GET  /api/environments/{environment}/deployments
POST /api/environments/{environment}/deployments
```

Route model binding uses slugs for applications and environments, IDs for
deployments.

## Pinning

`laravel-rust` is pinned to `=0.1.4` (the version validated by Siren). Upgrade
deliberately and run the Siren E2E scenario.
