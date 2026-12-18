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
ruby - "$OUT/external-dependencies.yaml" <<'RUBY'
require "yaml"
docs = YAML.load_stream(File.read(ARGV[0])).compact
names = docs.select { |d| d.is_a?(Hash) && %w[Deployment PersistentVolumeClaim].include?(d["kind"]) }
  .map { |d| d.dig("metadata", "name") }
raise "external registry still rendered bundled Zot: #{names.inspect}" if names.any? { |n| n.include?("registry") }
raise "external BuildKit still rendered bundled BuildKit: #{names.inspect}" if names.any? { |n| n.include?("buildkit") }
config = docs.select { |d| d.is_a?(Hash) && d["kind"] == "ConfigMap" }.find { |d| d["data"] && d["data"].key?("STRATUS_REGISTRY") }
data = config.fetch("data")
raise "external registry did not set STRATUS_REGISTRY: #{data["STRATUS_REGISTRY"].inspect}" unless data["STRATUS_REGISTRY"] == "registry.example.com:5000"
raise "external HTTPS registry did not set insecure=false: #{data["STRATUS_REGISTRY_INSECURE"].inspect}" unless data["STRATUS_REGISTRY_INSECURE"] == "false"
if data.key?("STRATUS_REGISTRY_URL")
  raise "external registry should not set an API URL by default: #{data["STRATUS_REGISTRY_URL"].inspect}"
end
puts "    external registry values verified"
RUBY
render external-credentials \
    --set registry.enabled=false \
    --set registry.url=registry.example.com:5000 \
    --set registry.apiUrl=http://registry.example.com:5000 \
    --set registry.insecure=true \
    --set registry.credentials.username=robot \
    --set registry.credentials.password=s3cret \
    --set registry.caCert="-----BEGIN CERTIFICATE-----"
ruby - "$OUT/external-credentials.yaml" <<'RUBY'
require "yaml"
docs = YAML.load_stream(File.read(ARGV[0])).compact
config = docs.select { |d| d.is_a?(Hash) && d["kind"] == "ConfigMap" }.find { |d| d["data"] && d["data"].key?("STRATUS_REGISTRY") }
data = config.fetch("data")
raise "external insecure registry wrong value: #{data["STRATUS_REGISTRY_INSECURE"].inspect}" unless data["STRATUS_REGISTRY_INSECURE"] == "true"
raise "external registry API URL missing: #{data["STRATUS_REGISTRY_URL"].inspect}" unless data["STRATUS_REGISTRY_URL"] == "http://registry.example.com:5000"
secret = docs.select { |d| d.is_a?(Hash) && d["kind"] == "Secret" }.find { |d| d["stringData"] && d["stringData"].key?("STRATUS_REGISTRY_USERNAME") }
entries = secret.fetch("stringData")
raise "registry username not wired" unless entries["STRATUS_REGISTRY_USERNAME"] == "robot"
raise "registry password not wired" unless entries["STRATUS_REGISTRY_PASSWORD"] == "s3cret"
raise "registry CA not wired" unless entries["STRATUS_REGISTRY_CA_CERT"] == "-----BEGIN CERTIFICATE-----"
puts "    external registry credentials and CA verified"
RUBY
render bundled-registry-defaults
ruby - "$OUT/bundled-registry-defaults.yaml" <<'RUBY'
require "yaml"
docs = YAML.load_stream(File.read(ARGV[0])).compact
config = docs.select { |d| d.is_a?(Hash) && d["kind"] == "ConfigMap" }.find { |d| d["data"] && d["data"].key?("STRATUS_REGISTRY") }
data = config.fetch("data")
raise "bundled registry should use HTTP Zot: #{data["STRATUS_REGISTRY_INSECURE"].inspect}" unless data["STRATUS_REGISTRY_INSECURE"] == "true"
raise "bundled registry default host wrong: #{data["STRATUS_REGISTRY"].inspect}" unless data["STRATUS_REGISTRY"] == "stratus-registry:5000"
secret = docs.select { |d| d.is_a?(Hash) && d["kind"] == "Secret" }.find { |d| d["stringData"] && d["stringData"].key?("APP_KEY") }
raise "registry credentials should be absent by default" if secret["stringData"].key?("STRATUS_REGISTRY_USERNAME")
puts "    bundled registry defaults verified"
RUBY
render image-policy \
    --set isolation.imagePolicy.enabled=true \
    --set isolation.imagePolicy.requireDigest=true \
    --set 'isolation.imagePolicy.allowedPrefixes={registry.example.com/stratus/,host.docker.internal:5050/}'

DIGEST_CP="sha256:$(printf '1%.0s' {1..64})"
DIGEST_GATEWAY="sha256:$(printf '2%.0s' {1..64})"
DIGEST_OPERATOR="sha256:$(printf '3%.0s' {1..64})"
DIGEST_WAKE="sha256:$(printf '4%.0s' {1..64})"
render digest-pinned \
    --set image.repository=registry.example.com/stratus/control-plane \
    --set image.digest="$DIGEST_CP" \
    --set gateway.image.repository=registry.example.com/stratus/gateway \
    --set gateway.image.digest="$DIGEST_GATEWAY" \
    --set operator.image.repository=registry.example.com/stratus/operator \
    --set operator.image.digest="$DIGEST_OPERATOR" \
    --set operator.wakeProxyImage.repository=registry.example.com/stratus/wake-proxy \
    --set operator.wakeProxyImage.digest="$DIGEST_WAKE"
DIGEST_CP="$DIGEST_CP" DIGEST_GATEWAY="$DIGEST_GATEWAY" \
DIGEST_OPERATOR="$DIGEST_OPERATOR" DIGEST_WAKE="$DIGEST_WAKE" \
ruby - "$OUT/digest-pinned.yaml" <<'RUBY'
require "yaml"
docs = YAML.load_stream(File.read(ARGV[0])).compact
deployments = docs.select { |d| d.is_a?(Hash) && d["kind"] == "Deployment" }
  .to_h { |d| [d.dig("metadata", "name"), d] }
expected = {
  "stratus-control-plane" => "registry.example.com/stratus/control-plane@#{ENV.fetch('DIGEST_CP')}",
  "stratus-gateway" => "registry.example.com/stratus/gateway@#{ENV.fetch('DIGEST_GATEWAY')}",
  "stratus-operator" => "registry.example.com/stratus/operator@#{ENV.fetch('DIGEST_OPERATOR')}"
}
expected.each do |name, image|
  deployment = deployments.fetch(name)
  spec = deployment.dig("spec", "template", "spec") || {}
  images = ((spec["containers"] || []) + (spec["initContainers"] || [])).map { |c| c["image"] }
  raise "#{name}: expected only #{image}, got #{images.inspect}" unless images == [image] || (name == "stratus-control-plane" && images == [image, image])
  raise "#{name}: still references a tag" if images.any? { |i| i.include?(":0.1.0") }
end
operator_env = deployments.fetch("stratus-operator").dig("spec", "template", "spec", "containers", 0, "env") || []
wake = operator_env.find { |e| e["name"] == "STRATUS_WAKE_PROXY_IMAGE" }
wake_image = "registry.example.com/stratus/wake-proxy@#{ENV.fetch('DIGEST_WAKE')}"
raise "wake proxy image: expected #{wake_image}, got #{wake.inspect}" unless wake && wake["value"] == wake_image
puts "    digest-pinned images verified for control plane, gateway, operator, wake proxy"
RUBY
if helm template stratus "$CHART" --namespace stratus-system \
    --set secrets.dashboardPassword=ci-test --set image.digest=not-a-digest >/dev/null 2>&1; then
    echo "malformed image digest was accepted" >&2
    exit 1
fi
echo "==> rejected malformed digest"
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
