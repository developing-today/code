//! Property-based tests for `id_caps::cap_state` (`CapStateEvent`,
//! `CapStateOptional`, `CapStateError`, and `first_reason`; Refs #21539).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_expr::{
    CapExpr, CapOfferSet, CapRequirementsDoc, EvalContext, OptionalClause, ParamVal, ShortfallNode,
    ShortfallReason, evaluate_requirements,
};
use id_caps::cap_state::{
    CAP_STATE_KIND, CAP_STATE_PARTICIPANT, CAP_STATE_VERSION, CapStateError, CapStateEvent,
    CapStateOptional, first_reason,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,14}"
}

fn arb_hex_hash() -> impl Strategy<Value = String> {
    "[0-9a-f]{8,32}"
}

fn arb_whitespace() -> impl Strategy<Value = String> {
    "[ \t\r\n]{0,6}"
}

fn arb_reason() -> impl Strategy<Value = ShortfallReason> {
    prop_oneof![
        Just(ShortfallReason::NotOfferedByHost),
        Just(ShortfallReason::DeniedByUser),
        Just(ShortfallReason::UnknownCapability),
    ]
}

fn arb_optional_entry() -> impl Strategy<Value = CapStateOptional> {
    prop_oneof![
        Just(CapStateOptional {
            granted: true,
            reason: None,
            degrade_note: None,
        }),
        (
            prop::option::of(arb_reason()),
            prop::option::of("[a-zA-Z0-9 ._-]{1,24}"),
        )
            .prop_map(|(reason, degrade_note)| CapStateOptional {
                granted: false,
                reason,
                degrade_note,
            }),
    ]
}

fn arb_granted_map() -> impl Strategy<Value = BTreeMap<String, BTreeMap<String, ParamVal>>> {
    prop::collection::btree_map(
        arb_ident(),
        prop::collection::btree_map(arb_ident(), any::<i64>().prop_map(ParamVal::Int), 0..=3),
        0..=4,
    )
}

fn arb_optional_map() -> impl Strategy<Value = BTreeMap<String, CapStateOptional>> {
    prop::collection::btree_map(arb_ident(), arb_optional_entry(), 0..=4)
}

proptest! {
    #[test]
    fn valid_cap_state_event_roundtrips_canonically_and_matches_accessors(
        agreement_hash in arb_hex_hash(),
        granted in arb_granted_map(),
        optional in arb_optional_map(),
        missing_key in "zzz-[a-z0-9]{4,8}",
    ) {
        let event = CapStateEvent {
            agreement_hash,
            granted: granted.clone(),
            kind: String::from(CAP_STATE_KIND),
            optional: optional.clone(),
            version: CAP_STATE_VERSION,
        };

        let json_res = event.to_json();
        prop_assert!(json_res.is_ok());
        if let Ok(json) = json_res {
            let parsed_res = CapStateEvent::from_json(&json);
            prop_assert_eq!(parsed_res.as_ref().ok(), Some(&event));
            if let Ok(parsed) = parsed_res {
                prop_assert_eq!(parsed.to_json().ok(), Some(json));
                prop_assert_eq!(parsed.granted_count(), granted.len());
                prop_assert_eq!(parsed.optional_count(), optional.len());
                prop_assert!(!parsed.cap_granted(&missing_key));
                prop_assert!(!parsed.optional_granted(&missing_key));
                prop_assert!(parsed.granted_params(&missing_key).is_none());
                prop_assert!(parsed.optional_reason(&missing_key).is_none());
                prop_assert!(parsed.optional_degrade_note(&missing_key).is_none());

                for (cap, params) in &granted {
                    prop_assert!(parsed.cap_granted(cap));
                    prop_assert_eq!(parsed.granted_params(cap), Some(params));
                }
                for (id, opt) in &optional {
                    prop_assert_eq!(parsed.optional_granted(id), opt.granted);
                    prop_assert_eq!(parsed.optional_reason(id), opt.reason);
                    prop_assert_eq!(
                        parsed.optional_degrade_note(id),
                        opt.degrade_note.as_deref()
                    );
                }
            }
        }
    }

    #[test]
    fn from_json_rejects_wrong_kind_and_unsupported_version(
        agreement_hash in arb_hex_hash(),
        bad_kind in arb_ident().prop_filter("not cap_state", |k| k != CAP_STATE_KIND),
        bad_version in any::<u32>().prop_filter("not version 1", |v| *v != CAP_STATE_VERSION),
    ) {
        let wrong_kind_event = CapStateEvent {
            agreement_hash: agreement_hash.clone(),
            granted: BTreeMap::new(),
            kind: bad_kind.clone(),
            optional: BTreeMap::new(),
            version: CAP_STATE_VERSION,
        };
        if let Ok(json) = wrong_kind_event.to_json() {
            prop_assert!(matches!(
                CapStateEvent::from_json(&json),
                Err(CapStateError::WrongKind(found)) if found == bad_kind
            ));
        }

        let wrong_ver_event = CapStateEvent {
            agreement_hash,
            granted: BTreeMap::new(),
            kind: String::from(CAP_STATE_KIND),
            optional: BTreeMap::new(),
            version: bad_version,
        };
        if let Ok(json) = wrong_ver_event.to_json() {
            prop_assert!(matches!(
                CapStateEvent::from_json(&json),
                Err(CapStateError::UnsupportedVersion(found)) if found == bad_version
            ));
        }
    }

    #[test]
    fn from_json_rejects_blank_identifiers_and_contradictory_granted_optional(
        agreement_hash in arb_hex_hash(),
        blank in arb_whitespace(),
        clause_id in arb_ident(),
        reason in arb_reason(),
        note in "[a-zA-Z0-9 ]{1,16}",
    ) {
        // Blank agreement_hash
        let blank_hash = CapStateEvent {
            agreement_hash: blank.clone(),
            granted: BTreeMap::new(),
            kind: String::from(CAP_STATE_KIND),
            optional: BTreeMap::new(),
            version: CAP_STATE_VERSION,
        };
        if let Ok(json) = blank_hash.to_json() {
            prop_assert!(matches!(CapStateEvent::from_json(&json), Err(CapStateError::Json(_))));
        }

        // Blank granted capability key
        let mut blank_granted = BTreeMap::new();
        blank_granted.insert(blank.clone(), BTreeMap::new());
        let bad_cap = CapStateEvent {
            agreement_hash: agreement_hash.clone(),
            granted: blank_granted,
            kind: String::from(CAP_STATE_KIND),
            optional: BTreeMap::new(),
            version: CAP_STATE_VERSION,
        };
        if let Ok(json) = bad_cap.to_json() {
            prop_assert!(matches!(CapStateEvent::from_json(&json), Err(CapStateError::Json(_))));
        }

        // Blank optional clause id
        let mut blank_opt = BTreeMap::new();
        blank_opt.insert(
            blank,
            CapStateOptional {
                granted: true,
                reason: None,
                degrade_note: None,
            },
        );
        let bad_opt_id = CapStateEvent {
            agreement_hash: agreement_hash.clone(),
            granted: BTreeMap::new(),
            kind: String::from(CAP_STATE_KIND),
            optional: blank_opt,
            version: CAP_STATE_VERSION,
        };
        if let Ok(json) = bad_opt_id.to_json() {
            prop_assert!(matches!(CapStateEvent::from_json(&json), Err(CapStateError::Json(_))));
        }

        // Contradictory granted=true with reason
        let mut contra_reason = BTreeMap::new();
        contra_reason.insert(
            clause_id.clone(),
            CapStateOptional {
                granted: true,
                reason: Some(reason),
                degrade_note: None,
            },
        );
        let bad_reason = CapStateEvent {
            agreement_hash: agreement_hash.clone(),
            granted: BTreeMap::new(),
            kind: String::from(CAP_STATE_KIND),
            optional: contra_reason,
            version: CAP_STATE_VERSION,
        };
        if let Ok(json) = bad_reason.to_json() {
            prop_assert!(matches!(CapStateEvent::from_json(&json), Err(CapStateError::Json(_))));
        }

        // Contradictory granted=true with degrade_note
        let mut contra_note = BTreeMap::new();
        contra_note.insert(
            clause_id,
            CapStateOptional {
                granted: true,
                reason: None,
                degrade_note: Some(note),
            },
        );
        let bad_note = CapStateEvent {
            agreement_hash,
            granted: BTreeMap::new(),
            kind: String::from(CAP_STATE_KIND),
            optional: contra_note,
            version: CAP_STATE_VERSION,
        };
        if let Ok(json) = bad_note.to_json() {
            prop_assert!(matches!(CapStateEvent::from_json(&json), Err(CapStateError::Json(_))));
        }
    }

    #[test]
    fn first_reason_finds_leftmost_depth_first_atom_across_empty_branches(
        empty_prefix_count in 0usize..=3usize,
        reasons in prop::collection::vec(arb_reason(), 0..=5),
    ) {
        let mut children: Vec<ShortfallNode> = (0..empty_prefix_count)
            .map(|i| {
                if i % 2 == 0 {
                    ShortfallNode::PreferNoneMatched {
                        attempted: Vec::new(),
                    }
                } else {
                    ShortfallNode::AllOfFailed {
                        children: Vec::new(),
                    }
                }
            })
            .collect();

        let leaves: Vec<ShortfallNode> = reasons
            .iter()
            .copied()
            .map(|reason| ShortfallNode::Atom {
                cap: String::from("http.fetch"),
                param: None,
                reason,
                detail: String::new(),
            })
            .collect();
        children.push(ShortfallNode::AnyOfNoneMatched { attempted: leaves });

        let tree = ShortfallNode::AllOfFailed { children };
        prop_assert_eq!(first_reason(&tree), reasons.first().copied());
    }
}

#[test]
fn outcome_bootstrap_constants_and_unknown_field_boundaries() {
    assert_eq!(CAP_STATE_KIND, "cap_state");
    assert_eq!(CAP_STATE_VERSION, 1);
    assert_eq!(CAP_STATE_PARTICIPANT, 0);

    let doc = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::atom("http.fetch"),
        optional: vec![OptionalClause {
            id: String::from("local-cache"),
            expr: CapExpr::atom("fs.sandbox.write"),
            degrade_note: Some(String::from("live fetches only")),
        }],
    };
    let denied = BTreeSet::new();

    // Unsatisfied outcome yields None
    let empty_host = CapOfferSet::new();
    let empty_ctx = EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: &empty_host,
        client_offers: &empty_host,
        user_denied: &denied,
        release_digest: "sha256:cap-state-props",
    };
    let unsat = evaluate_requirements(&doc, &empty_ctx);
    assert!(!unsat.is_satisfied());
    assert_eq!(CapStateEvent::from_outcome(&unsat), None);

    // Satisfied outcome yields canonical event matching agreement digest
    let partial_host = CapOfferSet::from_names(["http.fetch"]);
    let partial_ctx = EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: &partial_host,
        client_offers: &partial_host,
        user_denied: &denied,
        release_digest: "sha256:cap-state-props",
    };
    let sat = evaluate_requirements(&doc, &partial_ctx);
    let event_opt = CapStateEvent::from_outcome(&sat);
    assert!(event_opt.is_some());
    if let Some(event) = event_opt {
        assert_eq!(
            Some(event.agreement_hash.clone()),
            sat.agreement_digest_hex()
        );
        assert!(event.cap_granted("http.fetch"));
        assert!(!event.optional_granted("local-cache"));
        assert_eq!(
            event.optional_reason("local-cache"),
            Some(ShortfallReason::NotOfferedByHost)
        );
        assert_eq!(
            event.optional_degrade_note("local-cache"),
            Some("live fetches only")
        );
    }

    // Unknown fields rejected on root and optional clauses
    let extra_root = r#"{"agreement_hash":"deadbeef","extra":1,"granted":{},"kind":"cap_state","optional":{},"version":1}"#;
    assert!(matches!(
        CapStateEvent::from_json(extra_root),
        Err(CapStateError::Json(_))
    ));
    let extra_opt = r#"{"agreement_hash":"deadbeef","granted":{},"kind":"cap_state","optional":{"c":{"granted":true,"x":2}},"version":1}"#;
    assert!(matches!(
        CapStateEvent::from_json(extra_opt),
        Err(CapStateError::Json(_))
    ));
}
