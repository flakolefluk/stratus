# Stratus edge gateway (remote cluster)

Installs only the Stratus edge gateway, for data-plane clusters that are
separate from the control plane. The control plane keeps routing metadata; this
gateway watches `Environment`/`Reverb` CRs in its own cluster and proxies their
hosts.

```sh
helm install edge deploy/helm/gateway \
  --namespace stratus-edge --create-namespace \
  --set image.repository=ghcr.io/flakolefluk/stratus/gateway \
  --set image.tag=0.1.0 \
  --set service.type=LoadBalancer
```

Register the public URL with the cluster:

```sh
stratus cluster-add edge --api-url https://... --namespace stratus \
  --gateway-url https://edge.example.com \
  --kubeconfig ~/.kube/edge.yaml
```

Point DNS for the cluster's environment hosts at that URL. TLS can terminate
on a load balancer/ingress in front, or in the gateway itself:

```sh
--set tls.enabled=true --set tls.secretName=edge-wildcard-tls
```

The gateway does not issue certificates. When the cluster is registered with
`--gateway-url`, the control plane replicates `stratus-gateway-tls` and
`stratus-gateway-certificates` into the edge namespace and rolls the gateway.
Enable both mounts:

```sh
--set tls.enabled=true \
--set tls.secretName=stratus-gateway-tls \
--set tls.certificatesSecret=stratus-gateway-certificates
```

`maintenance:sync-certificates` re-runs the replication (for example after
renewals or if a cluster was unreachable).
