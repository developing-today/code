use idp_provider::est_client_policy::{
    EstClientConfig, EstRule, ID_KP_CMC_RA_OID, ID_KP_SERVER_AUTH_OID, RedirectPolicy,
    audit_config, check_ra_certificate, response_terminates,
};

fn conforming() -> EstClientConfig {
    EstClientConfig {
        redirect_policy: RedirectPolicy::Terminate,
        pinned_trust_anchor: Some("a".repeat(64)),
        trusts_default_os_roots: false,
        enforces_cmc_ra_eku: true,
    }
}

fn rules(findings: &[idp_provider::est_client_policy::EstFinding]) -> Vec<EstRule> {
    findings.iter().map(|f| f.rule).collect()
}

#[test]
fn conforming_config_is_quiet() {
    assert!(audit_config(&conforming()).is_empty());
}

#[test]
fn redirect_following_is_flagged() {
    // RFC 7030 §3.2.1: 3xx responses terminate, never follow.
    let mut cfg = conforming();
    cfg.redirect_policy = RedirectPolicy::Follow(5);
    assert_eq!(rules(&audit_config(&cfg)), vec![EstRule::RedirectFollowed]);
    assert!(response_terminates(301));
    assert!(response_terminates(302));
    assert!(response_terminates(307));
    assert!(!response_terminates(200));
    assert!(response_terminates(404));
}

#[test]
fn unpinned_anchor_is_flagged() {
    let mut cfg = conforming();
    cfg.pinned_trust_anchor = None;
    assert!(rules(&audit_config(&cfg)).contains(&EstRule::TrustAnchorNotPinned));
    // A malformed pin is as good as no pin.
    cfg.pinned_trust_anchor = Some("deadbeef".into());
    assert!(rules(&audit_config(&cfg)).contains(&EstRule::TrustAnchorNotPinned));
}

#[test]
fn default_os_roots_must_be_disabled() {
    let mut cfg = conforming();
    cfg.trusts_default_os_roots = true;
    assert!(rules(&audit_config(&cfg)).contains(&EstRule::DefaultRootsTrusted));
}

#[test]
fn cmcra_eku_must_be_enforced_and_present() {
    let mut cfg = conforming();
    cfg.enforces_cmc_ra_eku = false;
    assert!(rules(&audit_config(&cfg)).contains(&EstRule::CmcRaEkuNotEnforced));
    // RA cert with the cmcRA EKU passes; serverAuth-only fails.
    assert!(check_ra_certificate(&[ID_KP_CMC_RA_OID, ID_KP_SERVER_AUTH_OID]).is_none());
    let finding = check_ra_certificate(&[ID_KP_SERVER_AUTH_OID]).expect("finding");
    assert_eq!(finding.rule, EstRule::CmcRaEkuMissing);
    assert!(check_ra_certificate(&[]).is_some());
}
