//! JWE header policy tests (issue #25031).
//! Oracle: RFC 7516 + RFC 8725 — `alg`/`enc` are accepted
//! only from explicit allowlists, `RSA1_5` is prohibited key
//! transport, security-critical parameters in an unprotected
//! header are attacker-controlled, and `zip` decompression
//! is disabled rather than capped.

use idp_provider::jwe_policy::{Finding, Problem, evaluate};
use serde_json::json;

fn compliant() -> serde_json::Value {
    json!({
        "protected": {"alg": "RSA-OAEP-256", "enc": "A256GCM"},
        "header": {"kid": "key-1"},
    })
}

#[test]
fn compliant_jwe_passes() {
    assert_eq!(evaluate(&compliant()), Vec::<Finding>::new());
}

#[test]
fn every_allowlisted_pair_passes() {
    for alg in ["RSA-OAEP", "ECDH-ES+A128KW", "A256KW"] {
        for enc in ["A128CBC-HS256", "A128GCM"] {
            let jwe = json!({"protected": {"alg": alg, "enc": enc}});
            assert_eq!(
                evaluate(&jwe),
                Vec::<Finding>::new(),
                "allowlisted {alg}/{enc} must pass",
            );
        }
    }
}

#[test]
fn rsa15_is_deprecated_not_unknown() {
    let jwe = json!({"protected": {"alg": "RSA1_5", "enc": "A128CBC-HS256"}});
    assert_eq!(
        evaluate(&jwe),
        vec![Finding {
            recipient: None,
            problems: vec![Problem::DeprecatedAlg("RSA1_5".to_string())],
        }],
    );
}

#[test]
fn unknown_alg_and_enc_are_reported() {
    let jwe = json!({"protected": {"alg": "PBES2-HS256+A128KW", "enc": "A128CBC-HS999"}});
    assert_eq!(
        evaluate(&jwe),
        vec![Finding {
            recipient: None,
            problems: vec![
                Problem::UnknownAlg("PBES2-HS256+A128KW".to_string()),
                Problem::UnknownEnc("A128CBC-HS999".to_string()),
            ],
        }],
    );
}

#[test]
fn missing_alg_and_enc_are_reported() {
    let jwe = json!({"protected": {"kid": "key-1"}});
    assert_eq!(
        evaluate(&jwe),
        vec![Finding {
            recipient: None,
            problems: vec![Problem::MissingAlg, Problem::MissingEnc],
        }],
    );
}

#[test]
fn unprotected_alg_is_flagged_even_when_protected_is_compliant() {
    let mut jwe = compliant();
    jwe["unprotected"] = json!({"alg": "RSA1_5"});
    assert_eq!(
        evaluate(&jwe),
        vec![Finding {
            recipient: None,
            problems: vec![Problem::UnprotectedSecurityParameter("alg".to_string())],
        }],
    );
}

#[test]
fn zip_is_flagged_whatever_its_value() {
    let jwe = json!({"protected": {"alg": "A128KW", "enc": "A128GCM", "zip": "DEF"}});
    assert_eq!(
        evaluate(&jwe),
        vec![Finding {
            recipient: None,
            problems: vec![Problem::ZipCompressionEnabled("DEF".to_string())],
        }],
    );
}

#[test]
fn recipients_are_reported_by_index() {
    let jwe = json!({
        "protected": {"enc": "A256GCM"},
        "recipients": [
            {"header": {"alg": "RSA-OAEP"}},
            {"header": {"alg": "RSA1_5"}},
            {"header": {}},
        ],
    });
    assert_eq!(
        evaluate(&jwe),
        vec![
            // Both per-recipient headers are unprotected. The second
            // recipient must also keep its independent algorithm finding.
            Finding {
                recipient: Some(0),
                problems: vec![Problem::UnprotectedSecurityParameter("alg".to_string())],
            },
            Finding {
                recipient: Some(1),
                problems: vec![
                    Problem::UnprotectedSecurityParameter("alg".to_string()),
                    Problem::DeprecatedAlg("RSA1_5".to_string()),
                ],
            },
            Finding {
                recipient: Some(2),
                problems: vec![Problem::MissingAlg],
            },
        ],
    );
}
