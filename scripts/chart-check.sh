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
ruby - "$OUT/default.yaml" <<'RUBY'
require "yaml"
docs = YAML.load_stream(File.read(ARGV[0])).compact
deployments = docs.select { |d| d.is_a?(Hash) && d["kind"] == "Deployment" }.to_h { |d| [d.dig("metadata", "name"), d] }
mcp = deployments["stratus-mcp"] or raise "missing stratus-mcp Deployment"
image = mcp.dig("spec", "template", "spec", "containers", 0, "image")
raise "mcp default image wrong: #{image.inspect}" unless image == "ghcr.io/flakolefluk/stratus/mcp:0.1.0"
service = docs.find { |d| d.is_a?(Hash) && d["kind"] == "Service" && d.dig("metadata", "name") == "stratus-mcp" }
raise "missing stratus-mcp Service" unless service
ingress = docs.find { |d| d.is_a?(Hash) && d["kind"] == "Ingress" && d.dig("metadata", "name") == "stratus-console" }
paths = ingress.dig("spec", "rules", 0, "http", "paths") || []
mcp_path = paths.find { |p| p["path"] == "/mcp" }
raise "ingress missing /mcp route" unless mcp_path && mcp_path.dig("backend", "service", "name") == "stratus-mcp"
annotations = ingress.dig("metadata", "annotations") || {}
raise "default console ingress should use the chart self-signed Issuer: #{annotations.inspect}" unless annotations["cert-manager.io/issuer"] == "stratus-console"
console_issuer = docs.find { |d| d.is_a?(Hash) && d["kind"] == "Issuer" && d.dig("metadata", "name") == "stratus-console" }
raise "missing default console Issuer" unless console_issuer && console_issuer.dig("spec", "selfSigned") == {}
gateway_service = docs.find { |d| d.is_a?(Hash) && d["kind"] == "Service" && d.dig("metadata", "name") == "stratus-gateway" }
raise "gateway service should default to ClusterIP: #{gateway_service.inspect}" unless gateway_service && gateway_service.dig("spec", "type") == "ClusterIP"
http_edge = docs.find { |d| d.is_a?(Hash) && d["kind"] == "IngressRoute" && d.dig("metadata", "name") == "stratus-edge" }
raise "missing Traefik HTTP edge catch-all IngressRoute" unless http_edge
edge_route = (http_edge.dig("spec", "routes") || []).first || {}
raise "HTTP edge catch-all should route to the gateway: #{edge_route.inspect}" unless edge_route["match"] == "HostRegexp(`.+`)" && edge_route.dig("services", 0, "name") == "stratus-gateway"
raise "HTTP edge catch-all should have low priority" unless edge_route["priority"] == 1
raise "TLS passthrough should not render when gateway TLS is disabled" if docs.any? { |d| d.is_a?(Hash) && d["kind"] == "IngressRouteTCP" }
build_cache = docs.find { |d| d.is_a?(Hash) && d["kind"] == "PersistentVolumeClaim" && d.dig("metadata", "name") == "stratus-build-cache" }
raise "missing build cache PVC" unless build_cache
raise "build cache PVC must live in the tenant namespace: #{build_cache.dig("metadata", "namespace").inspect}" unless build_cache.dig("metadata", "namespace") == "default"
config = docs.find { |d| d.is_a?(Hash) && d["kind"] == "ConfigMap" && d.dig("metadata", "name") == "stratus-config" }
registry = config.dig("data", "STRATUS_REGISTRY")
raise "bundled registry host should be namespace-qualified: #{registry.inspect}" unless registry == "stratus-registry.stratus-system.svc.cluster.local:5000"
raise "API auth must be required by default: #{config.dig('data', 'STRATUS_AUTH_REQUIRED').inspect}" unless config.dig("data", "STRATUS_AUTH_REQUIRED") == "true"
raise "gateway namespace missing: #{config.dig('data', 'STRATUS_GATEWAY_NAMESPACE').inspect}" unless config.dig("data", "STRATUS_GATEWAY_NAMESPACE") == "stratus-system"
registry_service = docs.find { |d| d.is_a?(Hash) && d["kind"] == "Service" && d.dig("metadata", "name") == "stratus-registry" }
raise "bundled registry Service should be NodePort: #{registry_service.inspect}" unless registry_service && registry_service.dig("spec", "type") == "NodePort" && registry_service.dig("spec", "ports", 0, "nodePort") == 30500
cp_role = docs.find { |d| d.is_a?(Hash) && d["kind"] == "ClusterRole" && d.dig("metadata", "name") == "stratus-control-plane" }
rules = cp_role.dig("rules") || []
has_rule = ->(group, resource, verb) {
  rules.any? { |r| (r["apiGroups"] || []).include?(group) && (r["resources"] || []).include?(resource) && (r["verbs"] || []).include?(verb) }
}
raise "control plane RBAC missing cronjobs get" unless has_rule.call("batch", "cronjobs", "get")
raise "control plane RBAC missing PVC patch" unless has_rule.call("", "persistentvolumeclaims", "patch")
raise "control plane RBAC missing pods/exec create" unless has_rule.call("", "pods/exec", "create")
raise "control plane RBAC missing networkpolicies patch" unless has_rule.call("networking.k8s.io", "networkpolicies", "patch")
op_role = docs.find { |d| d.is_a?(Hash) && d["kind"] == "ClusterRole" && d.dig("metadata", "name") == "stratus-operator" }
op_rules = op_role.dig("rules") || []
op_rule = ->(group, resource, verb) {
  op_rules.any? { |r| (r["apiGroups"] || []).include?(group) && (r["resources"] || []).include?(resource) && (r["verbs"] || []).include?(verb) }
}
raise "operator RBAC missing HPA get" unless op_rule.call("autoscaling", "horizontalpodautoscalers", "get")
raise "operator RBAC missing PDB create" unless op_rule.call("policy", "poddisruptionbudgets", "create")
buildkit_addr = config.dig("data", "STRATUS_BUILDKIT_ADDR")
raise "bundled buildkit address should be namespace-qualified: #{buildkit_addr.inspect}" unless buildkit_addr == "tcp://stratus-buildkit.stratus-system.svc.cluster.local:1234"
buildkit = deployments["stratus-buildkit"] or raise "missing stratus-buildkit Deployment"
bk_sc = buildkit.dig("spec", "template", "spec", "containers", 0, "securityContext") || {}
raise "buildkit must run unconfined AppArmor on Ubuntu/k3s: #{bk_sc.inspect}" unless bk_sc.dig("appArmorProfile", "type") == "Unconfined"
raise "buildkit must run unconfined seccomp: #{bk_sc.inspect}" unless bk_sc.dig("seccompProfile", "type") == "Unconfined"
cp_env = deployments["stratus-control-plane"].dig("spec", "template", "spec", "containers", 0, "env") || []
scheduler = (deployments["stratus-control-plane"].dig("spec", "template", "spec", "containers") || []).find { |c| c["name"] == "scheduler" }
raise "control plane missing scheduler container" unless scheduler
raise "scheduler command wrong: #{scheduler['command'].inspect}" unless scheduler["command"] == ["stratus-control-plane", "schedule:work"]
mcp_url = cp_env.find { |e| e["name"] == "STRATUS_MCP_URL" }
raise "control plane missing STRATUS_MCP_URL" unless mcp_url
raise "STRATUS_MCP_URL wrong: #{mcp_url["value"].inspect}" unless mcp_url["value"] == "https://console.apps.example.com/mcp"
trusted = cp_env.find { |e| e["name"] == "STRATUS_TRUSTED_HOSTS" }
raise "control plane missing STRATUS_TRUSTED_HOSTS" unless trusted
raise "STRATUS_TRUSTED_HOSTS wrong: #{trusted["value"].inspect}" unless trusted["value"].include?("stratus-control-plane.stratus-system.svc.cluster.local")
puts "    mcp deployment, service, ingress route, and STRATUS_MCP_URL verified"
RUBY
render acme-console-tls \
    --set gateway.tls.acme.enabled=true \
    --set gateway.tls.acme.email=ops@example.com
ruby - "$OUT/acme-console-tls.yaml" <<'RUBY'
require "yaml"
docs = YAML.load_stream(File.read(ARGV[0])).compact
ingress = docs.find { |d| d.is_a?(Hash) && d["kind"] == "Ingress" && d.dig("metadata", "name") == "stratus-console" }
annotations = ingress.dig("metadata", "annotations") || {}
raise "acme console ingress should use the release ACME issuer: #{annotations.inspect}" unless annotations["cert-manager.io/cluster-issuer"] == "stratus-acme"
raise "acme render should not use a self-signed Issuer" if docs.any? { |d| d.is_a?(Hash) && d["kind"] == "Issuer" && d.dig("metadata", "name") == "stratus-console" }
puts "    acme console issuer annotation verified"
RUBY
render existing-console-issuer \
    --set gateway.tls.certManagerIssuer=corp-ca
ruby - "$OUT/existing-console-issuer.yaml" <<'RUBY'
require "yaml"
docs = YAML.load_stream(File.read(ARGV[0])).compact
ingress = docs.find { |d| d.is_a?(Hash) && d["kind"] == "Ingress" && d.dig("metadata", "name") == "stratus-console" }
annotations = ingress.dig("metadata", "annotations") || {}
raise "existing issuer console ingress wrong: #{annotations.inspect}" unless annotations["cert-manager.io/cluster-issuer"] == "corp-ca"
puts "    existing console issuer annotation verified"
RUBY
render gateway-tls-edge \
    --set gateway.tls.enabled=true \
    --set gateway.tls.secretName=stratus-console-tls
ruby - "$OUT/gateway-tls-edge.yaml" <<'RUBY'
require "yaml"
docs = YAML.load_stream(File.read(ARGV[0])).compact
tcp = docs.find { |d| d.is_a?(Hash) && d["kind"] == "IngressRouteTCP" && d.dig("metadata", "name") == "stratus-edge-tls" }
raise "missing Traefik TLS passthrough IngressRouteTCP" unless tcp
raise "TLS passthrough must be enabled" unless tcp.dig("spec", "tls", "passthrough") == true
route = (tcp.dig("spec", "routes") || []).first || {}
raise "TLS passthrough should match all SNI and target gateway:443: #{route.inspect}" unless route["match"] == "HostSNI(`*`)" && route.dig("services", 0, "name") == "stratus-gateway" && route.dig("services", 0, "port") == 443
gateway = docs.find { |d| d.is_a?(Hash) && d["kind"] == "Deployment" && d.dig("metadata", "name") == "stratus-gateway" }
secret = gateway.dig("spec", "template", "spec", "volumes").find { |v| v["name"] == "gateway-tls" }
raise "gateway should mount the configured default TLS secret: #{secret.inspect}" unless secret && secret.dig("secret", "secretName") == "stratus-console-tls"
puts "    gateway TLS + Traefik passthrough verified"
RUBY
render tenant-namespace \
    --set controlPlane.env.STRATUS_NAMESPACE=apps
ruby - "$OUT/tenant-namespace.yaml" <<'RUBY'
require "yaml"
docs = YAML.load_stream(File.read(ARGV[0])).compact
pvc = docs.find { |d| d.is_a?(Hash) && d["kind"] == "PersistentVolumeClaim" && d.dig("metadata", "name") == "stratus-build-cache" }
raise "build cache PVC should follow STRATUS_NAMESPACE: #{pvc.inspect}" unless pvc && pvc.dig("metadata", "namespace") == "apps"
tenant = docs.find { |d| d.is_a?(Hash) && d["kind"] == "ConfigMap" && d.dig("metadata", "name") == "stratus-config" }
raise "gateway namespace should stay the release namespace: #{tenant.dig('data', 'STRATUS_GATEWAY_NAMESPACE').inspect}" unless tenant.dig("data", "STRATUS_GATEWAY_NAMESPACE") == "stratus-system"
registry_service = docs.find { |d| d.is_a?(Hash) && d["kind"] == "Service" && d.dig("metadata", "name") == "stratus-registry" }
raise "registry nodePort should be configurable: #{registry_service.inspect}" unless registry_service && registry_service.dig("spec", "ports", 0, "nodePort") == 30500
puts "    tenant build-cache namespace verified"
RUBY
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
raise "bundled registry default host wrong: #{data["STRATUS_REGISTRY"].inspect}" unless data["STRATUS_REGISTRY"] == "stratus-registry.stratus-system.svc.cluster.local:5000"
raise "bundled buildkit address wrong: #{data["STRATUS_BUILDKIT_ADDR"].inspect}" unless data["STRATUS_BUILDKIT_ADDR"] == "tcp://stratus-buildkit.stratus-system.svc.cluster.local:1234"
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
DIGEST_MCP="sha256:$(printf '5%.0s' {1..64})"
render digest-pinned \
    --set image.repository=registry.example.com/stratus/control-plane \
    --set image.digest="$DIGEST_CP" \
    --set gateway.image.repository=registry.example.com/stratus/gateway \
    --set gateway.image.digest="$DIGEST_GATEWAY" \
    --set operator.image.repository=registry.example.com/stratus/operator \
    --set operator.image.digest="$DIGEST_OPERATOR" \
    --set operator.wakeProxyImage.repository=registry.example.com/stratus/wake-proxy \
    --set operator.wakeProxyImage.digest="$DIGEST_WAKE" \
    --set mcp.image.repository=registry.example.com/stratus/mcp \
    --set mcp.image.digest="$DIGEST_MCP"
DIGEST_CP="$DIGEST_CP" DIGEST_GATEWAY="$DIGEST_GATEWAY" \
DIGEST_OPERATOR="$DIGEST_OPERATOR" DIGEST_WAKE="$DIGEST_WAKE" DIGEST_MCP="$DIGEST_MCP" \
ruby - "$OUT/digest-pinned.yaml" <<'RUBY'
require "yaml"
docs = YAML.load_stream(File.read(ARGV[0])).compact
deployments = docs.select { |d| d.is_a?(Hash) && d["kind"] == "Deployment" }
  .to_h { |d| [d.dig("metadata", "name"), d] }
expected = {
  "stratus-control-plane" => "registry.example.com/stratus/control-plane@#{ENV.fetch('DIGEST_CP')}",
  "stratus-gateway" => "registry.example.com/stratus/gateway@#{ENV.fetch('DIGEST_GATEWAY')}",
  "stratus-operator" => "registry.example.com/stratus/operator@#{ENV.fetch('DIGEST_OPERATOR')}",
  "stratus-mcp" => "registry.example.com/stratus/mcp@#{ENV.fetch('DIGEST_MCP')}"
}
expected.each do |name, image|
  deployment = deployments.fetch(name)
  spec = deployment.dig("spec", "template", "spec") || {}
  images = ((spec["containers"] || []) + (spec["initContainers"] || [])).map { |c| c["image"] }
  raise "#{name}: expected only #{image}, got #{images.inspect}" unless images == [image] || (name == "stratus-control-plane" && images == [image, image, image])
  raise "#{name}: still references a tag" if images.any? { |i| i.include?(":0.1.0") }
end
operator_env = deployments.fetch("stratus-operator").dig("spec", "template", "spec", "containers", 0, "env") || []
wake = operator_env.find { |e| e["name"] == "STRATUS_WAKE_PROXY_IMAGE" }
wake_image = "registry.example.com/stratus/wake-proxy@#{ENV.fetch('DIGEST_WAKE')}"
raise "wake proxy image: expected #{wake_image}, got #{wake.inspect}" unless wake && wake["value"] == wake_image
puts "    digest-pinned images verified for control plane, gateway, operator, wake proxy, mcp"
RUBY
if helm template stratus "$CHART" --namespace stratus-system \
    --set secrets.dashboardPassword=ci-test --set image.digest=not-a-digest >/dev/null 2>&1; then
    echo "malformed image digest was accepted" >&2
    exit 1
fi
echo "==> rejected malformed digest"
render mcp-disabled \
    --set mcp.enabled=false
ruby - "$OUT/mcp-disabled.yaml" <<'RUBY'
require "yaml"
docs = YAML.load_stream(File.read(ARGV[0])).compact
names = docs.map { |d| [d["kind"], d.dig("metadata", "name")] }
raise "mcp disabled still rendered mcp resources: #{names.select { |n| n[1].to_s.include?("mcp") }.inspect}" if names.any? { |(_, n)| n.to_s.include?("mcp") }
cp = docs.find { |d| d.is_a?(Hash) && d["kind"] == "Deployment" && d.dig("metadata", "name") == "stratus-control-plane" }
env = cp.dig("spec", "template", "spec", "containers", 0, "env") || []
raise "mcp disabled still sets STRATUS_MCP_URL" if env.any? { |e| e["name"] == "STRATUS_MCP_URL" }
ingress = docs.find { |d| d.is_a?(Hash) && d["kind"] == "Ingress" }
paths = ingress.dig("spec", "rules", 0, "http", "paths") || []
raise "mcp disabled still routes /mcp" if paths.any? { |p| p["path"] == "/mcp" }
puts "    mcp disabled omits deployment, route, and STRATUS_MCP_URL"
RUBY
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
