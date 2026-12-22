# Go base image

Laravel Go build/runtime base: Debian trixie with the Go 1.27 toolchain, Node
26 (Node 24 minimum), npm, git, ca-certificates, and tzdata
(`docs/39-laravel-go-runtime-plan.md`, Phase 1). Images are multi-arch
(`linux/amd64`, `linux/arm64`) and run as `1000:1000` in `/workspace`.

| Tag | Go | Node | Base |
|---|---|---|---|
| `ghcr.io/flakolefluk/stratus/go:1.27-trixie` | 1.27 | 26 | `debian:trixie-slim` runtime |

`Dockerfile` is multi-stage: the builder stage installs Node and npm from the
NodeSource `NODE_VERSION` distribution on `golang:1.27-trixie`, and the slim
runtime stage copies `/usr/local/go` and Node into `debian:trixie-slim` with
`ca-certificates`, `tzdata`, and `git`. The final image keeps the toolchain so
generated Laravel Go builds can run `npm ci`/`npm run build` and
`CGO_ENABLED=0 go build -o app .` without a second base image.
`GOTOOLCHAIN=local` keeps builds on the pinned Go version.

## Build

```sh
docker build --build-arg GO_VERSION=1.27 --build-arg NODE_VERSION=26 \
  -t stratus/go:1.27-trixie deploy/images/go
```

Multi-arch builds are defined in `.github/workflows/images.yml`. Local dev
uses `scripts/build-go-image.sh`, which builds the image and can push it to
the dev Zot registry and/or load it into kind:

```sh
scripts/build-go-image.sh --push                 # build + push 127.0.0.1:5050/stratus/go:1.27-trixie
scripts/build-go-image.sh --push --load-kind
```

Then point the control plane at the local image tag instead of `ghcr.io`:

```sh
STRATUS_BUILD_BASE_IMAGE_GO=host.docker.internal:5050/stratus/go:1.27-trixie
```

Release manifests pin the digest under `release.base_images.go`; the runtime
spec (`packages/runtime-specs/laravel-go.yaml`) declares
`base_image_manifest_key: go`.

## Smoke check

The image runs any Go binary directly. A minimal check verifies the toolchain
and a compiled binary:

```sh
docker run --rm stratus/go:1.27-trixie sh -c 'go version && node --version && npm --version'
```

Runtime defaults baked into the image: `APP_ENV=production`, `APP_DEBUG=false`,
`SERVER_HOST=0.0.0.0`, `SERVER_PORT=8080`, `APP_BASE_PATH=/workspace`,
`CGO_ENABLED=0`. The image runs as `1000:1000` with writable
`/workspace/public`, `/workspace/storage`, and `/tmp/go-build`; `STOPSIGNAL`
is `SIGTERM` so the binary can drain on shutdown.

## Fixture app

`fixtures/laravel-go-app` is the committed minimal `go.laravel.com v0.5.0`
fixture used for live kind acceptance (Phases 4–6 of `docs/39`): `/up`, `/`,
`/fixture`, `/api/version`, framework and `fixture_events` migrations, and the
`fixture:heartbeat` schedule (runnable via `schedule:run`, listed as JSON for
deploy-time wake capture), fixture broadcast endpoint, and managed Reverb
(`/usr/local/bin/app reverb:start`) env reporting. It has no `package.json`, so
generated builds skip Node. `fixtures/stock-go` is the pinned `laravel/go`
starter (`c849ba1`, Inertia React + Vite Plus frontend, `package.json`/lock,
real starter migrations/commands) with fixture acceptance routes and the same
test-only SQLite setup; its in-cluster build exercises `npm ci`, `npm run
build`, and the generated Go Dockerfile. Run its tests with `go test ./...`
from either fixture directory (tests use SQLite in memory; production
registers Postgres only), or check the repository-level snapshot with
`python3 scripts/test-go-image.py`.
