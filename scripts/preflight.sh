#!/usr/bin/env bash
# Check a Kubernetes cluster and host before installing Stratus.
#
#   make preflight
#   STRATUS_PREFLIGHT_STRICT=1 make preflight   # warnings count as failures
#
# Hard failures are things the install cannot work without (no cluster, no
# kubectl/helm). Warnings are prerequisites that may be supplied separately
# (CNPG for bundled Postgres, cert-manager, a default StorageClass, an ingress
# class, a kubelet pod pids cap, free ports on the target).

set -u

failures=0
warnings=0
strict="${STRATUS_PREFLIGHT_STRICT:-0}"

ok() { printf 'ok    %s\n' "$*"; }
warn() { printf 'warn  %s\n' "$*"; warnings=$((warnings + 1)); }
bad() { printf 'FAIL  %s\n' "$*"; failures=$((failures + 1)); }

if ! command -v kubectl >/dev/null 2>&1; then
    echo "FAIL  kubectl is not installed" >&2
    exit 1
fi
if ! command -v helm >/dev/null 2>&1; then
    echo "FAIL  helm is not installed" >&2
    exit 1
fi
ok "kubectl $(kubectl version --client 2>/dev/null | head -1)"
ok "helm $(helm version --short 2>/dev/null)"

context="$(kubectl config current-context 2>/dev/null)"
if [ -z "$context" ]; then
    bad "no kube context (set KUBECONFIG or create a cluster)"
else
    ok "context $context"
fi

if ! kubectl get --raw=/readyz >/dev/null 2>&1; then
    bad "cluster API is not reachable"
else
    ok "cluster API reachable"
    nodes="$(kubectl get nodes --no-headers 2>/dev/null | wc -l | tr -d ' ')"
    if [ "${nodes:-0}" -ge 1 ]; then
        ok "$nodes node(s)"
        kubectl get nodes -o wide --no-headers 2>/dev/null | head -3 | while read -r name status roles age version _ os _; do
            printf '      %s %s %s\n' "$name" "$status" "$version"
        done
        os="$(kubectl get nodes -o jsonpath='{.items[0].status.nodeInfo.operatingSystem}' 2>/dev/null)"
        if [ "$os" = "linux" ]; then
            ok "node OS linux"
        else
            warn "node OS is ${os:-unknown}; Stratus targets Linux nodes"
        fi

        node_names="$(kubectl get nodes -o jsonpath='{range .items[*]}{.metadata.name}{"\n"}{end}' 2>/dev/null)"
        while IFS= read -r node_name; do
            [ -n "$node_name" ] || continue
            configz="$(kubectl get --raw "/api/v1/nodes/$node_name/proxy/configz" 2>/dev/null || true)"
            pids_limit="$(printf '%s' "$configz" | sed -n 's/.*"podPidsLimit":\(-\{0,1\}[0-9][0-9]*\).*/\1/p' | head -1)"
            if [ -n "$pids_limit" ] && [ "$pids_limit" -gt 0 ] 2>/dev/null; then
                ok "kubelet pod pids limit on $node_name is $pids_limit"
            elif [ -n "$pids_limit" ]; then
                warn "kubelet pod pids limit on $node_name is unlimited (podPidsLimit=$pids_limit); install with --kubelet-arg pod-max-pids=512 or set kubelet-arg in /etc/rancher/k3s/config.yaml (docs/12)"
            else
                warn "cannot read kubelet podPidsLimit on $node_name; cap tenant forks with --kubelet-arg pod-max-pids=512 (docs/12)"
            fi
        done <<EOF
$node_names
EOF
    else
        bad "no nodes registered"
    fi

    if kubectl get storageclass --no-headers 2>/dev/null | grep -q .; then
        ok "a StorageClass exists"
        default_sc="$(kubectl get storageclass -o jsonpath='{range .items[?(@.metadata.annotations.storageclass\.kubernetes\.io/is-default-class=="true")]}{.metadata.name}{end}' 2>/dev/null)"
        if [ -n "$default_sc" ]; then
            ok "default StorageClass $default_sc"
        else
            warn "no default StorageClass; set storageClass values explicitly"
        fi
    else
        warn "no StorageClass (PVCs for Postgres/Valkey/registry will stay Pending)"
    fi

    if kubectl get ingressclass --no-headers 2>/dev/null | grep -q .; then
        ok "an IngressClass exists"
    else
        warn "no IngressClass; the console ingress will not get an address"
    fi

    if kubectl get crd clusters.postgresql.cnpg.io >/dev/null 2>&1; then
        ok "CloudNativePG CRDs present"
    else
        warn "CloudNativePG not installed (needed for postgres.mode=bundled)"
    fi

    if kubectl get crd certificates.cert-manager.io >/dev/null 2>&1; then
        ok "cert-manager CRDs present"
    else
        warn "cert-manager not installed (needed for automatic console TLS)"
    fi

    if kubectl auth can-i create deployments --all-namespaces >/dev/null 2>&1; then
        ok "credentials can create deployments"
    else
        bad "credentials cannot create deployments cluster-wide"
    fi
fi

echo
if [ "$failures" -gt 0 ]; then
    echo "preflight: $failures failure(s), $warnings warning(s)"
    exit 1
fi
if [ "$strict" = "1" ] && [ "$warnings" -gt 0 ]; then
    echo "preflight: $warnings warning(s) treated as failures (strict mode)"
    exit 1
fi
echo "preflight: ready ($warnings warning(s))"
