use idp_provider::digest_auth_policy::{
    AdapterCaps, Algorithm, Challenge, DigestRule, audit, parse_challenge, preferred_algorithm,
};

fn strict_caps() -> AdapterCaps {
    AdapterCaps {
        accepts_md5_silently: false,
        allows_qop_less: false,
        supports_userhash: true,
        sends_cleartext_username_despite_userhash: false,
    }
}

fn lax_caps() -> AdapterCaps {
    AdapterCaps {
        accepts_md5_silently: true,
        allows_qop_less: true,
        supports_userhash: false,
        sends_cleartext_username_despite_userhash: true,
    }
}

fn rules(findings: &[idp_provider::digest_auth_policy::DigestFinding]) -> Vec<DigestRule> {
    findings.iter().map(|f| f.rule).collect()
}

#[test]
fn parses_rfc7616_example_challenge() {
    // RFC 7616 §3.9.1 example challenge shape.
    let c = parse_challenge(
        "Digest realm=\"testrealm@host.com\", qop=\"auth,auth-int\", nonce=\"dcd98b7102dd2f0e8b11d0f600bfb0c093\", algorithm=SHA-256, userhash=true",
    )
    .expect("challenge parses");
    assert_eq!(c.realm, "testrealm@host.com");
    assert_eq!(c.algorithms, vec![Algorithm::Sha256]);
    assert!(c.userhash_offered);
    assert_eq!(preferred_algorithm(&c), Some(Algorithm::Sha256));
}

#[test]
fn conforming_adapter_is_quiet() {
    let c = parse_challenge(
        "Digest realm=\"r\", nonce=\"n\", algorithm=SHA-256, qop=\"auth\", userhash=true",
    )
    .unwrap();
    assert!(audit(&c, &strict_caps(), Algorithm::Sha256).is_empty());
}

#[test]
fn md5_selected_over_sha256_is_flagged() {
    let c = Challenge {
        realm: "r".into(),
        nonce: "n".into(),
        algorithms: vec![Algorithm::Md5, Algorithm::Sha512_256],
        qop_options: Some(vec!["auth".into()]),
        userhash_offered: false,
    };
    let findings = audit(&c, &strict_caps(), Algorithm::Md5);
    assert_eq!(rules(&findings), vec![DigestRule::StrongerAlgorithmIgnored]);
}

#[test]
fn md5_only_silent_acceptance_is_flagged() {
    let c =
        parse_challenge("Digest realm=\"r\", nonce=\"n\", algorithm=MD5, qop=\"auth\"").unwrap();
    let findings = audit(&c, &lax_caps(), Algorithm::Md5);
    assert!(rules(&findings).contains(&DigestRule::LegacyMd5AcceptedSilently));
    // A strict adapter that surfaces MD5 is not flagged for it.
    let findings = audit(&c, &strict_caps(), Algorithm::Md5);
    assert!(!rules(&findings).contains(&DigestRule::LegacyMd5AcceptedSilently));
}

#[test]
fn qop_must_offer_auth() {
    let auth_int_only =
        parse_challenge("Digest realm=\"r\", nonce=\"n\", algorithm=SHA-256, qop=\"auth-int\"")
            .unwrap();
    let findings = audit(&auth_int_only, &lax_caps(), Algorithm::Sha256);
    assert!(rules(&findings).contains(&DigestRule::QopAuthNotEnforced));
    let qop_less = parse_challenge("Digest realm=\"r\", nonce=\"n\", algorithm=SHA-256").unwrap();
    let findings = audit(&qop_less, &lax_caps(), Algorithm::Sha256);
    assert!(rules(&findings).contains(&DigestRule::QopAuthNotEnforced));
}

#[test]
fn userhash_offer_must_be_honoured() {
    let c = parse_challenge(
        "Digest realm=\"r\", nonce=\"n\", algorithm=SHA-256, qop=\"auth\", userhash=true",
    )
    .unwrap();
    let findings = audit(&c, &lax_caps(), Algorithm::Sha256);
    assert!(rules(&findings).contains(&DigestRule::UserhashUnsupported));
    assert!(rules(&findings).contains(&DigestRule::UserhashBypassed));
}

#[test]
fn algorithm_tokens_parse_with_sess_variants() {
    assert_eq!(Algorithm::parse("MD5-sess"), Some(Algorithm::Md5));
    assert_eq!(Algorithm::parse("SHA-512-256"), Some(Algorithm::Sha512_256));
    assert_eq!(Algorithm::parse("SHA-1"), None);
    assert!(Algorithm::Sha512_256 > Algorithm::Sha256);
    assert!(Algorithm::Sha256 > Algorithm::Md5);
}

#[test]
fn non_digest_or_incomplete_headers_do_not_parse() {
    assert!(parse_challenge("Basic realm=\"r\"").is_none());
    assert!(parse_challenge("Digest realm=\"r\"").is_none());
}
