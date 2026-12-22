# Laravel Go fixture application

Minimal `go.laravel.com` application used by the Laravel Go kind acceptance
flow (`docs/39-laravel-go-runtime-plan.md`, Phase 4).

- `go.mod` pins `go.laravel.com v0.5.0` and `go.sum` locks it.
- `GET /` returns the fixture release (`FIXTURE_RELEASE`).
- `GET /up` is the framework health route.
- `GET /fixture` reports Go/framework versions, database and migration state,
  fixture events, failed jobs, queue/cache/session config, and the schedule.
- `GET /fixture/record?event=<name>` inserts a fixture event directly (used
  to prove preview database branch isolation).
- `GET /fixture/queue?event=<name>&sleep=<seconds>` queues
  `RecordFixtureEvent`; `GET /fixture/fail?event=<name>` queues
  `FailFixtureEvent`, which fails once and records `<name>-retried` when
  retried through `queue:retry`.
- `GET /fixture/broadcast?event=<name>&channel=<name>&message=<text>` publishes
  immediately through the configured broadcaster (`BROADCAST_CONNECTION`),
  proving `REVERB_*` injection and fan-out; `private-` channel prefixes use the
  private channel kind. `GET /fixture` also reports `reverb_aliases` (all 17
  managed `BROADCAST_CONNECTION`/`REVERB_*`/`VITE_REVERB_*`/`PUSHER_*` keys),
  `reverb_configured`, `reverb_host`, `reverb_scheme`, `pusher_host`, and
  `broadcast_connection`. `routes/channels.go` authorizes the private
  `fixture.demo` channel at `POST /broadcasting/auth` and refuses other rooms.
- `/usr/local/bin/app reverb:start` serves the managed Reverb server
  (`REVERB_SERVER_HOST`/`REVERB_SERVER_PORT`, `REVERB_APP_*`,
  `REVERB_APP_ALLOWED_ORIGINS`); it is single-process and holds channels in
  memory.
- `GET /api/version` returns the framework and Go versions.
- Migrations create the framework cache/jobs/sessions tables plus
  `fixture_events`; `fixture:heartbeat` inserts an event and is scheduled every
  minute. `schedule:run` runs it (covered by feature tests), and deploys capture
  `schedule:list --json` into `scheduleWakeTimes` so sleeping environments wake
  when due.
- No `package.json`, so the generated Dockerfile skips Node and builds the Go
  binary only.

The fixture is a test app, not a starter template. Do not edit a migration that
has run in a shared environment; add a new one. To bump the framework, change
`require go.laravel.com` in `go.mod`, run `go mod tidy`, update
`scripts/test-go-image.py` and `docs/39`, and run `go test ./...` from this
directory. `DATABASE_URL` points at PostgreSQL in deployments; tests use
`sqlite::memory:`.
