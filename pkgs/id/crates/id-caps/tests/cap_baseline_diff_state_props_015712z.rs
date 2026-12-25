#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Cross-module property-based integration tests for `cap_baseline`, `cap_diff`,
//! and `cap_state` (run `20261223-015712z`).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_baseline::{
    BaselineHistoryKind, BaselineStore, CapBaseline, ConnectVerdict, evaluate_connect,
};
use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_DEVICE_MICROPHONE,
    CLASS_DEVICE_MICROPHONE_CAPTURE, CLASS_FS_READ_ARBITRARY, CLASS_FS_READ_SELECTED,
    CLASS_LAYOUT_PAGE, CLASS_LAYOUT_PAGES, CLASS_NET_OUT, CLASS_UNKNOWN, CLASS_WORLD_PRESENCE,
    CLASS_WORLD_RECORDS,
};
use id_caps::cap_diff::{compare, covered_by, maximal_classes, subsumes, uncomputable_diff};
use id_caps::cap_expr::{ParamVal, ShortfallReason};
use id_caps::cap_state::{
    CAP_STATE_KIND, CAP_STATE_PARTICIPANT, CAP_STATE_VERSION, CapStateError, CapStateEvent,
    CapStateOptional,
};
use proptest::prelude::*;

const SAMPLE_CLASSES: &[&str] = &[
    CLASS_WORLD_PRESENCE,
    CLASS_CHAT_READ,
    CLASS_CHAT_WRITE,
    CLASS_WORLD_RECORDS,
    CLASS_DEVICE_MICROPHONE,
    CLASS_DEVICE_MICROPHONE_CAPTURE,
    CLASS_FS_READ_SELECTED,
    CLASS_FS_READ_ARBITRARY,
    CLASS_LAYOUT_PAGE,
    CLASS_LAYOUT_PAGES,
    CLASS_NET_OUT,
];

fn class_subset_strategy() -> impl Strategy<Value = Vec<&'static str>> {
    proptest::collection::vec(0..SAMPLE_CLASSES.len(), 0..=SAMPLE_CLASSES.len()).prop_map(
        |indices| {
            let mut seen = BTreeSet::new();
            for idx in indices {
                seen.insert(SAMPLE_CLASSES[idx]);
            }
            seen.into_iter().collect()
        },
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `subsumes` is reflexive and `maximal_classes` is idempotent while
    /// preserving `covered_by` for every class in the sample universe.
    #[test]
    fn cap_diff_maximal_classes_is_idempotent_and_preserves_coverage(
        raw in class_subset_strategy(),
    ) {
        let orig: BTreeSet<&str> = raw.iter().copied().collect();
        for &cls in &orig {
            prop_assert!(subsumes(cls, cls));
            prop_assert!(covered_by(&orig, cls));
        }

        let max1 = maximal_classes(&orig);
        let max2 = maximal_classes(&max1);
        prop_assert_eq!(&max1, &max2);
        prop_assert!(max1.len() <= orig.len());

        for &cls in SAMPLE_CLASSES {
            prop_assert_eq!(covered_by(&orig, cls), covered_by(&max1, cls));
        }
    }

    /// `compare` never triggers when `new` is a subset of `baseline`, always
    /// returns sorted `new_classes`, and `triggers()` agrees with emptiness.
    #[test]
    fn cap_diff_compare_monotonicity_and_sorted_output(
        base_vec in class_subset_strategy(),
        new_vec in class_subset_strategy(),
    ) {
        let base_set: BTreeSet<&str> = base_vec.iter().copied().collect();
        let new_set: BTreeSet<&str> = new_vec.iter().copied().collect();

        let self_diff = compare(&base_set, &base_set);
        prop_assert!(!self_diff.triggers());
        prop_assert!(self_diff.new_classes.is_empty());

        let diff = compare(&base_set, &new_set);
        prop_assert_eq!(diff.triggers(), !diff.new_classes.is_empty());
        let mut sorted = diff.new_classes.clone();
        sorted.sort();
        sorted.dedup();
        prop_assert_eq!(&diff.new_classes, &sorted);

        // Every reported class must genuinely be uncovered by `base_set`.
        for uncovered in &diff.new_classes {
            prop_assert!(!covered_by(&base_set, uncovered.as_str()));
        }

        // Expanding the baseline can never introduce newly uncovered classes.
        let mut expanded = base_set.clone();
        expanded.extend(new_set.iter().copied());
        let expanded_diff = compare(&expanded, &new_set);
        prop_assert!(!expanded_diff.triggers());
    }

    /// `evaluate_connect` stays fail-closed on uncomputable (`None`) message
    /// sets, short-circuits on identical release + table version, and matches
    /// `CapBaseline::evaluate` across distinct releases.
    #[test]
    fn cap_baseline_evaluate_connect_and_lifecycle_invariants(
        base_vec in class_subset_strategy(),
        next_vec in class_subset_strategy(),
        denied_vec in class_subset_strategy(),
        world_num in 1u32..500,
    ) {
        let world_id = format!("world-{world_num}");
        let base_owned: BTreeSet<String> = base_vec.iter().map(|s| (*s).to_owned()).collect();
        let next_owned: BTreeSet<String> = next_vec.iter().map(|s| (*s).to_owned()).collect();
        let next_refs: BTreeSet<&str> = next_vec.iter().copied().collect();
        let denied_refs: BTreeSet<&str> = denied_vec.iter().copied().collect();

        // No baseline + None message_set fails closed with uncomputable_diff().
        prop_assert_eq!(
            evaluate_connect(None, "rel-1", None),
            ConnectVerdict::Hold(uncomputable_diff())
        );

        let mut baseline = CapBaseline::establish(
            &world_id,
            "rel-1",
            base_owned,
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Accept,
            "2026-12-23T01:57:12Z",
        );
        prop_assert!(baseline.key_is_current());
        prop_assert_eq!(baseline.history.len(), 1);

        // Same release + current table version skips comparison even if set is None.
        prop_assert_eq!(
            evaluate_connect(Some(&baseline), "rel-1", None),
            ConnectVerdict::SameReleaseAndTable
        );

        // New release + None message_set fails closed with CLASS_UNKNOWN.
        match evaluate_connect(Some(&baseline), "rel-2", None) {
            ConnectVerdict::Hold(diff) => {
                prop_assert_eq!(diff.new_classes, vec![CLASS_UNKNOWN.to_owned()]);
            }
            other => prop_assert!(false, "expected Hold on uncomputable diff, got {other:?}"),
        }

        // New release + concrete set matches CapBaseline::evaluate.
        let direct_diff = baseline.evaluate(&next_refs);
        match evaluate_connect(Some(&baseline), "rel-2", Some(&next_refs)) {
            ConnectVerdict::Hold(diff) => {
                prop_assert!(direct_diff.triggers());
                prop_assert_eq!(diff, direct_diff);
            }
            ConnectVerdict::Proceed { .. } => {
                prop_assert!(!direct_diff.triggers());
            }
            other => prop_assert!(false, "unexpected verdict for rel-2: {other:?}"),
        }

        // accept_minus_denied removes every denied class and keeps key current.
        let prev_len = baseline.history.len();
        baseline.accept_minus_denied(
            "rel-3",
            next_owned.clone(),
            &denied_refs,
            CAP_CLASS_TABLE_VERSION,
            "2026-12-23T01:58:00Z",
        );
        prop_assert!(baseline.key_is_current());
        prop_assert_eq!(baseline.history.len(), prev_len + 1);
        for &d in &denied_refs {
            prop_assert!(!baseline.message_set().contains(d));
        }

        // BaselineStore lookup reflects the stored baseline's evaluation.
        let mut store = BaselineStore::new();
        store.insert(baseline.clone());
        let stored_eval = store.evaluate(&world_id, &next_refs);
        prop_assert_eq!(stored_eval, Some(baseline.evaluate(&next_refs)));
    }

    /// `CapStateEvent` serializes deterministically, round-trips through JSON,
    /// preserves `cap_granted` / `optional_granted`, and rejects tampered kind
    /// or version values.
    #[test]
    fn cap_state_event_json_roundtrip_and_tamper_rejection(
        cap_names in proptest::collection::btree_set("[a-z]{3,8}\\.[a-z]{3,8}", 0..6),
        opt_ids in proptest::collection::btree_set("[a-z]{3,8}-[0-9]{1,2}", 0..5),
        opt_granted_mask in any::<u8>(),
        bad_version in 2u32..1000,
    ) {
        prop_assert_eq!(CAP_STATE_PARTICIPANT, 0);

        let mut granted: BTreeMap<String, BTreeMap<String, ParamVal>> = BTreeMap::new();
        for name in &cap_names {
            let mut params = BTreeMap::new();
            params.insert("limit".to_owned(), ParamVal::Int(16));
            granted.insert(name.clone(), params);
        }

        let mut optional: BTreeMap<String, CapStateOptional> = BTreeMap::new();
        for (idx, id) in opt_ids.iter().enumerate() {
            let is_granted = ((opt_granted_mask >> (idx % 8)) & 1) == 1;
            optional.insert(
                id.clone(),
                CapStateOptional {
                    granted: is_granted,
                    reason: if is_granted {
                        None
                    } else {
                        Some(ShortfallReason::NotOfferedByHost)
                    },
                    degrade_note: if is_granted {
                        None
                    } else {
                        Some("fallback".to_owned())
                    },
                },
            );
        }

        let event = CapStateEvent {
            agreement_hash: "a".repeat(64),
            granted,
            kind: CAP_STATE_KIND.to_owned(),
            optional,
            version: CAP_STATE_VERSION,
        };

        let json1 = event.to_json().unwrap();
        let decoded = CapStateEvent::from_json(&json1).unwrap();
        prop_assert_eq!(&decoded, &event);
        prop_assert_eq!(decoded.to_json().unwrap(), json1);

        for name in &cap_names {
            prop_assert!(decoded.cap_granted(name));
        }
        prop_assert!(!decoded.cap_granted("nonexistent.cap"));

        for (id, entry) in &decoded.optional {
            prop_assert_eq!(decoded.optional_granted(id), entry.granted);
        }
        prop_assert!(!decoded.optional_granted("nonexistent-opt"));

        // Tampered kind must fail with WrongKind.
        let mut bad_kind_event = event.clone();
        bad_kind_event.kind = "not_cap_state".to_owned();
        let bad_kind_json = bad_kind_event.to_json().unwrap();
        prop_assert!(matches!(
            CapStateEvent::from_json(&bad_kind_json),
            Err(CapStateError::WrongKind(ref k)) if k == "not_cap_state"
        ));

        // Unsupported version must fail with UnsupportedVersion.
        let mut bad_ver_event = event;
        bad_ver_event.version = bad_version;
        let bad_ver_json = bad_ver_event.to_json().unwrap();
        prop_assert!(matches!(
            CapStateEvent::from_json(&bad_ver_json),
            Err(CapStateError::UnsupportedVersion(v)) if v == bad_version
        ));
    }
}
