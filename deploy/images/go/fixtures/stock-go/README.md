# Laravel Go stock starter fixture

Pinned copy of the `github.com/laravel/go` Go starter (`c849ba1`, Go 1.27,
`go.laravel.com v0.5.0`) used by the Laravel Go full acceptance flow
(`docs/39-laravel-go-runtime-plan.md`, Phase 10). It keeps the real starter
layout — Inertia React + Vite Plus frontend (`package.json`,
`package-lock.json`, `vite.config.ts`, `resources/js/pages/Welcome.tsx`),
`users`/`sessions`/`cache`/`jobs` migrations, `inspire` command and
`example-channel` — so the in-cluster build exercises `npm ci`,
`npm run build`, and `CGO_ENABLED=0 go build`.

Fixture-only additions on top of the starter:

- `handlers/fixture` + `GET /fixture` JSON reporting Go/framework versions,
  release (`FIXTURE_RELEASE`), env, database/migration state, events, failed
  jobs, queue/cache/session config, `frontend_built`/`frontend_entry` from
  `public/build/manifest.json`, and the schedule.
- `GET /fixture/record?event=<name>` inserts an event directly (preview branch
  isolation), `GET /fixture/queue?event=<name>` queues `RecordFixtureEvent`,
  and `GET /fixture/fail?event=<name>` queues `FailFixtureEvent` (fails once,
  retries to `<name>-retried`).
- `fixture:heartbeat` command scheduled every minute (alongside the starter's
  hourly `inspire`) plus the `fixture_events` migration.
- Tests use SQLite in memory (`tests.New` appends `sqlite.Driver`); production
  still registers only `postgres.Driver`.

Run `go test ./...` and `npm ci && npm run build` from this directory. To bump
the framework, change `require go.laravel.com` in `go.mod`, run `go mod tidy`,
update `scripts/test-go-image.py` and `docs/39`, then run the tests.
