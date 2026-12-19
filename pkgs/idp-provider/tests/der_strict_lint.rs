use idp_provider::der_strict_lint::{DecoderSnapshot, DerChecks, DerRule, lint};

fn dec(path: &str, boundary: bool, ber: bool, checks: DerChecks, raw: bool) -> DecoderSnapshot {
    DecoderSnapshot {
        path: path.into(),
        verification_boundary: boundary,
        permissive_ber: ber,
        checks,
        raw_received_bytes: raw,
    }
}

fn rules(fs: &[idp_provider::der_strict_lint::DerFinding]) -> Vec<DerRule> {
    fs.iter().map(|f| f.rule).collect()
}

#[test]
fn permissive_ber_at_x509_boundary_fires() {
    let ds = vec![dec("src/verify.rs", true, true, DerChecks::strict(), true)];
    assert_eq!(rules(&lint(&ds)), vec![DerRule::PermissiveBerAtBoundary]);
}

#[test]
fn strict_der_at_boundary_is_quiet() {
    let ds = vec![dec("src/verify.rs", true, false, DerChecks::strict(), true)];
    assert!(lint(&ds).is_empty());
}

#[test]
fn permissive_ber_off_boundary_is_quiet() {
    let ds = vec![dec(
        "src/config.rs",
        false,
        true,
        DerChecks::default(),
        true,
    )];
    assert!(lint(&ds).is_empty());
}

#[test]
fn permissive_ber_on_trusted_local_bytes_is_quiet_for_ber_rule() {
    let ds = vec![dec("src/verify.rs", true, true, DerChecks::strict(), false)];
    assert!(lint(&ds).is_empty());
}

#[test]
fn missing_checks_fire_once_with_names() {
    let mut c = DerChecks::strict();
    c.minimal_integer = false;
    c.reject_trailing_bytes = false;
    let ds = vec![dec("src/ocsp.rs", true, false, c, true)];
    let fs = lint(&ds);
    assert_eq!(rules(&fs), vec![DerRule::MissingStrictDerCheck]);
    assert!(fs[0].detail.contains("minimal_integer"));
    assert!(fs[0].detail.contains("reject_trailing_bytes"));
}

#[test]
fn ber_and_missing_checks_both_fire_in_order() {
    let ds = vec![dec("src/crl.rs", true, true, DerChecks::default(), true)];
    assert_eq!(
        rules(&lint(&ds)),
        vec![
            DerRule::PermissiveBerAtBoundary,
            DerRule::MissingStrictDerCheck
        ]
    );
}

#[test]
fn checks_helpers_agree() {
    assert!(DerChecks::strict().complete());
    assert!(!DerChecks::default().complete());
    assert_eq!(DerChecks::default().missing().len(), 5);
}
