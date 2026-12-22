#!/usr/bin/env python3
"""Offline checks for the Laravel Go base image (deploy/images/go).

Verifies the tag/label snapshot fixture against the runtime spec, Dockerfile,
CI workflow, and local build script. No Docker daemon or network access is
required.
"""

import json
import pathlib
import stat
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
IMAGE_DIR = ROOT / "deploy" / "images" / "go"
DOCKERFILE = IMAGE_DIR / "Dockerfile"
BUILD_SCRIPT = ROOT / "scripts" / "build-go-image.sh"
RUNTIME_SPEC = ROOT / "packages" / "runtime-specs" / "laravel-go.yaml"
WORKFLOW = ROOT / ".github" / "workflows" / "images.yml"
CI_LOCAL = ROOT / "scripts" / "ci-local.sh"
CI_WORKFLOW = ROOT / ".github" / "workflows" / "ci.yml"


def check(condition: bool, message: str) -> None:
    if not condition:
        raise AssertionError(message)


def executable(path: pathlib.Path) -> bool:
    return bool(path.stat().st_mode & stat.S_IXUSR)


def main() -> int:
    fixture = json.loads((IMAGE_DIR / "fixtures" / "expected-images.json").read_text())
    dockerfile = DOCKERFILE.read_text()
    spec = RUNTIME_SPEC.read_text()
    workflow = WORKFLOW.read_text()
    ci_local = CI_LOCAL.read_text()
    ci_workflow = CI_WORKFLOW.read_text()

    check(fixture["runtime"] == "laravel-go", "fixture runtime should be laravel-go")
    check(fixture["workdir"] == "/workspace", "fixture workdir")
    check(fixture["port"] == 8080, "fixture port")
    check(fixture["user"] == "1000:1000", "fixture user")

    # Runtime spec matches the snapshot.
    check('supported: ["1.27"]' in spec, "runtime spec should list Go 1.27")
    check('default: "1.27"' in spec, "runtime spec default Go version")
    check('node: ["24", "26"]' in spec, "runtime spec should list Node 24/26")
    check("workdir: /workspace" in spec, "runtime spec workdir")
    check("port: 8080" in spec, "runtime spec port")
    check('user: "1000:1000"' in spec, "runtime spec user")
    check(
        'base_image: "ghcr.io/flakolefluk/stratus/go:{go_version}-trixie"' in spec,
        "runtime spec base image template",
    )
    check("base_image_manifest_key: go" in spec, "runtime spec base image manifest key")
    check("STRATUS_BASE_IMAGE_MANIFEST" in spec, "runtime spec documents base image manifest pin")
    check("STRATUS_BUILD_BASE_IMAGE_GO" in spec, "runtime spec documents local override")
    check("CGO_ENABLED=0 go build -o app ." in spec, "runtime spec Go build command")
    check("/go/pkg/mod" in spec and "/tmp/go-build" in spec and "/home/app/.npm" in spec, "runtime spec build cache paths")
    check('default: "/usr/local/bin/app"' in spec, "runtime spec start command")

    # Dockerfile matrix and build arguments.
    check("ARG GO_VERSION=1.27" in dockerfile, "Dockerfile default GO_VERSION")
    check("ARG NODE_VERSION=26" in dockerfile, "Dockerfile default NODE_VERSION")
    check(
        f"ARG GO_VERSION={fixture['default_go_version']}" in dockerfile,
        "fixture default Go matches Dockerfile",
    )
    check(
        f"ARG NODE_VERSION={fixture['default_node_version']}" in dockerfile,
        "fixture default Node matches Dockerfile",
    )
    check("FROM golang:${GO_VERSION}-trixie AS builder" in dockerfile, "Dockerfile builder stage")
    check("FROM debian:trixie-slim AS runtime" in dockerfile, "Dockerfile slim runtime stage")
    check("docker.io/library/debian:trixie-slim" in dockerfile, "runtime base image label")
    check('dev.stratus.runtime="laravel-go"' in dockerfile, "runtime label")
    check('dev.stratus.go.version="${GO_VERSION}"' in dockerfile, "Go version label")
    check('dev.stratus.node.version="${NODE_VERSION}"' in dockerfile, "Node version label")
    check('dev.stratus.user="1000:1000"' in dockerfile, "user label")
    check("org.opencontainers.image.licenses=" in dockerfile, "license label")
    check("org.opencontainers.image.source=" in dockerfile, "source label")

    # Builder stage: Node from NodeSource plus npm pinned like the other images.
    check("setup_${NODE_VERSION}.x" in dockerfile, "Dockerfile installs Node from version arg")
    check("npm install -g npm@12.2.3" in dockerfile, "Dockerfile pins npm")
    check("git" in dockerfile, "builder installs git")

    # Runtime stage: slim Debian, copied toolchain, non-root 1000:1000 workspace.
    check("ca-certificates" in dockerfile, "runtime ca-certificates")
    check("tzdata" in dockerfile, "runtime tzdata")
    check("libstdc++6" in dockerfile and "libatomic1" in dockerfile, "runtime Node shared library deps")
    check("COPY --from=builder /usr/local/go /usr/local/go" in dockerfile, "copies Go toolchain")
    check("COPY --from=builder /usr/bin/node /usr/bin/node" in dockerfile, "copies node")
    check(
        "ln -sf ../lib/node_modules/npm/bin/npm-cli.js /usr/bin/npm" in dockerfile,
        "links npm into the copied node modules",
    )
    check(
        "ln -sf ../lib/node_modules/npm/bin/npx-cli.js /usr/bin/npx" in dockerfile,
        "links npx into the copied node modules",
    )
    check("COPY --from=builder /usr/lib/node_modules /usr/lib/node_modules" in dockerfile, "copies node modules")
    check("groupadd --gid 1000 app" in dockerfile, "app group uid 1000")
    check("useradd --uid 1000 --gid 1000" in dockerfile, "app user uid 1000")
    check("mkdir -p /workspace/public /workspace/storage /go" in dockerfile, "workspace layout")
    check("chown -R 1000:1000 /workspace /home/app /go" in dockerfile, "workspace ownership")
    check("ENV PATH=/usr/local/go/bin:" in dockerfile, "Go on PATH")
    check("GOTOOLCHAIN=local" in dockerfile, "pinned local toolchain")
    check("GOPATH=/go" in dockerfile, "GOPATH")
    check("GOCACHE=/tmp/go-build" in dockerfile, "writable GOCACHE")
    check("CGO_ENABLED=0" in dockerfile, "CGO disabled default")
    check("APP_ENV=production" in dockerfile, "APP_ENV default")
    check("APP_DEBUG=false" in dockerfile, "APP_DEBUG default")
    check("SERVER_HOST=0.0.0.0" in dockerfile, "SERVER_HOST default")
    check("SERVER_PORT=8080" in dockerfile, "SERVER_PORT default")
    check("APP_BASE_PATH=/workspace" in dockerfile, "APP_BASE_PATH default")
    check("WORKDIR /workspace" in dockerfile, "Dockerfile WORKDIR")
    check("USER 1000:1000" in dockerfile, "Dockerfile USER")
    check("EXPOSE 8080" in dockerfile, "Dockerfile EXPOSE")
    check("STOPSIGNAL SIGTERM" in dockerfile, "Dockerfile STOPSIGNAL")
    check('CMD ["/usr/local/bin/app"]' in dockerfile, "Dockerfile CMD")

    # Published tags match the fixture, runtime spec, and workflow matrix.
    for tag in fixture["tags"]:
        published = tag["published"]
        check(published.endswith(f":{tag['go_version']}-trixie"), f"published tag format: {published}")
        expected = spec.split('base_image: "', 1)[1].split('"', 1)[0].replace(
            "{go_version}", tag["go_version"]
        )
        check(published == expected, f"runtime spec base image mismatch: {published} != {expected}")
        check(f'"tag": "{tag["go_version"]}-trixie"' in workflow, "workflow matrix missing Go tag")
        check(f'"go_version": "{tag["go_version"]}"' in workflow, "workflow matrix missing Go version")
    check(f'"node_version": "{fixture["default_node_version"]}"' in workflow, "workflow matrix missing Node")

    # Workflow wiring: selector, changed detection, buildx, SBOM, signing, scan.
    check("go-base" in workflow, "workflow should expose go-base selector")
    check("go_base:" in workflow, "changes job should expose go_base output")
    check("has_go_base" in workflow, "workflow detects changed Go base image")
    check("go-base-build:" in workflow, "go-base build job")
    check("go-base:" in workflow, "go-base publish job")
    check("deploy/images/go" in workflow, "workflow builds deploy/images/go")
    check("--build-arg GO_VERSION=" in workflow, "workflow passes GO_VERSION")
    check("--build-arg NODE_VERSION=" in workflow, "workflow passes NODE_VERSION")
    check("scripts/sbom.py --check" in workflow, "workflow SBOM step")
    check("scripts/secret-scan.py" in workflow, "workflow secret scan step")
    check("scripts/vuln-gate.py --report dist/trivy-go-" in workflow, "Go base vulnerability gate")

    # Release plumbing includes the Go base image digest.
    check("go=" in (ROOT / "scripts" / "assemble-release.sh").read_text(), "assemble-release should pin go base image")
    check(
        '"go": "go:1.27-trixie"' in (ROOT / "scripts" / "verify-release.py").read_text(),
        "verify-release should know the go base image suffix",
    )

    # Local dev script, CI hooks, docs, and permissions.
    check(executable(BUILD_SCRIPT), "scripts/build-go-image.sh should be executable")
    subprocess.run(["bash", "-n", str(BUILD_SCRIPT)], check=True)
    build_script = BUILD_SCRIPT.read_text()
    check("--push" in build_script and "--load-kind" in build_script, "build script supports push/load-kind")
    check("--node" in build_script, "build script supports Node variant")
    check("deploy/images/go/Dockerfile" in build_script, "build script uses the Go Dockerfile")
    check("STRATUS_BUILD_BASE_IMAGE_GO" in build_script, "build script documents Go base override")
    check("test-go-image.py" in ci_local, "ci-local.sh should run test-go-image.py")
    check("test-go-image.py" in ci_workflow, "ci.yml should run test-go-image.py")
    check("build-go-image.sh" in ci_local, "ci-local.sh should syntax-check build-go-image.sh")
    check("build-go-image.sh" in ci_workflow, "ci.yml should syntax-check build-go-image.sh")

    readme = (IMAGE_DIR / "README.md").read_text()
    images_readme = (ROOT / "deploy" / "images" / "README.md").read_text()
    check("STRATUS_BUILD_BASE_IMAGE_GO" in readme, "Go image README documents base image override")
    check("scripts/build-go-image.sh" in readme, "Go image README documents local build script")
    check("1.27-trixie" in images_readme and "deploy/images/go" in images_readme, "deploy/images README lists Go image")

    # Phase 4 committed fixture app snapshot.
    app = IMAGE_DIR / "fixtures" / "laravel-go-app"
    go_mod = (app / "go.mod").read_text()
    check("module app" in go_mod, "Go fixture module name")
    check("go 1.27" in go_mod, "Go fixture go directive")
    check("require go.laravel.com v0.5.0" in go_mod, "Go fixture pins go.laravel.com v0.5.0")
    check((app / "go.sum").is_file(), "Go fixture ships go.sum")
    main_go = (app / "main.go").read_text()
    check("laravel.Run(bootstrap.Options())" in main_go, "Go fixture main runs the app")
    bootstrap = (app / "bootstrap" / "app.go").read_text()
    check('Health:' in bootstrap and '"/up"' in bootstrap, "Go fixture health route /up")
    check("postgres.Driver" in bootstrap, "Go fixture production driver is Postgres")
    check("sqlite.Driver" not in bootstrap, "Go fixture keeps SQLite test-only")
    check("migrations.All" in bootstrap and "commands.All" in bootstrap, "Go fixture registers migrations/commands")
    check("commands.Schedule" in bootstrap, "Go fixture registers schedule")
    check("jobs.RecordFixtureEvent" in bootstrap and "jobs.FailFixtureEvent" in bootstrap, "Go fixture registers queue jobs")
    routes_web = (app / "routes" / "web.go").read_text()
    routes_api = (app / "routes" / "api.go").read_text()
    check('route.Get("/", fixture.Index)' in routes_web, "Go fixture / route")
    check('route.Get("/fixture", fixture.Show)' in routes_web, "Go fixture /fixture route")
    check('route.Get("/fixture/record", fixture.RecordEvent)' in routes_web, "Go fixture direct event route")
    check('route.Get("/fixture/queue", fixture.DispatchQueue)' in routes_web, "Go fixture queue dispatch route")
    check('route.Get("/fixture/fail", fixture.DispatchFail)' in routes_web, "Go fixture fail dispatch route")
    check('route.Get("/fixture/broadcast", fixture.Broadcast)' in routes_web, "Go fixture broadcast route")
    channels_go = (app / "routes" / "channels.go").read_text()
    check('PrivateRequest("fixture.{room}"' in channels_go, "Go fixture private channel authorization")
    check("Channels: routes.Channels" in bootstrap, "Go fixture registers channel routes")
    check('route.Get("/version", version)' in routes_api, "Go fixture /api/version route")
    fixture_jobs = (app / "jobs" / "fixture_jobs.go").read_text()
    check("RecordFixtureEvent" in fixture_jobs and "FailFixtureEvent" in fixture_jobs, "Go fixture queue jobs")
    check("fixture job failed on first attempt" in fixture_jobs, "Go fixture failing job fails once")
    handler = (app / "handlers" / "fixture" / "fixture.go").read_text()
    check('"framework"' in handler and '"laravel-go"' in handler, "Go fixture /fixture reports framework")
    for field in [
        '"laravel"',
        '"go"',
        '"release"',
        '"app_env"',
        '"app_debug"',
        '"app_url"',
        '"queue_connection"',
        '"cache_store"',
        '"session_driver"',
        '"scheduler"',
        'payload["db_ok"]',
        'payload["migrations"]',
        'payload["events"]',
        'payload["failed_jobs"]',
        '"reverb_aliases"',
        '"reverb_configured"',
        '"reverb_host"',
        '"reverb_scheme"',
        '"pusher_host"',
        '"broadcast_connection"',
        '"BROADCAST_CONNECTION"',
        '"PUSHER_HOST"',
        '"VITE_REVERB_HOST"',
        'broadcast.SendNow',
    ]:
        check(field in handler, f"Go fixture /fixture reports {field}")
    migrations = (app / "database" / "migrations" / "migrations.go").read_text()
    check("create_cache_table" in migrations and "create_jobs_table" in migrations, "Go fixture framework migrations")
    check("create_sessions_table" in migrations, "Go fixture sessions migration")
    check("create_fixture_events_table" in migrations, "Go fixture fixture_events migration")
    check(
        "schema.Create(ctx, \"fixture_events\"" in (app / "database" / "migrations" / "2026_12_22_000000_create_fixture_events_table.go").read_text(),
        "Go fixture creates fixture_events table",
    )
    schedule = (app / "commands" / "schedule.go").read_text()
    check('s.Command("fixture:heartbeat").EveryMinute()' in schedule, "Go fixture schedule registers heartbeat")
    heartbeat = (app / "commands" / "heartbeat.go").read_text()
    check('Name() string        { return "fixture:heartbeat" }' in heartbeat, "Go fixture heartbeat command")
    check("fixture_events" in heartbeat, "Go fixture heartbeat writes fixture_events")
    tests = (app / "tests" / "tests.go").read_text()
    check("sqlite::memory:" in tests and "sqlite.Driver" in tests, "Go fixture tests use SQLite")
    feature = (app / "tests" / "feature" / "fixture_test.go").read_text()
    check("TestHealthAndIndexRespond" in feature, "Go fixture health/index test")
    check("TestFixtureReportsDatabaseQueueSchedulerAndEnv" in feature, "Go fixture reports test")
    check("TestHeartbeatCommandRecordsAnEvent" in feature, "Go fixture heartbeat test")
    check("TestScheduleRunRunsHeartbeat" in feature, "Go fixture schedule:run test")
    check("TestRecordEventWritesDirectly" in feature, "Go fixture direct event test")
    check("TestQueueJobRecordsAnEvent" in feature, "Go fixture queue test")
    check("TestFailingJobIsRecordedAndRetried" in feature, "Go fixture failed-job retry test")
    check("TestVersionEndpointReportsGoAndFramework" in feature, "Go fixture version test")
    check("TestFixtureReportsReverbAliases" in feature, "Go fixture reverb aliases test")
    check("TestBroadcastEndpointPublishesImmediately" in feature, "Go fixture broadcast publish test")
    check("TestPrivateChannelAuthorization" in feature, "Go fixture channel authorization test")
    fixtures_readme = (app / "README.md").read_text()
    check("go.laravel.com v0.5.0" in fixtures_readme, "Go fixture README pins framework version")
    check("/fixture/broadcast" in fixtures_readme, "Go fixture README documents broadcast endpoint")
    check("reverb:start" in fixtures_readme, "Go fixture README documents managed Reverb")
    docs_plan = (ROOT / "docs" / "39-laravel-go-runtime-plan.md").read_text()
    check("deploy/images/go/fixtures/laravel-go-app" in docs_plan, "docs/39 references the Go fixture")
    check("Phase 4" in docs_plan, "docs/39 records Phase 4")
    check("Phase 6" in docs_plan, "docs/39 records Phase 6")
    check("Phase 9" in docs_plan, "docs/39 records Phase 9")

    # Phase 10 stock starter fixture: Inertia React + Vite Plus frontend build
    # and fixture acceptance routes on the pinned laravel/go starter.
    stock = IMAGE_DIR / "fixtures" / "stock-go"
    stock_mod = (stock / "go.mod").read_text()
    check("module app" in stock_mod, "stock Go fixture module name")
    check("go 1.27" in stock_mod, "stock Go fixture go directive")
    check("require go.laravel.com v0.5.0" in stock_mod, "stock Go fixture pins go.laravel.com v0.5.0")
    check((stock / "go.sum").is_file(), "stock Go fixture ships go.sum")
    check((stock / "package-lock.json").is_file(), "stock Go fixture ships package-lock.json")
    check(not (stock / "node_modules").exists(), "stock Go fixture does not commit node_modules")
    check(not (stock / "public" / "build").exists(), "stock Go fixture does not commit built assets")
    stock_package = json.loads((stock / "package.json").read_text())
    check(stock_package.get("scripts", {}).get("build") == "vp build", "stock Go fixture builds with Vite Plus")
    deps = stock_package.get("dependencies", {})
    check("@inertiajs/react" in deps and "@inertiajs/vite" in deps, "stock Go fixture includes Inertia React")
    check("react" in deps and "tailwindcss" in deps, "stock Go fixture includes React/Tailwind")
    check("vite-plus" in stock_package.get("devDependencies", {}), "stock Go fixture pins vite-plus")
    check("laravel-vite-plugin" in stock_package.get("devDependencies", {}), "stock Go fixture includes laravel-vite-plugin")
    check("laravel(" in (stock / "vite.config.ts").read_text(), "stock Go fixture Vite config uses laravel plugin")
    check("resources/js/app.tsx" in (stock / "resources" / "views" / "app.html").read_text(), "stock Go fixture view loads the Vite entry")
    check("createInertiaApp" in (stock / "resources" / "js" / "app.tsx").read_text(), "stock Go fixture boots Inertia")
    check("Welcome" in (stock / "resources" / "js" / "pages" / "Welcome.tsx").read_text(), "stock Go fixture ships Welcome page")
    stock_bootstrap = (stock / "bootstrap" / "app.go").read_text()
    check("inertia.Middleware" in stock_bootstrap, "stock Go fixture registers Inertia middleware")
    check("Jobs:      jobs.All" in stock_bootstrap, "stock Go fixture registers jobs.All")
    check("postgres.Driver" in stock_bootstrap and "sqlite.Driver" not in stock_bootstrap, "stock Go fixture keeps SQLite test-only")
    stock_web = (stock / "routes" / "web.go").read_text()
    check('route.Get("/", welcome.Show)' in stock_web, "stock Go fixture keeps the starter welcome route")
    check('route.Get("/fixture", fixture.Show)' in stock_web, "stock Go fixture /fixture route")
    check('route.Get("/fixture/record", fixture.RecordEvent)' in stock_web, "stock Go fixture record route")
    check('route.Get("/fixture/queue", fixture.DispatchQueue)' in stock_web, "stock Go fixture queue route")
    check('route.Get("/fixture/fail", fixture.DispatchFail)' in stock_web, "stock Go fixture fail route")
    stock_handler = (stock / "handlers" / "fixture" / "fixture.go").read_text()
    for field in [
        '"framework"',
        '"laravel-go"',
        '"release"',
        '"db_ok"',
        '"migrations"',
        '"events"',
        '"failed_jobs"',
        '"queue_connection"',
        '"cache_store"',
        '"session_driver"',
        '"scheduler"',
        '"frontend_built"',
        '"frontend_entry"',
        'public", "build", "manifest.json"',
        'resources/js/app.tsx',
    ]:
        check(field in stock_handler, f"stock Go fixture /fixture reports {field}")
    stock_migrations = (stock / "database" / "migrations" / "migrations.go").read_text()
    for name in [
        "create_users_table",
        "create_sessions_table",
        "create_cache_table",
        "create_jobs_table",
        "create_fixture_events_table",
    ]:
        check(name in stock_migrations, f"stock Go fixture migration {name}")
    stock_schedule = (stock / "commands" / "schedule.go").read_text()
    check('s.Command("fixture:heartbeat").EveryMinute()' in stock_schedule, "stock Go fixture schedules heartbeat")
    check('s.Command("inspire").Hourly()' in stock_schedule, "stock Go fixture keeps starter inspire schedule")
    stock_jobs = (stock / "jobs" / "jobs.go").read_text()
    check("RecordFixtureEvent" in stock_jobs and "FailFixtureEvent" in stock_jobs, "stock Go fixture registers queue jobs")
    stock_tests = (stock / "tests" / "tests.go").read_text()
    check("sqlite::memory:" in stock_tests and "sqlite.Driver" in stock_tests, "stock Go fixture tests use SQLite")
    stock_feature = (stock / "tests" / "feature" / "fixture_test.go").read_text()
    for name in [
        "TestRecordEventWritesDirectly",
        "TestQueueJobRecordsAnEvent",
        "TestFailingJobIsRecordedAndRetried",
        "TestHeartbeatCommandAndScheduleRun",
    ]:
        check(name in stock_feature, f"stock Go fixture test {name}")
    check((stock / "tests" / "feature" / "welcome_test.go").is_file(), "stock Go fixture keeps starter welcome test")
    stock_readme = (stock / "README.md").read_text()
    check("go.laravel.com v0.5.0" in stock_readme, "stock Go fixture README pins framework version")
    check("Phase 10" in stock_readme, "stock Go fixture README references Phase 10")
    check("deploy/images/go/fixtures/stock-go" in docs_plan, "docs/39 references the stock Go fixture")

    # Negative doctor fixtures (docs/39 Phase 7): each manifest keeps the
    # incompatible requirement it is meant to trigger in the Go doctor.
    negative_dir = IMAGE_DIR / "fixtures" / "negative"
    unsupported_dir = negative_dir / "unsupported-app"
    unsupported_mod = (unsupported_dir / "go.mod").read_text()
    check("go 1.24" in unsupported_mod, "unsupported fixture uses an unsupported Go version")
    check("go.laravel.com" not in unsupported_mod, "unsupported fixture omits the Laravel Go dependency")
    check(not (unsupported_dir / "go.sum").exists(), "unsupported fixture should omit go.sum")
    check(not (unsupported_dir / "package-lock.json").exists(), "unsupported fixture should omit package-lock.json")
    incomplete_dir = negative_dir / "incomplete-app"
    incomplete_mod = (incomplete_dir / "go.mod").read_text()
    check("go 1.27" in incomplete_mod, "incomplete fixture uses supported Go 1.27")
    check("require go.laravel.com v0.5.0" in incomplete_mod, "incomplete fixture requires go.laravel.com")
    check(not (incomplete_dir / "go.sum").exists(), "incomplete fixture should omit go.sum")
    check(not (incomplete_dir / "package-lock.json").exists(), "incomplete fixture should omit package-lock.json")

    print("ok: go base image and fixture match runtime spec, workflow, local path, and release plumbing")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except AssertionError as error:
        print(f"FAIL: {error}", file=sys.stderr)
        sys.exit(1)
