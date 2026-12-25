//! Integration tests for `negotiation_audit` (issue #25425).
//!
//! Oracle: RFC 9110 §12.5.5/§13.4 (a negotiated response must name
//! the selecting header in `Vary`) and §8.8.3 (a strong ETag
//! identifies one exact representation, so codings never share one).

use idp_provider::negotiation_audit::{
    HandlerProfile, NegotiatedDimension, NegotiationRule, audit_handler, audit_handlers,
};

fn handler() -> HandlerProfile {
    HandlerProfile {
        name: "report".to_string(),
        negotiates: vec![
            NegotiatedDimension::Accept,
            NegotiatedDimension::AcceptEncoding,
        ],
        vary: Some("Accept, Accept-Encoding".to_string()),
        etags_by_coding: vec![
            ("identity".to_string(), "\"v1\"".to_string()),
            ("gzip".to_string(), "\"v1-gz\"".to_string()),
        ],
    }
}

#[test]
fn fully_varied_handler_with_distinct_strong_etags_passes() {
    assert!(audit_handler(&handler()).is_empty());
    assert!(audit_handlers(&[handler()]).is_empty());
}

#[test]
fn missing_vary_dimension_is_flagged() {
    let mut h = handler();
    h.vary = Some("Accept".to_string());
    let found = audit_handler(&h);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].rule, NegotiationRule::MissingVaryDimension);
    assert!(found[0].detail.contains("Accept-Encoding"));
    let mut h = handler();
    h.vary = None;
    assert_eq!(audit_handler(&h).len(), 2);
}

#[test]
fn shared_strong_etag_across_codings_is_flagged_weak_is_exempt() {
    let mut h = handler();
    h.etags_by_coding = vec![
        ("identity".to_string(), "\"v1\"".to_string()),
        ("gzip".to_string(), "\"v1\"".to_string()),
    ];
    let found = audit_handler(&h);
    assert_eq!(found.len(), 1);
    assert_eq!(
        found[0].rule,
        NegotiationRule::SharedStrongEtagAcrossCodings
    );
    let mut h = handler();
    h.etags_by_coding = vec![
        ("identity".to_string(), "W/\"v1\"".to_string()),
        ("gzip".to_string(), "W/\"v1\"".to_string()),
    ];
    assert!(audit_handler(&h).is_empty());
}

#[test]
fn vary_star_is_reported() {
    let mut h = handler();
    h.vary = Some("*".to_string());
    let found = audit_handler(&h);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].rule, NegotiationRule::VaryStar);
}
