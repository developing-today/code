#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::attribute::{AdmissionRule, AppendMode, AttributeError, Audience, TenantId};

#[test]
fn tenant_id_accepts_32_lowercase_hex_and_rejects_other_forms() {
    let valid = "0123456789abcdef0123456789abcdef";
    let tid = TenantId::parse(valid).unwrap();
    assert_eq!(tid.as_str(), valid);
    assert_eq!(tid.to_string(), valid);

    for bad in [
        "",
        "0123456789abcdef0123456789abcde",
        "0123456789abcdef0123456789abcdef0",
        "0123456789ABCDEF0123456789abcdef",
        "0123456789abcdef0123456789abcdeg",
    ] {
        assert!(matches!(
            TenantId::parse(bad),
            Err(AttributeError::MalformedScope(_))
        ));
    }
}

#[test]
fn append_mode_audience_and_admission_rule_wire_codecs() {
    for mode in [AppendMode::Closed, AppendMode::Open, AppendMode::Moderated] {
        assert_eq!(AppendMode::from_wire(mode.as_wire()), Some(mode));
    }
    assert_eq!(AppendMode::from_wire("unknown"), None);
    assert!(!AppendMode::Closed.accepts_submissions());
    assert!(AppendMode::Open.accepts_submissions());
    assert!(AppendMode::Moderated.accepts_submissions());

    for aud in [Audience::Private, Audience::Members, Audience::Public] {
        assert_eq!(Audience::from_wire(aud.as_wire()), Some(aud));
    }
    assert_eq!(Audience::from_wire("friends"), None);

    for rule in [
        AdmissionRule::OwnerOnly,
        AdmissionRule::Admins,
        AdmissionRule::Members,
        AdmissionRule::AdminsAndMembers,
    ] {
        assert_eq!(AdmissionRule::from_wire(rule.as_wire()), Some(rule));
    }
    assert_eq!(AdmissionRule::from_wire("anyone"), None);
}
