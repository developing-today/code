//! Defensive offline-replay verification tests for `id_caps::cap_state`.
//!
//! Covers canonical byte-equal JSON determinism across map insertion orders,
//! strict `from_json` rejection of wrong `kind`, unsupported `version`,
//! unknown fields (`deny_unknown_fields`), blank identifiers, and inconsistent
//! granted optional clauses, plus `first_reason` depth-first shortfall walking.
//!
//! Refs #21539.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_caps::cap_expr::{ParamVal, ShortfallNode, ShortfallReason};
use id_caps::cap_state::{
    CAP_STATE_KIND, CAP_STATE_PARTICIPANT, CAP_STATE_VERSION, CapStateError, CapStateEvent,
    CapStateOptional, first_reason,
};

fn sample_event(reverse_insert: bool) -> CapStateEvent {
    let mut granted = BTreeMap::new();
    let mut http_params = BTreeMap::new();
    http_params.insert(
        "allow".to_owned(),
        ParamVal::StrList(vec!["api.weather.gov:443".to_owned()]),
    );
    http_params.insert("max_bytes".to_owned(), ParamVal::Int(65_536));

    let mut kv_params = BTreeMap::new();
    kv_params.insert("read_only".to_owned(), ParamVal::Bool(true));

    if reverse_insert {
        granted.insert("kv.local".to_owned(), kv_params);
        granted.insert("http.fetch".to_owned(), http_params);
    } else {
        granted.insert("http.fetch".to_owned(), http_params);
        granted.insert("kv.local".to_owned(), kv_params);
    }

    let mut optional = BTreeMap::new();
    let opt_granted = CapStateOptional {
        granted: true,
        reason: None,
        degrade_note: None,
    };
    let opt_denied = CapStateOptional {
        granted: false,
        reason: Some(ShortfallReason::NotOfferedByHost),
        degrade_note: Some("falls back to uncached reads".to_owned()),
    };

    if reverse_insert {
        optional.insert("forecast-cache".to_owned(), opt_denied);
        optional.insert("alpha-opt".to_owned(), opt_granted);
    } else {
        optional.insert("alpha-opt".to_owned(), opt_granted);
        optional.insert("forecast-cache".to_owned(), opt_denied);
    }

    CapStateEvent {
        agreement_hash: "4d81a2f0".to_owned(),
        granted,
        kind: CAP_STATE_KIND.to_owned(),
        optional,
        version: CAP_STATE_VERSION,
    }
}

#[test]
fn canonical_json_is_byte_identical_across_insertion_orders_and_round_trips() {
    let a = sample_event(false);
    let b = sample_event(true);

    let json_a = a.to_json().expect("canonical serialization succeeds");
    let json_b = b.to_json().expect("canonical serialization succeeds");
    assert_eq!(json_a, json_b);

    let decoded = CapStateEvent::from_json(&json_a).expect("canonical round-trip decodes");
    assert_eq!(decoded, a);
    assert_eq!(decoded.to_json().expect("re-encode succeeds"), json_a);
}

#[test]
fn from_json_rejects_wrong_kind_and_unsupported_versions() {
    let base = sample_event(false);

    let mut wrong_kind = base.clone();
    wrong_kind.kind = "not_cap_state".to_owned();
    let json_kind = wrong_kind.to_json().expect("serialize wrong kind");
    assert!(matches!(
        CapStateEvent::from_json(&json_kind),
        Err(CapStateError::WrongKind(ref k)) if k == "not_cap_state"
    ));

    for bad_ver in [0_u32, 2, u32::MAX] {
        let mut wrong_ver = base.clone();
        wrong_ver.version = bad_ver;
        let json_ver = wrong_ver.to_json().expect("serialize wrong version");
        assert!(matches!(
            CapStateEvent::from_json(&json_ver),
            Err(CapStateError::UnsupportedVersion(v)) if v == bad_ver
        ));
    }
}

#[test]
fn from_json_rejects_unknown_fields_on_event_and_optional() {
    let unknown_top = r#"{"agreement_hash":"abcd","extra":1,"granted":{},"kind":"cap_state","optional":{},"version":1}"#;
    assert!(matches!(
        CapStateEvent::from_json(unknown_top),
        Err(CapStateError::Json(_))
    ));

    let unknown_opt = r#"{"agreement_hash":"abcd","granted":{},"kind":"cap_state","optional":{"c1":{"granted":false,"rogue":true}},"version":1}"#;
    assert!(matches!(
        CapStateEvent::from_json(unknown_opt),
        Err(CapStateError::Json(_))
    ));
}

#[test]
fn from_json_rejects_blank_identifiers_and_inconsistent_granted_optional() {
    let blank_hash =
        r#"{"agreement_hash":"   ","granted":{},"kind":"cap_state","optional":{},"version":1}"#;
    assert!(matches!(
        CapStateEvent::from_json(blank_hash),
        Err(CapStateError::Json(_))
    ));

    let blank_cap = r#"{"agreement_hash":"abcd","granted":{"  ":{}},"kind":"cap_state","optional":{},"version":1}"#;
    assert!(matches!(
        CapStateEvent::from_json(blank_cap),
        Err(CapStateError::Json(_))
    ));

    let blank_opt_id = r#"{"agreement_hash":"abcd","granted":{},"kind":"cap_state","optional":{"\t":{"granted":true}},"version":1}"#;
    assert!(matches!(
        CapStateEvent::from_json(blank_opt_id),
        Err(CapStateError::Json(_))
    ));

    let mut inconsistent_reason = sample_event(false);
    inconsistent_reason.optional.insert(
        "bad-opt".to_owned(),
        CapStateOptional {
            granted: true,
            reason: Some(ShortfallReason::DeniedByUser),
            degrade_note: None,
        },
    );
    let json_reason = inconsistent_reason.to_json().expect("serialize");
    assert!(matches!(
        CapStateEvent::from_json(&json_reason),
        Err(CapStateError::Json(_))
    ));

    let mut inconsistent_note = sample_event(false);
    inconsistent_note.optional.insert(
        "bad-note".to_owned(),
        CapStateOptional {
            granted: true,
            reason: None,
            degrade_note: Some("should not exist when granted".to_owned()),
        },
    );
    let json_note = inconsistent_note.to_json().expect("serialize");
    assert!(matches!(
        CapStateEvent::from_json(&json_note),
        Err(CapStateError::Json(_))
    ));
}

#[test]
fn accessors_and_constants_match_bootstrap_contract() {
    assert_eq!(CAP_STATE_KIND, "cap_state");
    assert_eq!(CAP_STATE_VERSION, 1);
    assert_eq!(CAP_STATE_PARTICIPANT, 0);

    let event = sample_event(false);
    assert_eq!(event.granted_count(), 2);
    assert_eq!(event.optional_count(), 2);
    assert!(event.cap_granted("http.fetch"));
    assert!(!event.cap_granted("net.raw"));
    assert!(event.optional_granted("alpha-opt"));
    assert!(!event.optional_granted("forecast-cache"));
    assert!(!event.optional_granted("missing-clause"));
    assert_eq!(
        event.optional_reason("forecast-cache"),
        Some(ShortfallReason::NotOfferedByHost)
    );
    assert_eq!(event.optional_reason("alpha-opt"), None);
    assert_eq!(
        event.optional_degrade_note("forecast-cache"),
        Some("falls back to uncached reads")
    );
    assert_eq!(
        event
            .granted_params("kv.local")
            .and_then(|m| m.get("read_only"))
            .and_then(ParamVal::as_bool),
        Some(true)
    );
}

#[test]
fn first_reason_traverses_shortfall_tree_depth_first() {
    let empty_tree = ShortfallNode::AllOfFailed {
        children: vec![
            ShortfallNode::AnyOfNoneMatched {
                attempted: Vec::new(),
            },
            ShortfallNode::PreferNoneMatched {
                attempted: Vec::new(),
            },
        ],
    };
    assert_eq!(first_reason(&empty_tree), None);

    let nested = ShortfallNode::AllOfFailed {
        children: vec![
            ShortfallNode::AnyOfNoneMatched {
                attempted: Vec::new(),
            },
            ShortfallNode::PreferNoneMatched {
                attempted: vec![
                    ShortfallNode::Atom {
                        cap: "http.fetch".to_owned(),
                        param: Some("allow".to_owned()),
                        reason: ShortfallReason::ParamNarrowingViolation,
                        detail: "host ceiling narrower".to_owned(),
                    },
                    ShortfallNode::Atom {
                        cap: "kv.local".to_owned(),
                        param: None,
                        reason: ShortfallReason::DeniedByUser,
                        detail: "second".to_owned(),
                    },
                ],
            },
        ],
    };
    assert_eq!(
        first_reason(&nested),
        Some(ShortfallReason::ParamNarrowingViolation)
    );
}
