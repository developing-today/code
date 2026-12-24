//! Wire-contract integration and property tests for `id_caps::cap_state`
//! (`WANTS_PROTOCOL.md` / `cap_state.rs` bootstrap event contract).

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

fn eval_doc(
    doc: &CapRequirementsDoc,
    host: &CapOfferSet,
    client: &CapOfferSet,
    denied: &BTreeSet<String>,
) -> id_caps::cap_expr::EvalOutcome {
    let ctx = EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: host,
        client_offers: client,
        user_denied: denied,
        release_digest: "sha256:wants-protocol-cap-state-contract",
    };
    evaluate_requirements(doc, &ctx)
}

fn sample_doc() -> CapRequirementsDoc {
    CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::atom("http.fetch"),
        optional: vec![OptionalClause {
            id: "cache-write".to_owned(),
            expr: CapExpr::atom("fs.sandbox.write"),
            degrade_note: Some("Runs without local cache.".to_owned()),
        }],
    }
}

fn shortfall_leaf(reason: ShortfallReason) -> ShortfallNode {
    ShortfallNode::Atom {
        cap: "test.cap".to_owned(),
        param: None,
        reason,
        detail: String::new(),
    }
}

#[test]
fn cap_state_constants_and_display_errors() {
    assert_eq!(CAP_STATE_KIND, "cap_state");
    assert_eq!(CAP_STATE_VERSION, 1);
    assert_eq!(CAP_STATE_PARTICIPANT, 0);

    let wrong = CapStateError::WrongKind("tick".to_owned());
    assert!(wrong.to_string().contains("tick"));

    let unsupported = CapStateError::UnsupportedVersion(99);
    assert!(unsupported.to_string().contains("99"));

    if let Err(err) = CapStateEvent::from_json("{") {
        let dyn_err: &dyn std::error::Error = &err;
        assert!(dyn_err.to_string().contains("malformed cap_state event"));
    } else {
        assert!(CapStateEvent::from_json("{").is_err());
    }
}

#[test]
fn from_outcome_handles_satisfied_degraded_and_unsatisfied() {
    let doc = sample_doc();
    let empty = CapOfferSet::new();
    let fetch_only = CapOfferSet::from_names(["http.fetch"]);
    let both = CapOfferSet::from_names(["http.fetch", "fs.sandbox.write"]);

    // Unsatisfied required clause produces no bootstrap event.
    let unsat = eval_doc(&doc, &empty, &empty, &BTreeSet::new());
    assert!(!unsat.is_satisfied());
    assert_eq!(CapStateEvent::from_outcome(&unsat), None);

    // Optional clause granted: reason and degrade_note are both None and omitted in JSON.
    let full = eval_doc(&doc, &both, &both, &BTreeSet::new());
    let Some(full_event) = CapStateEvent::from_outcome(&full) else {
        assert!(CapStateEvent::from_outcome(&full).is_some());
        return;
    };
    assert_eq!(full_event.kind, CAP_STATE_KIND);
    assert_eq!(full_event.version, CAP_STATE_VERSION);
    assert_eq!(
        Some(full_event.agreement_hash.clone()),
        full.agreement_digest_hex()
    );
    assert!(full_event.cap_granted("http.fetch"));
    assert!(full_event.cap_granted("fs.sandbox.write"));
    assert!(full_event.optional_granted("cache-write"));
    assert!(!full_event.optional_granted("missing-clause"));
    assert_eq!(
        full_event.optional.get("cache-write"),
        Some(&CapStateOptional {
            granted: true,
            reason: None,
            degrade_note: None,
        })
    );
    if let Ok(full_json) = full_event.to_json() {
        assert!(!full_json.contains("\"reason\""));
        assert!(!full_json.contains("\"degrade_note\""));
    } else {
        assert!(full_event.to_json().is_ok());
    }

    // Optional clause missing from host ceiling -> NotOfferedByHost + degrade_note.
    let host_missing = eval_doc(&doc, &fetch_only, &both, &BTreeSet::new());
    let Some(host_event) = CapStateEvent::from_outcome(&host_missing) else {
        assert!(CapStateEvent::from_outcome(&host_missing).is_some());
        return;
    };
    assert!(!host_event.optional_granted("cache-write"));
    assert_eq!(
        host_event.optional.get("cache-write"),
        Some(&CapStateOptional {
            granted: false,
            reason: Some(ShortfallReason::NotOfferedByHost),
            degrade_note: Some("Runs without local cache.".to_owned()),
        })
    );

    // Optional clause missing from client offers -> NotOfferedByClient.
    let client_missing = eval_doc(&doc, &both, &fetch_only, &BTreeSet::new());
    let Some(client_event) = CapStateEvent::from_outcome(&client_missing) else {
        assert!(CapStateEvent::from_outcome(&client_missing).is_some());
        return;
    };
    assert_eq!(
        client_event
            .optional
            .get("cache-write")
            .and_then(|o| o.reason),
        Some(ShortfallReason::NotOfferedByClient)
    );

    // Optional clause denied by user -> DeniedByUser.
    let denied = BTreeSet::from(["fs.sandbox.write".to_owned()]);
    let user_denied = eval_doc(&doc, &both, &both, &denied);
    let Some(denied_event) = CapStateEvent::from_outcome(&user_denied) else {
        assert!(CapStateEvent::from_outcome(&user_denied).is_some());
        return;
    };
    assert_eq!(
        denied_event
            .optional
            .get("cache-write")
            .and_then(|o| o.reason),
        Some(ShortfallReason::DeniedByUser)
    );
}

#[test]
fn canonical_json_key_ordering_and_param_val_round_trip() {
    let mut params = BTreeMap::new();
    params.insert(
        "allow".to_owned(),
        ParamVal::StrList(vec!["api.example.com:443".to_owned()]),
    );
    params.insert("max_bytes".to_owned(), ParamVal::Int(4096));
    params.insert("mode".to_owned(), ParamVal::Str("readonly".to_owned()));
    params.insert("strict".to_owned(), ParamVal::Bool(true));

    let mut granted = BTreeMap::new();
    granted.insert("http.fetch".to_owned(), params);
    granted.insert("chat.say".to_owned(), BTreeMap::new());

    let mut optional = BTreeMap::new();
    optional.insert(
        "zeta".to_owned(),
        CapStateOptional {
            granted: true,
            reason: None,
            degrade_note: None,
        },
    );
    optional.insert(
        "alpha".to_owned(),
        CapStateOptional {
            granted: false,
            reason: Some(ShortfallReason::NotOfferedByHost),
            degrade_note: Some("degraded".to_owned()),
        },
    );

    let event = CapStateEvent {
        agreement_hash: "0123456789abcdef".to_owned(),
        granted,
        kind: CAP_STATE_KIND.to_owned(),
        optional,
        version: CAP_STATE_VERSION,
    };

    let Ok(json) = event.to_json() else {
        assert!(event.to_json().is_ok());
        return;
    };

    let expected = concat!(
        r#"{"agreement_hash":"0123456789abcdef","#,
        r#""granted":{"chat.say":{},"http.fetch":{"allow":["api.example.com:443"],"max_bytes":4096,"mode":"readonly","strict":true}},"#,
        r#""kind":"cap_state","#,
        r#""optional":{"alpha":{"granted":false,"reason":"not_offered_by_host","degrade_note":"degraded"},"zeta":{"granted":true}},"#,
        r#""version":1}"#
    );
    assert_eq!(json, expected);

    let Ok(parsed) = CapStateEvent::from_json(&json) else {
        assert!(CapStateEvent::from_json(&json).is_ok());
        return;
    };
    assert_eq!(parsed, event);
}

#[test]
fn from_json_rejects_wrong_kind_wrong_version_and_malformed() {
    // Wrong kind is checked before version.
    let both_wrong =
        r#"{"agreement_hash":"","granted":{},"kind":"result","optional":{},"version":99}"#;
    assert!(matches!(
        CapStateEvent::from_json(both_wrong),
        Err(CapStateError::WrongKind(ref k)) if k == "result"
    ));

    // Version 0 and version 2 are both unsupported.
    let v0 = r#"{"agreement_hash":"","granted":{},"kind":"cap_state","optional":{},"version":0}"#;
    assert!(matches!(
        CapStateEvent::from_json(v0),
        Err(CapStateError::UnsupportedVersion(0))
    ));
    let v2 = r#"{"agreement_hash":"","granted":{},"kind":"cap_state","optional":{},"version":2}"#;
    assert!(matches!(
        CapStateEvent::from_json(v2),
        Err(CapStateError::UnsupportedVersion(2))
    ));

    // Missing required fields fails JSON decoding.
    let missing = r#"{"kind":"cap_state","version":1}"#;
    assert!(matches!(
        CapStateEvent::from_json(missing),
        Err(CapStateError::Json(_))
    ));
}

#[test]
fn first_reason_depth_first_ast_order_across_all_combinators() {
    assert_eq!(
        first_reason(&ShortfallNode::AllOfFailed { children: vec![] }),
        None
    );
    assert_eq!(
        first_reason(&ShortfallNode::AnyOfNoneMatched { attempted: vec![] }),
        None
    );
    assert_eq!(
        first_reason(&ShortfallNode::PreferNoneMatched { attempted: vec![] }),
        None
    );

    let nested = ShortfallNode::AllOfFailed {
        children: vec![
            ShortfallNode::AnyOfNoneMatched { attempted: vec![] },
            ShortfallNode::PreferNoneMatched {
                attempted: vec![
                    shortfall_leaf(ShortfallReason::ParamNarrowingViolation),
                    shortfall_leaf(ShortfallReason::IncompatibleMerge),
                ],
            },
            shortfall_leaf(ShortfallReason::UnknownCapability),
        ],
    };
    assert_eq!(
        first_reason(&nested),
        Some(ShortfallReason::ParamNarrowingViolation)
    );
}

fn arb_shortfall_reason() -> impl Strategy<Value = ShortfallReason> {
    prop_oneof![
        Just(ShortfallReason::UnknownCapability),
        Just(ShortfallReason::NotOfferedByHost),
        Just(ShortfallReason::NotOfferedByClient),
        Just(ShortfallReason::DeniedByUser),
        Just(ShortfallReason::UnknownParameter),
        Just(ShortfallReason::InvalidParameterType),
        Just(ShortfallReason::ParamNarrowingViolation),
        Just(ShortfallReason::IncompatibleMerge),
        Just(ShortfallReason::EmptyChoice),
        Just(ShortfallReason::DepthLimitExceeded),
        Just(ShortfallReason::NodeLimitExceeded),
    ]
}

fn arb_param_val() -> impl Strategy<Value = ParamVal> {
    prop_oneof![
        "[a-z0-9._:/-]{0,16}".prop_map(ParamVal::Str),
        (-10_000_i64..=10_000_i64).prop_map(ParamVal::Int),
        any::<bool>().prop_map(ParamVal::Bool),
        prop::collection::vec("[a-z0-9._:-]{1,12}", 0..4).prop_map(ParamVal::StrList),
    ]
}

fn arb_optional_entry() -> impl Strategy<Value = CapStateOptional> {
    (
        any::<bool>(),
        proptest::option::of(arb_shortfall_reason()),
        proptest::option::of("[a-zA-Z0-9 ._-]{1,24}"),
    )
        .prop_map(|(granted, reason, degrade_note)| {
            if granted {
                CapStateOptional {
                    granted: true,
                    reason: None,
                    degrade_note: None,
                }
            } else {
                CapStateOptional {
                    granted: false,
                    reason,
                    degrade_note,
                }
            }
        })
}

proptest! {
    #[test]
    fn prop_cap_state_event_json_round_trip_and_canonical_idempotence(
        agreement_hash in "[0-9a-f]{8,32}",
        granted in prop::collection::btree_map(
            "[a-z][a-z0-9_.]{1,16}",
            prop::collection::btree_map("[a-z_]{1,12}", arb_param_val(), 0..3),
            0..4
        ),
        optional in prop::collection::btree_map("[a-z0-9-]{1,16}", arb_optional_entry(), 0..4),
    ) {
        let event = CapStateEvent {
            agreement_hash,
            granted: granted.clone(),
            kind: CAP_STATE_KIND.to_owned(),
            optional: optional.clone(),
            version: CAP_STATE_VERSION,
        };

        let json1 = event.to_json();
        prop_assert!(json1.is_ok());
        if let Ok(text1) = json1 {
            let parsed = CapStateEvent::from_json(&text1);
            prop_assert!(parsed.is_ok());
            if let Ok(round_tripped) = parsed {
                prop_assert_eq!(&round_tripped, &event);
                let json2 = round_tripped.to_json();
                prop_assert!(json2.is_ok());
                if let Ok(text2) = json2 {
                    prop_assert_eq!(text2, text1);
                }
                for cap in granted.keys() {
                    prop_assert!(round_tripped.cap_granted(cap));
                }
                for (id, opt) in &optional {
                    prop_assert_eq!(round_tripped.optional_granted(id), opt.granted);
                }
            }
        }
    }

    #[test]
    fn prop_from_json_always_rejects_non_v1_versions(
        version in any::<u32>().prop_filter("non-v1", |v| *v != CAP_STATE_VERSION),
    ) {
        let text = format!(
            r#"{{"agreement_hash":"abc","granted":{{}},"kind":"cap_state","optional":{{}},"version":{version}}}"#
        );
        let res = CapStateEvent::from_json(&text);
        prop_assert!(matches!(res, Err(CapStateError::UnsupportedVersion(v)) if v == version));
    }

    #[test]
    fn prop_from_json_always_rejects_non_cap_state_kinds(
        kind in "[a-z_]{1,16}".prop_filter("not cap_state", |k| k != CAP_STATE_KIND),
    ) {
        let text = format!(
            r#"{{"agreement_hash":"abc","granted":{{}},"kind":"{kind}","optional":{{}},"version":1}}"#
        );
        let res = CapStateEvent::from_json(&text);
        prop_assert!(matches!(res, Err(CapStateError::WrongKind(ref k)) if k == &kind));
    }
}
