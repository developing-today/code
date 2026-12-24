//! LoadBalancer `externalTrafficPolicy: Local` policy lint (issue #25450).
//!
//! Oracles: with `externalTrafficPolicy: Local`, kube-proxy only
//! forwards to pods on the node that received the traffic, so a
//! Service whose backends land unevenly across nodes overloads
//! the nodes that happen to hold pods. The two standard
//! mitigations are `topologySpreadConstraints` on the workload
//! (spread pods evenly per node) or a DaemonSet backend (a pod
//! on every node by construction). A Local Service also only
//! advertises nodes that actually have a ready backend through
//! its health check, which requires an explicit
//! `healthCheckNodePort`; without one the health-check port is
//! allocated opaquely and load-balancer health checks cannot be
//! pinned to it in firewall / target-group configuration.

/// One Service, reduced to the policy fields.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ServiceSpec {
    pub name: String,
    /// e.g. `LoadBalancer`, `ClusterIP`, `NodePort`.
    pub service_type: String,
    /// `Local` / `Cluster`; `None` means the `Cluster` default.
    pub external_traffic_policy: Option<String>,
    /// The backing workload carries `topologySpreadConstraints`.
    pub has_topology_spread: bool,
    /// The backend is a DaemonSet (one pod per node).
    pub backed_by_daemonset: bool,
    /// Explicit `healthCheckNodePort`, when configured.
    pub health_check_node_port: Option<u16>,
}

/// The policy rules, one per acceptance criterion.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EtpRule {
    /// Policy is unset on a LoadBalancer; reviewers cannot tell
    /// Local was a deliberate choice.
    PolicyNotExplicit,
    /// Local policy with neither topology spread nor a DaemonSet
    /// backend: per-node load can imbalance arbitrarily.
    LocalWithoutSpreadOrDaemonSet,
    /// Local policy without an explicit healthCheckNodePort.
    LocalMissingHealthCheckNodePort,
}

/// One policy violation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EtpFinding {
    pub rule: EtpRule,
    pub detail: String,
}

/// Lint one Service.
#[must_use]
pub fn lint_service(s: &ServiceSpec) -> Vec<EtpFinding> {
    let mut out = Vec::new();
    if s.service_type != "LoadBalancer" {
        return out;
    }
    match s.external_traffic_policy.as_deref() {
        None => out.push(EtpFinding {
            rule: EtpRule::PolicyNotExplicit,
            detail: format!(
                "{}: externalTrafficPolicy is unset on a LoadBalancer Service; set Cluster or Local explicitly",
                s.name
            ),
        }),
        Some("Local") => {
            if !s.has_topology_spread && !s.backed_by_daemonset {
                out.push(EtpFinding {
                    rule: EtpRule::LocalWithoutSpreadOrDaemonSet,
                    detail: format!(
                        "{}: externalTrafficPolicy: Local with neither topologySpreadConstraints nor a DaemonSet backend imbalances per-node load",
                        s.name
                    ),
                });
            }
            if s.health_check_node_port.is_none() {
                out.push(EtpFinding {
                    rule: EtpRule::LocalMissingHealthCheckNodePort,
                    detail: format!(
                        "{}: externalTrafficPolicy: Local requires an explicit healthCheckNodePort",
                        s.name
                    ),
                });
            }
        }
        _ => {}
    }
    out
}

/// Lint a whole manifest set.
#[must_use]
pub fn lint_services(ss: &[ServiceSpec]) -> Vec<EtpFinding> {
    ss.iter().flat_map(lint_service).collect()
}
