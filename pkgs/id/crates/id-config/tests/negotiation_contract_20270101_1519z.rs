//! Integration contract tests for `id_config::negotiation` (Refs #4403).
//!
//! Locks the transcript domain prefix, strict fail-closed `ProtocolVersion`
//! parsing/canonicalization/ordering/serde, and `CapabilityClass` predicates
//! without modifying any production code.

use id_config::negotiation::{CapabilityClass, ProtocolVersion, TRANSCRIPT_DOMAIN};

#[test]
fn transcript_domain_matches_v1_prefix() {
    assert_eq!(TRANSCRIPT_DOMAIN, "id-config/negotiation-transcript/v1");
}

#[test]
fn protocol_version_parses_canonicalizes_and_orders_numerically() {
    let v2_short = ProtocolVersion::parse("id/2");
    let v2_zero = ProtocolVersion::parse("id/2.0");
    let v2_nine = ProtocolVersion::parse("id/2.9");
    let v2_ten = ProtocolVersion::parse("id/2.10");

    assert!(v2_short.is_ok());
    assert!(v2_zero.is_ok());
    assert!(v2_nine.is_ok());
    assert!(v2_ten.is_ok());

    if let (Ok(short), Ok(zero), Ok(nine), Ok(ten)) = (v2_short, v2_zero, v2_nine, v2_ten) {
        assert_eq!(short, zero);
        assert_eq!(short.family(), "id");
        assert_eq!(short.major(), 2);
        assert_eq!(short.minor(), 0);
        assert_eq!(short.canonical(), "id/2.0");
        assert_eq!(format!("{short}"), "id/2.0");
        assert!(nine < ten);

        let encoded = serde_json::to_string(&short);
        assert_eq!(encoded.ok().as_deref(), Some("\"id/2.0\""));
        let decoded: Result<ProtocolVersion, _> = serde_json::from_str("\"id/2\"");
        assert_eq!(decoded.ok(), Some(zero));
    }
}

#[test]
fn protocol_version_rejects_malformed_inputs() {
    for bad in [
        "",
        "id",
        "/1.0",
        "id/",
        "id/1.2.3",
        "id/1/2",
        "id/a.0",
        "id/1.b",
        " id/1.0",
        "id/1.0 ",
        "id /1.0",
        "id/-1.0",
    ] {
        assert!(
            ProtocolVersion::parse(bad).is_err(),
            "expected malformed error for {bad:?}"
        );
    }
}

#[test]
fn capability_class_labels_predicates_and_serde_agree() {
    assert_eq!(CapabilityClass::Required.as_str(), "required");
    assert!(CapabilityClass::Required.is_required());
    assert!(!CapabilityClass::Required.is_optional());

    assert_eq!(CapabilityClass::Optional.as_str(), "optional");
    assert!(!CapabilityClass::Optional.is_required());
    assert!(CapabilityClass::Optional.is_optional());

    assert_eq!(
        serde_json::to_string(&CapabilityClass::Required).ok().as_deref(),
        Some("\"required\"")
    );
    assert_eq!(
        serde_json::to_string(&CapabilityClass::Optional).ok().as_deref(),
        Some("\"optional\"")
    );
    assert_eq!(
        serde_json::from_str::<CapabilityClass>("\"required\"").ok(),
        Some(CapabilityClass::Required)
    );
    assert_eq!(
        serde_json::from_str::<CapabilityClass>("\"optional\"").ok(),
        Some(CapabilityClass::Optional)
    );
    assert!(serde_json::from_str::<CapabilityClass>("\"mandatory\"").is_err());
}
