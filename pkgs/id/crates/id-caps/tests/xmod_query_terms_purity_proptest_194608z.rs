//! Cross-module property tests for `query_cap_terms` and `world_caps::purity`.
//!
//! Run telemetry:
//! - Model: Gemini (generic runtime name)
//! - Run UTC: 2026-12-25T19:46:08Z (America/Chicago: 2026-12-25T13:46:08-06:00)
//! - Seed: Gemini|2026-12-25T19:46:08Z|2026-12-25T13:46:08-06:00
//! - Slice: `query_cap_terms.rs` (#09) x `world_caps/purity.rs` (#10)

use std::collections::BTreeSet;

use id_caps::app_level::{AppLevel, InputClass};
use id_caps::query_cap::{QueryCap, ServeError};
use id_caps::query_cap_terms::{
    Narrowing, QueryCapTerms, ReadContext, ReadMode, TermsAttenuateError, TermsServeError,
    freshness_narrows, serve_terms,
};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::{
    ImpurityKind, PROVIDER_REGISTRY, PurityClass, PurityLevel, derive_purity_level,
    min_purity_level_for_known_provider,
};
use id_core::graph::query::{
    Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern, Variable,
};
use id_core::graph::read_freshness::{FreshnessContract, PolicyView};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use proptest::prelude::*;

const ALL_LEVELS: [PurityLevel; 7] = [
    PurityLevel::L1Pure,
    PurityLevel::L2ReproducibleWithDeps,
    PurityLevel::L3JournalPure,
    PurityLevel::L4GraphContained,
    PurityLevel::L5FetchImpure,
    PurityLevel::L6GathererPipeline,
    PurityLevel::UnscopedImpure,
];

fn arb_purity_level() -> impl Strategy<Value = PurityLevel> {
    prop::sample::select(ALL_LEVELS.to_vec())
}

fn arb_read_mode() -> impl Strategy<Value = ReadMode> {
    prop::sample::select(vec![ReadMode::OneShot, ReadMode::Live])
}

fn arb_freshness() -> impl Strategy<Value = FreshnessContract> {
    prop_oneof![
        Just(FreshnessContract::ServeAndName),
        (0u64..=10_000).prop_map(|max_age_ms| FreshnessContract::RequireFreshProof { max_age_ms }),
    ]
}

fn make_snapshot_and_query(graph_byte: u8) -> Option<(LogicalGraphId, Snapshot, Query)> {
    let graph = LogicalGraphId::new([graph_byte; 32]);
    let assertion = StoredAssertion {
        record: EnvelopeId::from_content_id(ContentId::new(
            HashProfile::RawBlake3_256,
            [graph_byte.wrapping_add(1); 32],
        )),
        index: 0,
        graph,
        triple: Triple::new(
            Term::typed(1, vec![10]),
            Term::typed(2, vec![20]),
            Term::typed(3, vec![30]),
        ),
        source_record: None,
    };
    let snapshot = Snapshot::new(vec![assertion]);
    let var = Variable::new("s").ok()?;
    let query = Query {
        patterns: vec![TriplePattern {
            graph: Some(graph),
            subject: Some(TermPattern::Var(var.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![var],
        limit: None,
        cursor: None,
    };
    Some((graph, snapshot, query))
}

proptest! {
    #[test]
    fn purity_level_lattice_laws_and_wire_roundtrip(
        a in arb_purity_level(),
        b in arb_purity_level(),
        c in arb_purity_level(),
    ) {
        prop_assert_eq!(a.join(b), b.join(a));
        prop_assert_eq!(a.join(b).join(c), a.join(b.join(c)));
        prop_assert_eq!(a.join(a), a);
        prop_assert_eq!(a.join(PurityLevel::L1Pure), a);
        prop_assert_eq!(a.join(PurityLevel::UnscopedImpure), PurityLevel::UnscopedImpure);

        prop_assert_eq!(PurityLevel::from_wire_name(a.wire_name()), Some(a));
        prop_assert_eq!(a.is_certified(), a != PurityLevel::UnscopedImpure);
        prop_assert_eq!(a.ordinal() <= b.ordinal(), a <= b);
        prop_assert_eq!(a.to_legacy_class().is_pure(), a == PurityLevel::L1Pure);
    }

    #[test]
    fn query_cap_terms_attenuation_only_narrows(
        parent_expiry in 100u64..=10_000,
        child_expiry in 100u64..=10_000,
        parent_fresh in arb_freshness(),
        child_fresh in arb_freshness(),
        parent_mode in arb_read_mode(),
        child_mode in arb_read_mode(),
    ) {
        prop_assert!(freshness_narrows(parent_fresh, parent_fresh));
        prop_assert!(parent_mode.covers(parent_mode));

        if let Some((graph, snapshot, query)) = make_snapshot_and_query(7) {
            let cap = QueryCap::issue_for_snapshot(graph, &query, &snapshot, parent_expiry);
            let terms = QueryCapTerms::new(cap, "notes", parent_fresh, parent_mode);
            let res = terms.attenuate(Narrowing {
                expires_at: Some(child_expiry),
                freshness: Some(child_fresh),
                mode: Some(child_mode),
            });

            if child_expiry > parent_expiry {
                prop_assert!(matches!(res, Err(TermsAttenuateError::Expiry(_))));
            } else if !freshness_narrows(child_fresh, parent_fresh) {
                prop_assert!(matches!(res, Err(TermsAttenuateError::LooserFreshness { .. })), "expected LooserFreshness");
            } else if !parent_mode.covers(child_mode) {
                prop_assert_eq!(res, Err(TermsAttenuateError::WiderMode));
            } else {
                prop_assert!(res.is_ok());
                if let Ok(attenuated) = res {
                    prop_assert_eq!(attenuated.cap.expires_at, child_expiry);
                    prop_assert_eq!(attenuated.freshness, child_fresh);
                    prop_assert_eq!(attenuated.mode, child_mode);
                    prop_assert_eq!(attenuated.namespace, "notes");
                }
            }
        }
    }

    #[test]
    fn serve_terms_enforces_expiry_mode_namespace_and_position_continuity(
        expires_at in 100u64..=2_000,
        now_secs in 0u64..=3_000,
        grant_mode in arb_read_mode(),
        req_mode in arb_read_mode(),
        same_namespace in any::<bool>(),
        revision in 1u64..=50,
        seq in 1u64..=500,
    ) {
        if let Some((graph, snapshot, query)) = make_snapshot_and_query(9) {
            let cap = QueryCap::issue_for_snapshot(graph, &query, &snapshot, expires_at);
            let terms = QueryCapTerms::new(cap, "notes", FreshnessContract::ServeAndName, grant_mode);
            let view = PolicyView {
                namespace: if same_namespace {
                    "notes".to_owned()
                } else {
                    "other".to_owned()
                },
                policy_revision: revision,
                journal_seq: seq,
                confirmed_at_ms: Some(1_000),
            };
            let ctx = ReadContext {
                view: &view,
                presented: None,
                requested: req_mode,
                now_secs,
                now_ms: 2_000,
            };
            let res = serve_terms(&terms, &query, &snapshot, &Profile::INITIAL, ctx);

            if now_secs >= expires_at {
                prop_assert_eq!(res.err(), Some(TermsServeError::Cap(ServeError::Expired)));
            } else if !grant_mode.covers(req_mode) {
                prop_assert_eq!(res.err(), Some(TermsServeError::LiveNotGranted));
            } else if !same_namespace {
                prop_assert!(matches!(res, Err(TermsServeError::ViewNamespace { .. })), "expected ViewNamespace");
            } else {
                prop_assert!(res.is_ok());
                if let Ok(served) = res {
                    let follow_ctx = ReadContext {
                        view: &view,
                        presented: Some(&served.position),
                        requested: req_mode,
                        now_secs,
                        now_ms: 2_500,
                    };
                    let follow = serve_terms(&terms, &query, &snapshot, &Profile::INITIAL, follow_ctx);
                    prop_assert!(follow.is_ok());
                }
            }
        }
    }

    #[test]
    fn uncertified_used_caps_and_app_level_fail_closed_to_unscoped_impure(
        outward in any::<bool>(),
        include_journal in any::<bool>(),
    ) {
        let mut used = BTreeSet::new();
        used.insert("Key".to_owned());
        let mut entry_points = BTreeSet::new();
        entry_points.insert("main".to_owned());

        if let Ok(uncertified) = UsedCaps::new(used, false, entry_points, false, BTreeSet::new()) {
            prop_assert_eq!(
                derive_purity_level(&uncertified, &PROVIDER_REGISTRY),
                PurityLevel::UnscopedImpure
            );
        }

        let mut classes = BTreeSet::new();
        if include_journal {
            classes.insert(InputClass::Journal);
        }
        let uncertified_app = AppLevel {
            classes,
            outward,
            certified: false,
        };
        prop_assert_eq!(
            PurityLevel::from_app_level(&uncertified_app),
            PurityLevel::UnscopedImpure
        );

        prop_assert_eq!(
            min_purity_level_for_known_provider("unregistered.provider.xyz"),
            PurityLevel::UnscopedImpure
        );
        prop_assert_eq!(
            PROVIDER_REGISTRY.purity_for_name("unregistered.provider.xyz"),
            PurityClass::Impure(ImpurityKind::Unknown)
        );
    }
}
