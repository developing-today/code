use idp_provider::tls_legacy_renegotiation_lint::{
    RenegotiationRule, TlsProfile, TlsVersion, lint,
};

fn profile(
    name: &str,
    min: TlsVersion,
    max: TlsVersion,
    options: &[&str],
    enforced: bool,
) -> TlsProfile {
    TlsProfile {
        name: name.into(),
        min_version: min,
        max_version: max,
        options: options.iter().map(|s| s.to_string()).collect(),
        renegotiation_info_enforced: enforced,
    }
}

fn rules(
    fs: &[idp_provider::tls_legacy_renegotiation_lint::RenegotiationFinding],
) -> Vec<RenegotiationRule> {
    fs.iter().map(|f| f.rule).collect()
}

#[test]
fn tls13_only_profile_is_quiet() {
    let ps = vec![profile(
        "api",
        TlsVersion::Tls13,
        TlsVersion::Tls13,
        &[],
        false,
    )];
    assert!(lint(&ps).is_empty());
}

#[test]
fn unsafe_openssl_option_fires() {
    let ps = vec![profile(
        "api",
        TlsVersion::Tls13,
        TlsVersion::Tls13,
        &["SSL_OP_ALLOW_UNSAFE_LEGACY_RENEGOTIATION"],
        true,
    )];
    assert_eq!(
        rules(&lint(&ps)),
        vec![RenegotiationRule::UnsafeLegacyRenegotiationAllowed]
    );
}

#[test]
fn equivalent_option_spellings_fire_case_insensitively() {
    let ps = vec![profile(
        "proxy",
        TlsVersion::Tls13,
        TlsVersion::Tls13,
        &[
            "allow_unsafe_legacy_renegotiation",
            "SSL_OP_LEGACY_SERVER_CONNECT",
        ],
        true,
    )];
    assert_eq!(
        rules(&lint(&ps)),
        vec![
            RenegotiationRule::UnsafeLegacyRenegotiationAllowed,
            RenegotiationRule::UnsafeLegacyRenegotiationAllowed
        ]
    );
}

#[test]
fn tls12_without_renegotiation_info_enforcement_fires() {
    let ps = vec![profile(
        "legacy",
        TlsVersion::Tls12,
        TlsVersion::Tls12,
        &[],
        false,
    )];
    let rs = rules(&lint(&ps));
    assert!(rs.contains(&RenegotiationRule::RenegotiationInfoNotEnforced));
}

#[test]
fn tls12_with_enforcement_only_gets_the_advisory() {
    let ps = vec![profile(
        "legacy",
        TlsVersion::Tls12,
        TlsVersion::Tls13,
        &[],
        true,
    )];
    assert_eq!(
        rules(&lint(&ps)),
        vec![RenegotiationRule::Tls13OnlyRecommended]
    );
}

#[test]
fn unrelated_options_are_quiet() {
    let ps = vec![profile(
        "api",
        TlsVersion::Tls13,
        TlsVersion::Tls13,
        &["SSL_OP_NO_TICKET", "SSL_OP_SINGLE_DH_USE"],
        false,
    )];
    assert!(lint(&ps).is_empty());
}

#[test]
fn findings_follow_profile_order() {
    let ps = vec![
        profile("a", TlsVersion::Tls12, TlsVersion::Tls12, &[], false),
        profile("b", TlsVersion::Tls13, TlsVersion::Tls13, &[], false),
    ];
    let fs = lint(&ps);
    assert!(fs.iter().all(|f| f.subject == "a"));
    assert_eq!(fs.len(), 2);
}
