//! Egress policies for pods that run tenant code.
//!
//! Build and command Jobs are created on demand, so their allow-list lives in
//! a namespace-level NetworkPolicy selected by the `stratus.dev/component`
//! label. The policy keeps DNS and ordinary egress working while excluding
//! link-local, which is where cloud metadata services answer
//! (`169.254.169.254`). NetworkPolicy egress is an allow-list, so the rule is
//! "everything except link-local", not a deny rule.
//!
//! Enforcement needs a policy-capable CNI (Calico, Cilium); kindnet ignores
//! NetworkPolicy. The objects are still applied so installs on a real CNI get
//! the protection.

use std::collections::BTreeMap;

use k8s_openapi::api::networking::v1::{
    IPBlock, NetworkPolicy, NetworkPolicyEgressRule, NetworkPolicyPeer, NetworkPolicyPort, NetworkPolicySpec,
};
use k8s_openapi::apimachinery::pkg::apis::meta::v1::{LabelSelector, ObjectMeta};
use k8s_openapi::apimachinery::pkg::util::intstr::IntOrString;
use kube::api::{Api, Patch, PatchParams};

/// Whether tenant pods get the metadata-blocking egress policy.
pub fn block_metadata() -> bool {
    std::env::var("STRATUS_BLOCK_METADATA")
        .map(|value| matches!(value.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
}

/// Name of the policy that covers one Job component (`build` or `command`).
pub fn policy_name(component: &str) -> String {
    format!("stratus-{component}-egress")
}

/// The egress allow-list for a component's pods.
pub fn policy(namespace: &str, component: &str) -> NetworkPolicy {
    NetworkPolicy {
        metadata: ObjectMeta {
            name: Some(policy_name(component)),
            namespace: Some(namespace.to_string()),
            labels: Some(BTreeMap::from([
                ("app.kubernetes.io/managed-by".to_string(), "stratus".to_string()),
                ("stratus.dev/component".to_string(), component.to_string()),
            ])),
            ..Default::default()
        },
        spec: Some(NetworkPolicySpec {
            pod_selector: LabelSelector {
                match_labels: Some(BTreeMap::from([(
                    "stratus.dev/component".to_string(),
                    component.to_string(),
                )])),
                ..Default::default()
            },
            policy_types: Some(vec!["Egress".to_string()]),
            egress: Some(vec![
                dns_rule("UDP"),
                dns_rule("TCP"),
                NetworkPolicyEgressRule {
                    to: Some(vec![NetworkPolicyPeer {
                        ip_block: Some(IPBlock {
                            cidr: "0.0.0.0/0".to_string(),
                            except: Some(vec!["169.254.0.0/16".to_string()]),
                        }),
                        ..Default::default()
                    }]),
                    ..Default::default()
                },
            ]),
            ..Default::default()
        }),
    }
}

fn dns_rule(protocol: &str) -> NetworkPolicyEgressRule {
    NetworkPolicyEgressRule {
        ports: Some(vec![NetworkPolicyPort {
            port: Some(IntOrString::Int(53)),
            protocol: Some(protocol.to_string()),
            ..Default::default()
        }]),
        to: Some(vec![NetworkPolicyPeer {
            namespace_selector: Some(LabelSelector {
                match_labels: Some(BTreeMap::from([(
                    "kubernetes.io/metadata.name".to_string(),
                    "kube-system".to_string(),
                )])),
                ..Default::default()
            }),
            ..Default::default()
        }]),
        ..Default::default()
    }
}

/// Apply or remove the component's policy to match the configuration.
///
/// Best effort: a policy that cannot be applied must not fail a build or a
/// command that would otherwise run.
pub async fn ensure(component: &str) -> Result<(), String> {
    let namespace = std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string());
    let client = kube::Client::try_default().await.map_err(|error| error.to_string())?;
    let policies: Api<NetworkPolicy> = Api::namespaced(client, &namespace);

    if block_metadata() {
        policies
            .patch(
                &policy_name(component),
                &PatchParams::apply("stratus-control-plane").force(),
                &Patch::Apply(policy(&namespace, component)),
            )
            .await
            .map_err(|error| error.to_string())?;

        return Ok(());
    }

    // Disabled: do not leave a stale allow-list behind from an earlier run.
    match policies.delete(&policy_name(component), &Default::default()).await {
        Ok(_) => Ok(()),
        Err(kube::Error::Api(error)) if error.code == 404 => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_selects_its_component_and_blocks_link_local() {
        let policy = policy("default", "build");
        let spec = policy.spec.expect("policy spec");

        assert_eq!(policy.metadata.name.as_deref(), Some("stratus-build-egress"));
        assert_eq!(spec.policy_types, Some(vec!["Egress".to_string()]));
        assert_eq!(
            spec.pod_selector.match_labels,
            Some(BTreeMap::from([(
                "stratus.dev/component".to_string(),
                "build".to_string()
            )]))
        );

        let rules = spec.egress.expect("egress rules");
        assert_eq!(rules.len(), 3, "DNS over UDP and TCP plus the general rule");

        let general = rules.last().expect("general rule");
        let block = general
            .to
            .as_ref()
            .and_then(|peers| peers.first())
            .and_then(|peer| peer.ip_block.as_ref())
            .expect("ip block");
        assert_eq!(block.cidr, "0.0.0.0/0");
        assert_eq!(block.except, Some(vec!["169.254.0.0/16".to_string()]));

        for rule in &rules[..2] {
            let port = &rule.ports.as_ref().expect("ports")[0];
            assert_eq!(port.port, Some(IntOrString::Int(53)));
            let namespace = rule
                .to
                .as_ref()
                .and_then(|peers| peers.first())
                .and_then(|peer| peer.namespace_selector.as_ref())
                .and_then(|selector| selector.match_labels.as_ref())
                .expect("dns namespace selector");
            assert_eq!(
                namespace.get("kubernetes.io/metadata.name").map(String::as_str),
                Some("kube-system")
            );
        }
    }

    #[test]
    fn command_policies_are_named_per_component() {
        assert_eq!(policy_name("command"), "stratus-command-egress");
        assert_ne!(policy_name("build"), policy_name("command"));
    }
}
