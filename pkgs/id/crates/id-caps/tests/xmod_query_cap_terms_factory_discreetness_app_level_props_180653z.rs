//! Cross-module property-based tests for `query_cap_terms`, `factory_discreetness`, and `app_level`.
//!
//! Run 83 (`180653z`) — producer-side additive proptest suite covering:
//! - `ReadMode` and `FreshnessContract` partial-order / attenuation narrowing invariants,
//!   `QueryCapTerms::attenuate` monotonicity, and `serve_terms` check precedence and
//!   monotonic `PositionToken` enforcement (`query_cap_terms`).
//! - `AppLevel` bounded join-semilattice (`union` / `integrate_levels`), host/slot
//!   certification isolation (`embed_levels`), `DeclaredLevel` TOML round-trips, and
//!   `check_declared` set-difference refusal accounting (`app_level`).
//! - Cross-module agreement between `verify_factory_discreetness`, `sense_key_projection`,
//!   `derive_level`, and `derive_used_caps` on genuine analyzer-certified and uncertified
//!   capability closures (`factory_discreetness` × `app_level` × `used_caps`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use id_caps::app_level::{
    AppLevel, CapSource, DECLARED_LEVEL_UNCOVERED, DeclaredLevel, InputClass, check_declared,
    derive_level, embed_levels, integrate_levels, source_of,
};
use id_caps::factory_discreetness::{
    DiscreetnessRefusal, SenseKeyRefusal, sense_key_projection, verify_factory_discreetness,
};
use id_caps::query_cap::{QueryCap, ServeError};
use id_caps::query_cap_terms::{
    Narrowing, QueryCapTerms, ReadContext, ReadMode, TermsAttenuateError, TermsServeError,
    freshness_narrows, serve_terms,
};
use id_caps::used_caps::{UsedCaps, derive_used_caps};
use id_caps::world_caps::{
    CLIENT_CATALOG_ENTRIES, ImpurityKind, PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY,
    PurityClass,
};
use id_core::graph::query::{
    Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern, Variable,
};
use id_core::graph::read_freshness::{
    FreshnessContract, FreshnessRefusal, PolicyView, PositionToken,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use proptest::prelude::*;

const MINIMAL_PLATFORM: &str = r#"platform ""
    requires {
        [Model : model] for program : {
            init : U64 -> model,
            update : model, U64, Str -> model,
            wants : model -> Str,
        }
    }
    exposes [Cap, Json]
    packages {}
    provides { "roc_init": init_for_host }

import Cap
import Json

init_for_host = |seed| Box.box((program.init)(seed))
"#;

const MINIMAL_JSON: &str = r#"Json := [Null, String(Str), Array(List(Json)), Object(List({ key : Str, value : Json }))].{
    encode : Json -> Str
    encode = |value| match value {
        String(text) => text
        _ => ""
    }
}
"#;

const MINIMAL_CAP: &str = r#"import Json
Cap := { next : U64 }.{
    request = |id, cap| Json.Object([{ key: "id", value: Json.String(id) }, { key: "cap", value: Json.String(cap) }])
}
"#;

const APP_HEADER: &str = "app [program] { pf: platform \"../pf/platform.roc\" }\n\nimport pf.Cap\nimport pf.Json\n\nprogram = { init, update, wants }\n\n";

fn test_graph(n: u8) -> LogicalGraphId {
    LogicalGraphId::new([n; 32])
}

fn test_snapshot() -> Snapshot {
    let assertion = |graph_id: u8, record_id: u8| StoredAssertion {
        record: EnvelopeId::from_content_id(ContentId::new(
            HashProfile::RawBlake3_256,
            [record_id; 32],
        )),
        index: 0,
        graph: test_graph(graph_id),
        triple: Triple::new(
            Term::typed(1, vec![10]),
            Term::typed(2, vec![20]),
            Term::typed(3, vec![30]),
        ),
        source_record: None,
    };
    Snapshot::new(vec![assertion(7, 1), assertion(8, 2)])
}

fn test_query() -> Result<Query, TestCaseError> {
    let Ok(subject_var) = Variable::new("s") else {
        return Err(TestCaseError::fail("failed to build variable s"));
    };
    Ok(Query {
        patterns: vec![TriplePattern {
            graph: Some(test_graph(7)),
            subject: Some(TermPattern::Var(subject_var.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![subject_var],
        limit: None,
        cursor: None,
    })
}

fn read_mode_strategy() -> impl Strategy<Value = ReadMode> {
    prop_oneof![Just(ReadMode::OneShot), Just(ReadMode::Live)]
}

fn freshness_strategy() -> impl Strategy<Value = FreshnessContract> {
    prop_oneof![
        Just(FreshnessContract::ServeAndName),
        (0u64..=10_000u64)
            .prop_map(|max_age_ms| FreshnessContract::RequireFreshProof { max_age_ms }),
    ]
}

fn input_class_strategy() -> impl Strategy<Value = InputClass> {
    prop_oneof![
        Just(InputClass::Declared),
        Just(InputClass::Journal),
        Just(InputClass::GraphSnapshot),
        Just(InputClass::ExternalCaptures),
        Just(InputClass::PhaseRecords),
    ]
}

fn input_class_set_strategy() -> impl Strategy<Value = BTreeSet<InputClass>> {
    prop::collection::btree_set(input_class_strategy(), 0..=5)
}

fn app_level_strategy() -> impl Strategy<Value = AppLevel> {
    (input_class_set_strategy(), any::<bool>(), any::<bool>()).prop_map(
        |(classes, outward, certified)| AppLevel {
            classes,
            outward,
            certified,
        },
    )
}

fn declared_level_strategy() -> impl Strategy<Value = DeclaredLevel> {
    (input_class_set_strategy(), any::<bool>())
        .prop_map(|(classes, outward)| DeclaredLevel { classes, outward })
}

fn all_shipped_cap_names() -> Vec<&'static str> {
    PRODUCTION_CATALOG_ENTRIES
        .iter()
        .chain(CLIENT_CATALOG_ENTRIES.iter())
        .map(|entry| entry.name)
        .collect()
}

fn shipped_subset_strategy(
    min_len: usize,
    max_len: usize,
) -> impl Strategy<Value = BTreeSet<String>> {
    let names = all_shipped_cap_names();
    let count = names.len();
    prop::collection::vec(0..count, min_len..=max_len)
        .prop_map(move |idxs| idxs.into_iter().map(|idx| names[idx].to_owned()).collect())
}

fn derive_certified_for_caps(caps: &BTreeSet<String>) -> Result<UsedCaps, TestCaseError> {
    let mut calls = String::new();
    for (idx, cap_name) in caps.iter().enumerate() {
        if idx > 0 {
            calls.push_str(", ");
        }
        let call = format!("Cap.request(\"r{idx}\", \"{cap_name}\")");
        calls.push_str(&call);
    }
    let app_body = format!(
        "init = |_seed| [{calls}]\n\n\
         update = |model, _pid, _ev| model\n\n\
         wants = |_model| \"{{}}\"\n"
    );
    let files = BTreeMap::from([
        (
            PathBuf::from("/fx/pf/platform.roc"),
            MINIMAL_PLATFORM.to_owned(),
        ),
        (PathBuf::from("/fx/pf/Json.roc"), MINIMAL_JSON.to_owned()),
        (PathBuf::from("/fx/pf/Cap.roc"), MINIMAL_CAP.to_owned()),
        (
            PathBuf::from("/fx/app/main.roc"),
            format!("{APP_HEADER}{app_body}"),
        ),
    ]);
    derive_used_caps(&files, Path::new("/fx/app/main.roc"), None)
        .map_err(|err| TestCaseError::fail(format!("derive_used_caps failed: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Property 1: `ReadMode::covers` is a partial order with `Live` as top and
    /// `OneShot` as bottom.
    #[test]
    fn read_mode_covers_is_reflexive_transitive_and_antisymmetric(
        a in read_mode_strategy(),
        b in read_mode_strategy(),
        c in read_mode_strategy(),
    ) {
        prop_assert!(a.covers(a));
        if a.covers(b) && b.covers(c) {
            prop_assert!(a.covers(c));
        }
        if a.covers(b) && b.covers(a) {
            prop_assert_eq!(a, b);
        }
        prop_assert!(ReadMode::Live.covers(a));
        prop_assert!(a.covers(ReadMode::OneShot));
    }

    /// Property 2: `freshness_narrows` is a partial order on strictness with
    /// `ServeAndName` as the top (loosest) element.
    #[test]
    fn freshness_narrows_forms_partial_order_with_serve_and_name_top(
        a in freshness_strategy(),
        b in freshness_strategy(),
        c in freshness_strategy(),
    ) {
        prop_assert!(freshness_narrows(a, a));
        if freshness_narrows(a, b) && freshness_narrows(b, c) {
            prop_assert!(freshness_narrows(a, c));
        }
        if freshness_narrows(a, b) && freshness_narrows(b, a) {
            prop_assert_eq!(a, b);
        }
        prop_assert!(freshness_narrows(a, FreshnessContract::ServeAndName));
    }

    /// Property 3: `QueryCapTerms::attenuate` only permits narrowing along expiry,
    /// freshness, and mode, enforces exact error precedence, and preserves namespace.
    #[test]
    fn query_cap_terms_attenuation_only_narrows_and_preserves_namespace(
        parent_exp in 100u64..=2_000u64,
        child_exp in 100u64..=2_000u64,
        parent_fresh in freshness_strategy(),
        child_fresh in freshness_strategy(),
        parent_mode in read_mode_strategy(),
        child_mode in read_mode_strategy(),
        namespace in "[a-z]{2,12}",
    ) {
        let snapshot = test_snapshot();
        let query = test_query()?;
        let cap = QueryCap::issue_for_snapshot(test_graph(7), &query, &snapshot, parent_exp);
        let parent = QueryCapTerms::new(cap, namespace.clone(), parent_fresh, parent_mode);

        prop_assert_eq!(parent.attenuate(Narrowing::default()), Ok(parent.clone()));

        let res = parent.attenuate(Narrowing {
            expires_at: Some(child_exp),
            freshness: Some(child_fresh),
            mode: Some(child_mode),
        });

        if child_exp > parent_exp {
            prop_assert!(matches!(res, Err(TermsAttenuateError::Expiry(_))));
        } else if !freshness_narrows(child_fresh, parent_fresh) {
            prop_assert_eq!(
                res,
                Err(TermsAttenuateError::LooserFreshness {
                    parent: parent_fresh,
                    requested: child_fresh,
                })
            );
        } else if !parent_mode.covers(child_mode) {
            prop_assert_eq!(res, Err(TermsAttenuateError::WiderMode));
        } else {
            let Ok(child) = res else {
                return Err(TestCaseError::fail("expected valid narrowing to succeed"));
            };
            prop_assert_eq!(child.cap.expires_at, child_exp);
            prop_assert_eq!(child.namespace, namespace);
            prop_assert_eq!(child.freshness, child_fresh);
            prop_assert_eq!(child.mode, child_mode);
        }
    }

    /// Property 4: `serve_terms` runs checks strictly in documented order:
    /// expiry -> mode -> namespace -> freshness -> engine read.
    #[test]
    fn serve_terms_enforces_exact_check_precedence_and_freshness_contract(
        expires_at in 100u64..=1_000u64,
        now_secs in 0u64..=1_200u64,
        granted_mode in read_mode_strategy(),
        requested_mode in read_mode_strategy(),
        same_ns in any::<bool>(),
        max_age_ms in 100u64..=2_000u64,
        now_ms in 5_000u64..=10_000u64,
        confirmed_offset in prop::option::of(0u64..=3_000u64),
    ) {
        let snapshot = test_snapshot();
        let query = test_query()?;
        let cap = QueryCap::issue_for_snapshot(test_graph(7), &query, &snapshot, expires_at);
        let terms = QueryCapTerms::new(
            cap,
            "notes",
            FreshnessContract::RequireFreshProof { max_age_ms },
            granted_mode,
        );
        let view_ns = if same_ns { "notes" } else { "other" };
        let confirmed_at_ms = confirmed_offset.map(|off| now_ms.saturating_sub(off));
        let view = PolicyView {
            namespace: view_ns.to_owned(),
            policy_revision: 3,
            journal_seq: 30,
            confirmed_at_ms,
        };
        let ctx = ReadContext {
            view: &view,
            presented: None,
            requested: requested_mode,
            now_secs,
            now_ms,
        };

        let result = serve_terms(&terms, &query, &snapshot, &Profile::INITIAL, ctx);

        if now_secs >= expires_at {
            prop_assert!(matches!(result, Err(TermsServeError::Cap(ServeError::Expired))));
        } else if !granted_mode.covers(requested_mode) {
            prop_assert!(matches!(result, Err(TermsServeError::LiveNotGranted)));
        } else if !same_ns {
            prop_assert!(matches!(
                result,
                Err(TermsServeError::ViewNamespace { ref cap, ref view })
                if cap == "notes" && view == "other"
            ), "expected ViewNamespace notes/other");
        } else {
            let is_fresh = confirmed_at_ms
                .is_some_and(|confirmed| now_ms.saturating_sub(confirmed) <= max_age_ms);
            if is_fresh {
                let Ok(served) = result else {
                    return Err(TestCaseError::fail("expected fresh read to succeed"));
                };
                prop_assert_eq!(served.position, view.position());
                prop_assert_eq!(served.complete, served.page.complete);
                prop_assert_eq!(served.page.rows.len(), 1);
            } else {
                prop_assert!(matches!(
                    result,
                    Err(TermsServeError::Freshness(FreshnessRefusal::StaleProof { .. }))
                ), "expected StaleProof");
            }
        }
    }

    /// Property 5: `serve_terms` refuses any `PolicyView` that trails the caller's
    /// presented `PositionToken` and serves when at or ahead of it.
    #[test]
    fn serve_terms_refuses_view_behind_presented_position_token(
        view_rev in 0u64..=20u64,
        view_seq in 0u64..=50u64,
        tok_rev in 0u64..=20u64,
        tok_seq in 0u64..=50u64,
    ) {
        let snapshot = test_snapshot();
        let query = test_query()?;
        let cap = QueryCap::issue_for_snapshot(test_graph(7), &query, &snapshot, 1_000);
        let terms = QueryCapTerms::new(cap, "notes", FreshnessContract::ServeAndName, ReadMode::OneShot);
        let view = PolicyView {
            namespace: "notes".to_owned(),
            policy_revision: view_rev,
            journal_seq: view_seq,
            confirmed_at_ms: None,
        };
        let token = PositionToken {
            namespace: "notes".to_owned(),
            policy_revision: tok_rev,
            journal_seq: tok_seq,
        };
        let ctx = ReadContext {
            view: &view,
            presented: Some(&token),
            requested: ReadMode::OneShot,
            now_secs: 500,
            now_ms: 10_000,
        };

        let result = serve_terms(&terms, &query, &snapshot, &Profile::INITIAL, ctx);
        if view_rev < tok_rev || view_seq < tok_seq {
            prop_assert!(matches!(
                result,
                Err(TermsServeError::Freshness(FreshnessRefusal::BehindToken { .. }))
            ), "expected BehindToken");
        } else {
            let Ok(served) = result else {
                return Err(TestCaseError::fail("expected non-behind view to succeed"));
            };
            prop_assert_eq!(served.position, view.position());
        }
    }

    /// Property 6: `AppLevel::union` and `integrate_levels` form a commutative,
    /// associative, idempotent join-semilattice with `AppLevel::pure()` as identity.
    #[test]
    fn app_level_union_forms_bounded_join_semilattice_with_pure_identity(
        a in app_level_strategy(),
        b in app_level_strategy(),
        c in app_level_strategy(),
    ) {
        let ab = a.union(&b);
        prop_assert_eq!(&ab, &b.union(&a));
        prop_assert_eq!(&ab, &integrate_levels(&a, &b));
        prop_assert_eq!(ab.union(&c), a.union(&b.union(&c)));
        prop_assert_eq!(a.union(&a), a.clone());
        prop_assert_eq!(a.union(&AppLevel::pure()), a.clone());

        if a.certified && b.certified {
            prop_assert!(ab.certified);
            prop_assert!(ab.covers(&a));
            prop_assert!(ab.covers(&b));
            let expected_rank = a.rank().unwrap_or(0).max(b.rank().unwrap_or(0));
            prop_assert_eq!(ab.rank(), Some(expected_rank));
        } else {
            prop_assert!(!ab.certified);
            prop_assert_eq!(ab.rank(), None);
            prop_assert!(!a.covers(&ab));
            prop_assert!(!b.covers(&ab));
        }
    }

    /// Property 7: `embed_levels` isolates the host's level and certification from
    /// embedded slots and preserves exact slot order in `rank_vector`.
    #[test]
    fn app_level_embed_levels_isolates_host_and_slot_certification(
        host in app_level_strategy(),
        slots in prop::collection::vec(app_level_strategy(), 0..=6),
    ) {
        let report = embed_levels(host.clone(), slots.clone());
        prop_assert_eq!(&report.host, &host);
        prop_assert_eq!(&report.slots, &slots);

        let ranks = report.rank_vector();
        prop_assert_eq!(ranks.len(), 1 + slots.len());
        prop_assert_eq!(ranks[0], host.rank());
        for (idx, slot) in slots.iter().enumerate() {
            prop_assert_eq!(ranks[idx + 1], slot.rank());
        }

        let expected_all_cert = host.certified && slots.iter().all(|slot| slot.certified);
        prop_assert_eq!(report.all_certified(), expected_all_cert);
    }

    /// Property 8: `DeclaredLevel` round-trips through TOML and `check_declared`
    /// agrees with `AppLevel::covers` while reporting exact missing classes/outward.
    #[test]
    fn app_level_check_declared_and_toml_roundtrip(
        declared in declared_level_strategy(),
        derived in app_level_strategy(),
    ) {
        let Ok(encoded) = toml::to_string(&declared) else {
            return Err(TestCaseError::fail("DeclaredLevel TOML serialization failed"));
        };
        let Ok(decoded) = toml::from_str::<DeclaredLevel>(&encoded) else {
            return Err(TestCaseError::fail("DeclaredLevel TOML deserialization failed"));
        };
        prop_assert_eq!(&decoded, &declared);

        let check = check_declared(&declared, &derived);
        let expected_ok = declared.as_level().covers(&derived);
        prop_assert_eq!(check.is_ok(), expected_ok);

        if let Err(refusal) = check {
            prop_assert_eq!(refusal.code, DECLARED_LEVEL_UNCOVERED);
            prop_assert_eq!(refusal.uncertified, !derived.certified);
            let expected_missing: BTreeSet<InputClass> =
                derived.classes.difference(&declared.classes).copied().collect();
            prop_assert_eq!(refusal.missing, expected_missing);
            prop_assert_eq!(refusal.missing_outward, derived.outward && !declared.outward);
        }
    }

    /// Property 9: Cross-module agreement between `verify_factory_discreetness`,
    /// `sense_key_projection`, and `derive_level` on analyzer-certified vs uncertified
    /// closures.
    #[test]
    fn factory_discreetness_and_app_level_agree_on_certified_and_uncertified_closures(
        used_caps in shipped_subset_strategy(1, 5),
        extra_declared in shipped_subset_strategy(0, 4),
        omit_first in any::<bool>(),
    ) {
        let mut declared: BTreeSet<String> = used_caps.union(&extra_declared).cloned().collect();
        if omit_first
            && let Some(first) = used_caps.iter().next().cloned()
        {
            declared.remove(&first);
        }

        // Uncertified scan fails closed in both discreetness and app_level.
        let Ok(uncertified) = UsedCaps::new(
            used_caps.clone(),
            false,
            BTreeSet::from(["main.init".to_owned()]),
            false,
            BTreeSet::new(),
        ) else {
            return Err(TestCaseError::fail("uncertified UsedCaps::new failed"));
        };
        prop_assert_eq!(
            verify_factory_discreetness(&uncertified, &declared),
            Err(DiscreetnessRefusal::UncertifiedScan)
        );
        let uncert_level = derive_level(&uncertified, &PROVIDER_REGISTRY);
        prop_assert!(!uncert_level.certified);
        prop_assert_eq!(uncert_level.rank(), None);

        // Genuine analyzer-certified scan via derive_used_caps.
        let certified = derive_certified_for_caps(&used_caps)?;
        prop_assert!(certified.certified());
        let derived_level = derive_level(&certified, &PROVIDER_REGISTRY);
        prop_assert!(derived_level.certified);

        let discreet = verify_factory_discreetness(&certified, &declared);
        let undeclared: BTreeSet<String> = used_caps.difference(&declared).cloned().collect();
        let exfil: BTreeSet<String> = used_caps
            .iter()
            .filter(|name| {
                matches!(
                    PROVIDER_REGISTRY.purity_for_name(name),
                    PurityClass::Impure(ImpurityKind::ExternalIo | ImpurityKind::CrossAppBridge)
                )
            })
            .cloned()
            .collect();
        let writes: BTreeSet<String> = used_caps
            .iter()
            .filter(|name| {
                matches!(
                    PROVIDER_REGISTRY.purity_for_name(name),
                    PurityClass::Impure(ImpurityKind::StateWrite)
                )
            })
            .cloned()
            .collect();

        if !undeclared.is_empty() {
            prop_assert_eq!(discreet, Err(DiscreetnessRefusal::UndeclaredUse { undeclared }));
        } else if !exfil.is_empty() {
            prop_assert_eq!(
                discreet,
                Err(DiscreetnessRefusal::ExfiltrationReachable { capabilities: exfil })
            );
        } else if !writes.is_empty() {
            prop_assert_eq!(
                discreet,
                Err(DiscreetnessRefusal::StateWriteReachable { capabilities: writes })
            );
        } else {
            let Ok(proof) = discreet else {
                return Err(TestCaseError::fail("expected pure/ambient-read closure to be discreet"));
            };
            prop_assert_eq!(&proof.used, &used_caps);
            prop_assert_eq!(proof.declared, declared);
            // A discreet factory never has outward effects. Sense-key
            // projection is a strictly narrower contract than
            // discreetness (factory_discreetness.rs `sense_key_projection`):
            // only pure and AmbientRead capabilities project, while
            // discreetness also tolerates Nondeterministic capabilities
            // (e.g. `time.now`) — those refuse projection by name.
            prop_assert!(!derived_level.outward);
            for cap_name in &proof.used {
                prop_assert_ne!(source_of(cap_name), CapSource::Outward);
                prop_assert_ne!(source_of(cap_name), CapSource::Unknown);
            }
            let partition = certified.partition_by_purity();
            match sense_key_projection(&partition) {
                Ok(proj) => prop_assert_eq!(proj.read_only, proof.used),
                Err(refusal) => {
                    prop_assert_eq!(refusal.kind, ImpurityKind::Nondeterministic);
                    prop_assert_eq!(
                        partition.impurities.get(&refusal.capability),
                        Some(&refusal.kind)
                    );
                }
            }
        }
    }

    /// Property 10: `sense_key_projection` accepts iff every impure capability is
    /// `AmbientRead`, names the offending capability otherwise, and fails closed on
    /// unclassified `used_impure` entries.
    #[test]
    fn sense_key_projection_partitions_allowed_vs_forbidden_impurities(
        used_caps in shipped_subset_strategy(0, 6),
        inject_unclassified in any::<bool>(),
    ) {
        let Ok(record) = UsedCaps::new(
            used_caps.clone(),
            false,
            BTreeSet::from(["main.init".to_owned()]),
            false,
            BTreeSet::new(),
        ) else {
            return Err(TestCaseError::fail("UsedCaps::new failed"));
        };
        let mut partition = record.partition_by_purity();
        if inject_unclassified {
            partition.used_impure.insert("unclassified.injected".to_owned());
        }

        let has_forbidden_kind = partition
            .impurities
            .values()
            .any(|kind| *kind != ImpurityKind::AmbientRead);

        let projection = sense_key_projection(&partition);
        if has_forbidden_kind {
            let Err(SenseKeyRefusal { capability, kind }) = projection else {
                return Err(TestCaseError::fail("expected SenseKeyRefusal for forbidden impurity"));
            };
            prop_assert_ne!(kind, ImpurityKind::AmbientRead);
            prop_assert_eq!(partition.impurities.get(&capability), Some(&kind));
        } else if inject_unclassified {
            prop_assert_eq!(
                projection,
                Err(SenseKeyRefusal {
                    capability: "unclassified.injected".to_owned(),
                    kind: ImpurityKind::Unknown,
                })
            );
        } else {
            let Ok(proj) = projection else {
                return Err(TestCaseError::fail("expected pure/ambient-read projection to succeed"));
            };
            prop_assert_eq!(proj.read_only, used_caps);
        }
    }
}
