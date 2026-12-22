#!/usr/bin/env bash
# Run the same checks as .github/workflows/ci.yml on this machine.
#
# CI runs on a clean Ubuntu x86_64 runner; this script runs the commands in
# order against the local toolchain. It does not reproduce Actions plumbing
# (checkout, artifact upload) or the multi-arch image builds in images.yml.
#
#   make ci
#   STRATUS_CI_TARGET=/path/to/target make ci      # reuse a build directory
#   STRATUS_CI_SKIP_DISK_CHECK=1 make ci           # ignore the free-space guard

set -eu

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

if ! command -v cargo >/dev/null 2>&1; then
    export PATH="$HOME/.cargo/bin:$PATH"
fi
if ! command -v go >/dev/null 2>&1; then
    export PATH="$HOME/go/bin:/usr/local/go/bin:$PATH"
fi

# Shared target directory so the checks do not scatter multi-GB targets
# through every crate. Point STRATUS_CI_TARGET at a larger disk if needed.
export CARGO_TARGET_DIR="${STRATUS_CI_TARGET:-${TMPDIR:-/tmp}/stratus-ci-target}"
export CARGO_INCREMENTAL=0
# Tests do not need debug symbols; this keeps the shared target much smaller.
export CARGO_PROFILE_DEV_DEBUG=0

step() {
    printf '\n==> %s\n' "$*"
}

free_kb="$(df -Pk "$ROOT" | awk 'NR == 2 { print $4 }')"
if [ "${STRATUS_CI_SKIP_DISK_CHECK:-0}" != "1" ]; then
    if [ "${free_kb:-0}" -lt 4000000 ]; then
        echo "error: only $((free_kb / 1024)) MB free; free space or set STRATUS_CI_SKIP_DISK_CHECK=1" >&2
        exit 1
    elif [ "${free_kb:-0}" -lt 6000000 ]; then
        echo "warning: only $((free_kb / 1024)) MB free; the checks may run out of disk" >&2
    fi
fi

echo "ci-local: target directory $CARGO_TARGET_DIR"

step "Domain (fmt, clippy, test)"
cargo fmt --manifest-path crates/domain/Cargo.toml -- --check
cargo clippy --manifest-path crates/domain/Cargo.toml --offline -- -D warnings
cargo test --manifest-path crates/domain/Cargo.toml --offline

step "YAML syntax"
ruby -e 'require "yaml"; files = Dir.glob("{deploy/compose,deploy/dev/kind,deploy/helm/stratus/crds,packages}/**/*.{yaml,yml}") + ["deploy/helm/stratus/values.yaml"]; files.each { |f| YAML.load_file(f); puts "ok " + f }'
helm template stratus deploy/helm/stratus --namespace stratus-system --set secrets.dashboardPassword=ci-test >/dev/null
helm template edge deploy/helm/gateway --set tls.enabled=true --set tls.secretName=ci-tls >/dev/null

step "Shell syntax"
sh -n deploy/install/k3s.sh
sh -n deploy/images/php/php-entrypoint
bash -n scripts/assemble-release.sh
bash -n scripts/backup-control-plane.sh
bash -n scripts/build-go-image.sh
bash -n scripts/build-php-image.sh
bash -n scripts/ci-local.sh
bash -n scripts/chart-publish.sh
bash -n scripts/chart-sign.sh
bash -n scripts/cosign-release.sh
bash -n scripts/dev-check.sh
bash -n scripts/dev.sh
bash -n scripts/preflight.sh
bash -n scripts/test-backup-control-plane.sh
bash -n scripts/test-k3s-installer.sh
bash -n scripts/rehearse-disaster-recovery.sh
bash -n scripts/rehearse-ghcr-install.sh
bash -n scripts/rehearse-upgrade-host.sh
bash -n scripts/release-dry-run.sh
bash -n scripts/test-k3s-installer.sh
bash scripts/test-backup-control-plane.sh
bash scripts/test-k3s-installer.sh
python3 -m py_compile scripts/fleet-rehearsal.py scripts/test-fleet-rehearsal.py
python3 scripts/test-fleet-rehearsal.py
python3 -m py_compile scripts/capacity-plan.py scripts/test-capacity-plan.py
python3 scripts/test-capacity-plan.py
python3 -m py_compile scripts/secret-scan.py scripts/release-artifacts.py scripts/verify-release-tag.py scripts/test-secret-scan.py
python3 scripts/test-secret-scan.py
python3 -m py_compile scripts/docs-site.py scripts/test-docs-site.py
python3 scripts/test-docs-site.py
python3 scripts/docs-site.py --check
python3 -m py_compile scripts/test-go-image.py
python3 scripts/test-go-image.py
python3 -m py_compile scripts/test-php-image.py
python3 scripts/test-php-image.py
python3 -m py_compile scripts/test-release-publishing.py
python3 scripts/test-release-publishing.py
python3 -m py_compile scripts/test-ghcr-rehearsal.py
python3 scripts/test-ghcr-rehearsal.py
python3 -m py_compile scripts/test-upgrade-rehearsal.py
python3 scripts/test-upgrade-rehearsal.py
python3 -m py_compile scripts/verify-release.py scripts/test-verify-release.py
python3 scripts/test-verify-release.py
python3 -m py_compile scripts/stub-oci-image.py scripts/test-release-dry-run.py
python3 scripts/test-release-dry-run.py
python3 -m py_compile scripts/check-action-pins.py
python3 scripts/check-action-pins.py
python3 -m py_compile scripts/vuln-gate.py scripts/test-vuln-gate.py
python3 scripts/vuln-gate.py --check-policy
python3 scripts/test-vuln-gate.py
python3 -m py_compile scripts/ghcr-legacy-cleanup.py scripts/test-ghcr-cleanup.py
python3 scripts/test-ghcr-cleanup.py

step "CLI, MCP, gateway, generated client"
cargo check --manifest-path apps/cli/Cargo.toml
cargo fmt --manifest-path apps/cli/Cargo.toml -- --check
cargo check --manifest-path apps/mcp/Cargo.toml
cargo fmt --manifest-path apps/mcp/Cargo.toml -- --check
cargo check --manifest-path services/gateway/Cargo.toml
cargo fmt --manifest-path services/gateway/Cargo.toml -- --check
cargo test --manifest-path services/gateway/Cargo.toml
cargo fmt --manifest-path packages/api-client/rust/Cargo.toml -- --check
cargo test --manifest-path packages/api-client/rust/Cargo.toml
python3 packages/api-client/generate-rust.py
cargo fmt --manifest-path packages/api-client/rust/Cargo.toml
git diff --exit-code -- packages/api-client/rust/src/lib.rs

step "Terraform provider"
(
    cd packages/terraform-provider
    test -z "$(gofmt -l .)"
    go vet ./...
    go test ./...
    python3 ../../scripts/provider-release.py --version 0.0.0-ci --platforms linux_amd64 --output ../../dist/provider-ci
)

step "SBOM (CycloneDX) and secret scan"
python3 scripts/sbom.py --check
python3 scripts/secret-scan.py --output dist/secret-scan.json

step "Secrets"
cargo fmt --manifest-path crates/secrets/Cargo.toml -- --check
cargo clippy --manifest-path crates/secrets/Cargo.toml -- -D warnings
cargo test --manifest-path crates/secrets/Cargo.toml

step "Control plane"
cargo clippy --manifest-path apps/control-plane/Cargo.toml -- -D warnings
cargo fmt --manifest-path apps/control-plane/Cargo.toml -- --check
cargo test --manifest-path apps/control-plane/Cargo.toml --lib

step "Operator"
cargo clippy --manifest-path services/operator/Cargo.toml -- -D warnings
cargo fmt --manifest-path services/operator/Cargo.toml -- --check
cargo test --manifest-path services/operator/Cargo.toml

step "All CI checks passed"
