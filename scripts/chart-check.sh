#!/usr/bin/env bash
# Render and validate the chart across the supported value combinations.
#
#   scripts/chart-check.sh
#
# No cluster is required: this catches template errors, invalid YAML, and
# accidentally dropped resources before an install.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

CHART=deploy/helm/stratus
OUT="$(mktemp -d)"
trap 'rm -rf "$OUT"' EXIT

render() {
    local name="$1"
    shift
    echo "==> render $name"
    helm template stratus "$CHART" --namespace stratus-system \
        --set secrets.dashboardPassword=ci-test "$@" >"$OUT/$name.yaml"
    ruby - "$OUT/$name.yaml" <<'RUBY'
require "yaml"
path = ARGV[0]
documents = YAML.load_stream(File.read(path)).compact
raise "#{path}: no Kubernetes documents rendered" if documents.empty?
raise "#{path}: missing a Deployment" unless documents.any? { |doc| doc.is_a?(Hash) && doc["kind"] == "Deployment" }
puts "    #{documents.length} documents"
RUBY
}

helm lint "$CHART" --set secrets.dashboardPassword=ci-test

render default
render hardened \
    --set controlPlane.replicas=2 \
    --set gateway.replicas=2 \
    --set operator.replicas=2 \
    --set networkPolicy.enabled=true \
    --set autoscaling.controlPlane.enabled=true \
    --set metrics.serviceMonitor.enabled=true \
    --set metrics.prometheusRule.enabled=true \
    --set metrics.dashboard.enabled=true
render external-dependencies \
    --set postgres.mode=external \
    --set postgres.url=postgres://user:pass@db.example.com:5432/stratus \
    --set valkey.enabled=false \
    --set valkey.url=redis://redis.example.com:6379 \
    --set registry.enabled=false \
    --set registry.url=registry.example.com:5000 \
    --set buildkit.enabled=false \
    --set buildkit.addr=tcp://buildkit.example.com:1234
render image-policy \
    --set isolation.imagePolicy.enabled=true \
    --set isolation.imagePolicy.requireDigest=true \
    --set 'isolation.imagePolicy.allowedPrefixes={registry.example.com/stratus/,host.docker.internal:5050/}'
render second-release \
    --set operator.enabled=false \
    --set ingress.enabled=false
helm template other "$CHART" --namespace other-system \
    --set secrets.dashboardPassword=ci-test >"$OUT/other.yaml"
ruby - "$OUT/other.yaml" <<'RUBY'
require "yaml"
documents = YAML.load_stream(File.read(ARGV[0])).compact
raise "second release did not render" if documents.empty?
puts "==> render second-release-name: #{documents.length} documents"
RUBY

echo "chart-check: all renders passed"
