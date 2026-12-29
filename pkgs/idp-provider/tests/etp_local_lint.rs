use idp_provider::etp_local_lint::{EtpRule, ServiceSpec, lint_service};

fn s(
    name: &str,
    ty: &str,
    pol: Option<&str>,
    spread: bool,
    ds: bool,
    hcnp: Option<u16>,
) -> ServiceSpec {
    ServiceSpec {
        name: name.into(),
        service_type: ty.into(),
        external_traffic_policy: pol.map(Into::into),
        has_topology_spread: spread,
        backed_by_daemonset: ds,
        health_check_node_port: hcnp,
    }
}

#[test]
fn compliant_local_service_passes() {
    assert!(
        lint_service(&s(
            "web",
            "LoadBalancer",
            Some("Local"),
            true,
            false,
            Some(32080)
        ))
        .is_empty()
    );
    assert!(
        lint_service(&s(
            "web",
            "LoadBalancer",
            Some("Local"),
            false,
            true,
            Some(32080)
        ))
        .is_empty()
    );
}

#[test]
fn cluster_policy_is_unrestricted() {
    assert!(
        lint_service(&s(
            "web",
            "LoadBalancer",
            Some("Cluster"),
            false,
            false,
            None
        ))
        .is_empty()
    );
}

#[test]
fn non_loadbalancer_is_ignored() {
    assert!(lint_service(&s("web", "ClusterIP", None, false, false, None)).is_empty());
}

#[test]
fn local_without_spread_or_daemonset_is_flagged() {
    let f = lint_service(&s(
        "web",
        "LoadBalancer",
        Some("Local"),
        false,
        false,
        Some(32080),
    ));
    assert!(
        f.iter()
            .any(|x| x.rule == EtpRule::LocalWithoutSpreadOrDaemonSet)
    );
}

#[test]
fn local_without_health_check_port_is_flagged() {
    let f = lint_service(&s("web", "LoadBalancer", Some("Local"), true, false, None));
    assert!(
        f.iter()
            .any(|x| x.rule == EtpRule::LocalMissingHealthCheckNodePort)
    );
}

#[test]
fn unset_policy_on_loadbalancer_is_flagged() {
    let f = lint_service(&s("web", "LoadBalancer", None, false, false, None));
    assert!(f.iter().any(|x| x.rule == EtpRule::PolicyNotExplicit));
}
