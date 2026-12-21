use idp_provider::ffdhe_lint::{FfdheRule, ListenerGroups, audit_listener, audit_listeners};

fn listener(name: &str, groups: &[&str], custom: Option<u32>) -> ListenerGroups {
    ListenerGroups {
        name: name.into(),
        groups: groups.iter().map(|s| s.to_string()).collect(),
        custom_dh_bits: custom,
    }
}

#[test]
fn rfc7919_ffdhe2048_to_8192_with_ecdhe_first_is_compliant() {
    let l = listener(
        "api",
        &["x25519", "secp256r1", "ffdhe2048", "ffdhe8192"],
        None,
    );
    assert!(audit_listener(&l).is_empty());
}

#[test]
fn custom_dh_parameters_are_forbidden() {
    let l = listener("legacy", &["x25519"], Some(2048));
    let f = audit_listener(&l);
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].rule, FfdheRule::CustomDhParameters);
}

#[test]
fn sub_2048_custom_dh_is_below_the_floor() {
    let l = listener("weak", &["x25519"], Some(1024));
    let f = audit_listener(&l);
    assert!(f.iter().any(|x| x.rule == FfdheRule::SubFloorDhParameters));
}

#[test]
fn non_rfc7919_ffdhe_group_is_rejected() {
    let l = listener("odd", &["x25519", "ffdhe1024"], None);
    let f = audit_listener(&l);
    assert!(f.iter().any(|x| x.rule == FfdheRule::NonRfc7919FfdheGroup));
}

#[test]
fn ffdhe_before_ecdhe_defeats_preference() {
    let l = listener("reversed", &["ffdhe3072", "x25519"], None);
    let f = audit_listener(&l);
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].rule, FfdheRule::FfdhePreferredOverEcdhe);
}

#[test]
fn estate_audit_aggregates_findings() {
    let estate = vec![
        listener("ok", &["x25519"], None),
        listener("bad", &["ffdhe2048"], None),
    ];
    assert_eq!(audit_listeners(&estate).len(), 1);
}
