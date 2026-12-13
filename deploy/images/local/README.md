# Local install images

These Dockerfiles build the Stratus images from **prebuilt Linux release
binaries** so a chart install can be exercised without publishing to a
registry. They are for smoke tests on a local cluster; releases use the
multi-stage Dockerfiles in `apps/control-plane`, `services/operator`,
`services/gateway`, and `services/wake-proxy`.

The binaries must be Linux binaries. On a macOS host, build them in a Linux
container, for example:

```sh
docker run --rm -v "$PWD":/src -v /tmp/stratus-linux-target:/target \
  -w /src rust:1.100-bookworm \
  cargo build --release --manifest-path apps/control-plane/Cargo.toml --bin stratus-control-plane
```

Repeat for the operator, gateway, and wake-proxy bins, then point
`STRATUS_BIN_DIR` at a directory containing:

- `stratus-control-plane`
- `stratus-operator`
- `stratus-gateway`
- `stratus-wake-proxy`

`scripts/install-local-release.sh` stages those binaries plus the migrations,
views, and built frontend assets, builds `stratus/{control-plane,operator,
gateway,wake-proxy}:local`, loads them into the current kind cluster, and
installs a second release against external Postgres/Valkey.
