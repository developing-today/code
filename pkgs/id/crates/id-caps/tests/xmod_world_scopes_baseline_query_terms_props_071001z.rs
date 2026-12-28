//! Cross-module property-based tests for `world_scopes`, `cap_baseline`, and
//! `query_cap_terms` (Run 142, `071001z`; Refs #20785, #4403, #25105).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::cap_baseline::{
    BaselineHistoryKind, BaselineStore, CapBaseline, ConnectVerdict, evaluate_connect,
};
use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_DEVICE_LOCATION,
};
use id_caps::query_cap::{QueryCap, ServeError};
use id_caps::query_cap_terms::{
    Narrowing, QueryCapTerms, ReadContext, ReadMode, TermsAttenuateError, TermsServeError,
    freshness_narrows, serve_terms,
};
use id_caps::world_scopes::WorldScopes;
use id_core::graph::query::{
    Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern, Variable,
};
use id_core::graph::read_freshness::{FreshnessContract, PolicyView, PositionToken};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use proptest::prelude::*;

const SAMPLE_CLASSES: [&str; 3] = [CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_DEVICE_LOCATION];

fn arb_world_scopes() -> impl Strategy<Value = WorldScopes> {
    (0_u8..=WorldScopes::all_recognized().bits())
        .prop_filter_map("recognized WorldScopes", WorldScopes::from_bits)
}

fn arb_class_subset() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::vec(0_usize..SAMPLE_CLASSES.len(), 0..=4).prop_map(|indices| {
        indices
            .into_iter()
            .map(|idx| SAMPLE_CLASSES[idx].to_owned())
            .collect()
    })
}

fn arb_freshness_contract() -> impl Strategy<Value = FreshnessContract> {
    prop_oneof![
        Just(FreshnessContract::ServeAndName),
        (0_u64..=60_000_u64).prop_map(|max_age_ms| FreshnessContract::RequireFreshProof {
            max_age_ms,
        }),
    ]
}

fn arb_read_mode() -> impl Strategy<Value = ReadMode> {
    prop_oneof![Just(ReadMode::OneShot), Just(ReadMode::Live)]
}

fn graph_id(seed: u8) -> LogicalGraphId {
    LogicalGraphId::new([seed; 32])
}

fn sample_snapshot_and_query(seed: u8) -> (Snapshot, Query) {
    let assertion = StoredAssertion {
        record: EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [seed; 32])),
        index: 0,
        graph: graph_id(seed),
        triple: Triple::new(
            Term::typed(1, vec![10]),
            Term::typed(2, vec![20]),
            Term::typed(3, vec![30]),
        ),
        source_record: None,
    };
    let s = Variable::new("s").unwrap();
    let query = Query {
        patterns: vec![TriplePattern {
            graph: Some(graph_id(seed)),
            subject: Some(TermPattern::Var(s.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![s],
        limit: None,
        cursor: None,
    };
    (Snapshot::new(vec![assertion]), query)
}

proptest! {
    #[test]
    fn world_scopes_from_bits_names_and_serde_roundtrip(raw in any::<u8>()) {
        let valid_mask = WorldScopes::all_recognized().bits();
        let parsed = WorldScopes::from_bits(raw);
        if raw & !valid_mask == 0 {
            let scopes = parsed.unwrap();
            prop_assert_eq!(scopes.bits(), raw);
            prop_assert_eq!(scopes.is_empty(), raw == 0);
            let roundtrip_names = WorldScopes::from_names(scopes.names());
            prop_assert_eq!(roundtrip_names, Some(scopes));

            let json = serde_json::to_string(&scopes).unwrap();
            let decoded: WorldScopes = serde_json::from_str(&json).unwrap();
            prop_assert_eq!(decoded, scopes);
        } else {
            prop_assert_eq!(parsed, None);
        }
    }

    #[test]
    fn world_scopes_lattice_implication_and_attenuation(
        a in arb_world_scopes(),
        b in arb_world_scopes(),
        c in arb_world_scopes(),
    ) {
        // Lattice & difference laws.
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert_eq!(a.union(b).union(c), a.union(b.union(c)));
        prop_assert_eq!(a.intersect(b).intersect(c), a.intersect(b.intersect(c)));
        prop_assert_eq!(a.difference(a), WorldScopes::EMPTY);
        prop_assert_eq!(a.difference(b).union(a.intersect(b)), a);
        prop_assert!(a.contains(a.intersect(b)));
        prop_assert!(a.union(b).contains(a));

        // Implication: CHAT implies HISTORY, idempotent, never fabricates admin bits.
        let imp = a.implied();
        prop_assert_eq!(imp.implied(), imp);
        prop_assert_eq!(imp.contains(WorldScopes::HISTORY), a.reads_chat());
        prop_assert_eq!(imp.has_admin_authority(), a.has_admin_authority());
        prop_assert_eq!(imp.is_builder(), a.is_builder());
        prop_assert_eq!(imp.is_moderator(), a.is_moderator());

        // Attenuation: requires DELEGATE, keeps JOIN, subsets implied(a), never escalates admin.
        let att = a.attenuate(b);
        if a.contains(WorldScopes::DELEGATE)
            && b.contains(WorldScopes::JOIN)
            && a.implied().contains(b)
        {
            prop_assert_eq!(att, Some(b));
        } else {
            prop_assert_eq!(att, None);
        }
        if !a.has_admin_authority()
            && let Some(delegated) = att
        {
            prop_assert!(!delegated.has_admin_authority());
        }
    }

    #[test]
    fn world_scopes_rejects_unknown_roles_and_wire_names(
        bad in "[a-z_]{1,16}".prop_filter("not a recognized role or wire name", |s| {
            !WorldScopes::ROLES.contains(&s.as_str())
                && !WorldScopes::NAMED.iter().any(|(name, _)| *name == s.as_str())
        }),
    ) {
        prop_assert_eq!(WorldScopes::from_role(&bad), None);
        prop_assert_eq!(WorldScopes::from_names([bad.as_str()]), None);

        for &role in WorldScopes::ROLES {
            let resolved = WorldScopes::from_role(role).unwrap();
            prop_assert!(resolved.contains(WorldScopes::JOIN));
            prop_assert_eq!(resolved.is_builder(), role == "builder");
            prop_assert_eq!(resolved.is_moderator(), role == "moderator");
        }
    }

    #[test]
    fn cap_baseline_transitions_preserve_key_history_and_serde(
        world_id in "[a-z0-9-]{3,16}",
        rel1 in "[a-f0-9]{8,16}",
        rel2 in "[a-f0-9]{8,16}",
        initial in arb_class_subset(),
        next_set in arb_class_subset(),
        denied_set in arb_class_subset(),
    ) {
        let mut baseline = CapBaseline::establish(
            &world_id,
            &rel1,
            initial.clone(),
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Accept,
            "2026-12-28T07:10:01Z",
        );
        prop_assert!(baseline.key_is_current());
        prop_assert_eq!(baseline.baseline_key.len(), 64);
        prop_assert_eq!(baseline.history.len(), 1);
        prop_assert_eq!(baseline.history[0].kind, BaselineHistoryKind::Accept);

        // Narrowing changes the baseline iff next_set is covered and strictly distinct.
        let next_refs: BTreeSet<&str> = next_set.iter().map(String::as_str).collect();
        let covered = !baseline.evaluate(&next_refs).triggers();
        let distinct = next_refs != baseline.message_set();
        let before_hist = baseline.history.len();
        let narrowed = baseline.narrow(
            &rel2,
            next_set.clone(),
            CAP_CLASS_TABLE_VERSION,
            "2026-12-28T07:10:02Z",
        );
        prop_assert_eq!(narrowed, covered && distinct);
        prop_assert!(baseline.key_is_current());
        if narrowed {
            prop_assert_eq!(baseline.history.len(), before_hist + 1);
            prop_assert_eq!(baseline.history.last().unwrap().kind, BaselineHistoryKind::Narrow);
        } else {
            prop_assert_eq!(baseline.history.len(), before_hist);
        }

        // accept_minus_denied excludes every denied class and keeps key_is_current.
        let denied_refs: BTreeSet<&str> = denied_set.iter().map(String::as_str).collect();
        baseline.accept_minus_denied(
            &rel2,
            next_set.clone(),
            &denied_refs,
            CAP_CLASS_TABLE_VERSION,
            "2026-12-28T07:10:03Z",
        );
        prop_assert!(baseline.key_is_current());
        for denied in &denied_refs {
            prop_assert!(!baseline.message_set().contains(denied));
        }

        // Revoking an existing class removes it and appends a GrantPageEdit entry.
        if let Some(first_class) = baseline.message_set.first().cloned() {
            let hist_len = baseline.history.len();
            prop_assert!(baseline.revoke_class(&first_class, "2026-12-28T07:10:04Z"));
            prop_assert!(baseline.key_is_current());
            prop_assert_eq!(baseline.history.len(), hist_len + 1);
            prop_assert_eq!(
                baseline.history.last().unwrap().kind,
                BaselineHistoryKind::GrantPageEdit
            );
            // Second revoke on the same absent class is a no-op.
            prop_assert!(!baseline.revoke_class(&first_class, "2026-12-28T07:10:05Z"));
            prop_assert_eq!(baseline.history.len(), hist_len + 1);
        }

        // BaselineStore insert + serde round-trip.
        let mut store = BaselineStore::new();
        store.insert(baseline.clone());
        prop_assert_eq!(store.get(&world_id), Some(&baseline));
        let json = serde_json::to_string(&store).unwrap();
        let decoded: BaselineStore = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, store);
    }

    #[test]
    fn cap_baseline_evaluate_connect_short_circuit_and_fail_closed(
        world_id in "[a-z0-9-]{3,16}",
        rel1 in "[a-f0-9]{8,12}",
        rel2 in "[a-f0-9]{8,12}",
        classes in arb_class_subset(),
    ) {
        let refs: BTreeSet<&str> = classes.iter().map(String::as_str).collect();

        // No baseline: FirstConnect when computed, Hold(uncomputable) when None.
        let expected_vec: Vec<String> = classes.iter().cloned().collect();
        prop_assert_eq!(
            evaluate_connect(None, &rel1, Some(&refs)),
            ConnectVerdict::FirstConnect {
                message_set: expected_vec,
            }
        );
        prop_assert!(matches!(
            evaluate_connect(None, &rel1, None),
            ConnectVerdict::Hold(diff) if diff.triggers()
        ));

        // Same release + shipped table short-circuits even when message_set is None.
        let baseline = CapBaseline::establish(
            &world_id,
            &rel1,
            classes.clone(),
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Pin,
            "2026-12-28T07:10:01Z",
        );
        prop_assert_eq!(
            evaluate_connect(Some(&baseline), &rel1, None),
            ConnectVerdict::SameReleaseAndTable
        );

        // Different release with None message_set fails closed with Hold.
        let other_rel = format!("{rel2}-next");
        if other_rel != rel1 {
            prop_assert!(matches!(
                evaluate_connect(Some(&baseline), &other_rel, None),
                ConnectVerdict::Hold(diff) if diff.triggers()
            ));
            // Same class set on a different release proceeds with narrowed == false.
            prop_assert_eq!(
                evaluate_connect(Some(&baseline), &other_rel, Some(&refs)),
                ConnectVerdict::Proceed {
                    message_set: classes.iter().cloned().collect(),
                    narrowed: false,
                }
            );
        }
    }

    #[test]
    fn query_cap_terms_preorder_and_attenuation_monotonicity(
        parent_exp in 100_u64..10_000_u64,
        child_exp in 100_u64..10_000_u64,
        f1 in arb_freshness_contract(),
        f2 in arb_freshness_contract(),
        f3 in arb_freshness_contract(),
        m1 in arb_read_mode(),
        m2 in arb_read_mode(),
        m3 in arb_read_mode(),
    ) {
        // Reflexivity and transitivity of freshness_narrows & ReadMode::covers.
        prop_assert!(freshness_narrows(f1, f1));
        if freshness_narrows(f1, f2) && freshness_narrows(f2, f3) {
            prop_assert!(freshness_narrows(f1, f3));
        }
        prop_assert!(m1.covers(m1));
        if m1.covers(m2) && m2.covers(m3) {
            prop_assert!(m1.covers(m3));
        }

        let (snapshot, query) = sample_snapshot_and_query(7);
        let cap = QueryCap::issue_for_snapshot(graph_id(7), &query, &snapshot, parent_exp);
        let parent = QueryCapTerms::new(cap, "notes", f1, m1);

        let result = parent.attenuate(Narrowing {
            expires_at: Some(child_exp),
            freshness: Some(f2),
            mode: Some(m2),
        });

        if child_exp > parent_exp {
            prop_assert!(matches!(result, Err(TermsAttenuateError::Expiry(_))));
        } else if !freshness_narrows(f2, f1) {
            prop_assert_eq!(
                result,
                Err(TermsAttenuateError::LooserFreshness {
                    parent: f1,
                    requested: f2,
                })
            );
        } else if !m1.covers(m2) {
            prop_assert_eq!(result, Err(TermsAttenuateError::WiderMode));
        } else {
            let child = result.unwrap();
            prop_assert_eq!(child.namespace, "notes");
            prop_assert_eq!(child.freshness, f2);
            prop_assert_eq!(child.mode, m2);
        }
    }

    #[test]
    fn query_cap_terms_serve_terms_enforces_check_order(
        expires_at in 500_u64..2_000_u64,
        now_secs in 0_u64..2_500_u64,
        grant_mode in arb_read_mode(),
        req_mode in arb_read_mode(),
        same_ns in any::<bool>(),
    ) {
        let (snapshot, query) = sample_snapshot_and_query(11);
        let cap = QueryCap::issue_for_snapshot(graph_id(11), &query, &snapshot, expires_at);
        let terms = QueryCapTerms::new(cap, "notes", FreshnessContract::ServeAndName, grant_mode);
        let view = PolicyView {
            namespace: if same_ns {
                "notes".to_owned()
            } else {
                "other".to_owned()
            },
            policy_revision: 3,
            journal_seq: 12,
            confirmed_at_ms: Some(1_000),
        };
        let presented = PositionToken {
            namespace: view.namespace.clone(),
            policy_revision: 3,
            journal_seq: 12,
        };
        let ctx = ReadContext {
            view: &view,
            presented: Some(&presented),
            requested: req_mode,
            now_secs,
            now_ms: 1_500,
        };
        let outcome = serve_terms(&terms, &query, &snapshot, &Profile::INITIAL, ctx);

        if terms.cap.is_expired(now_secs) {
            prop_assert_eq!(outcome.unwrap_err(), TermsServeError::Cap(ServeError::Expired));
        } else if !grant_mode.covers(req_mode) {
            prop_assert_eq!(outcome.unwrap_err(), TermsServeError::LiveNotGranted);
        } else if !same_ns {
            prop_assert_eq!(
                outcome.unwrap_err(),
                TermsServeError::ViewNamespace {
                    cap: "notes".to_owned(),
                    view: "other".to_owned(),
                }
            );
        } else {
            let served = outcome.unwrap();
            prop_assert_eq!(served.position, view.position());
            prop_assert_eq!(served.complete, served.page.complete);
            prop_assert_eq!(served.page.rows.len(), 1);
        }
    }
}
