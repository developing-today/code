//! Standalone `WANTS_PROTOCOL.md` vs. `id_caps::cap_baseline` contract tests
//! (Refs #20792, #20785, #28216).
//!
//! Pins the client-side capability baseline record (`CapBaseline`), history
//! transitions (`BaselineHistoryKind`, `BaselineHistoryEntry`), connect-stage
//! verdict (`ConnectVerdict`, `evaluate_connect`), multi-world `BaselineStore`,
//! and length-framed SHA-256 `baseline_key` invariants.

use std::collections::BTreeSet;

use id_caps::cap_baseline::{
    BaselineHistoryKind, BaselineStore, CapBaseline, ConnectVerdict, evaluate_connect,
};
use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_DEVICE_LOCATION,
    CLASS_DEVICE_MICROPHONE, CLASS_DEVICE_MICROPHONE_CAPTURE, CLASS_FS_READ_ARBITRARY,
    CLASS_FS_SANDBOX, CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE, CLASS_LAYOUT_PAGES,
    CLASS_NET_OUT, CLASS_NONE, CLASS_UNKNOWN,
};
use id_caps::cap_diff::{CapDiff, uncomputable_diff};
use proptest::prelude::*;

const SAMPLE_AT: &str = "2026-12-23T08:19:51Z";

const CANONICAL_SAMPLE_CLASSES: &[&str] = &[
    CLASS_NONE,
    CLASS_CHAT_READ,
    CLASS_CHAT_WRITE,
    CLASS_DEVICE_LOCATION,
    CLASS_DEVICE_MICROPHONE,
    CLASS_DEVICE_MICROPHONE_CAPTURE,
    CLASS_FS_SANDBOX,
    CLASS_FS_READ_ARBITRARY,
    CLASS_LAYOUT_PAGE,
    CLASS_LAYOUT_PAGES,
    CLASS_LAYOUT_BACKGROUND,
    CLASS_NET_OUT,
    CLASS_UNKNOWN,
];

fn owned_set(classes: &[&str]) -> BTreeSet<String> {
    classes.iter().copied().map(ToOwned::to_owned).collect()
}

fn ref_set<'a>(classes: &[&'a str]) -> BTreeSet<&'a str> {
    classes.iter().copied().collect()
}

fn is_lower_hex_sha256(key: &str) -> bool {
    key.len() == 64
        && key
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

#[test]
fn baseline_key_is_lowercase_hex_and_resists_concatenation_ambiguity() {
    let left = CapBaseline::establish(
        "world-ab",
        "c",
        owned_set(&[CLASS_CHAT_READ]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Accept,
        SAMPLE_AT,
    );
    let right = CapBaseline::establish(
        "world-a",
        "bc",
        owned_set(&[CLASS_CHAT_READ]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Accept,
        SAMPLE_AT,
    );

    assert!(is_lower_hex_sha256(&left.baseline_key));
    assert!(is_lower_hex_sha256(&right.baseline_key));
    assert!(left.key_is_current());
    assert!(right.key_is_current());
    assert_ne!(left.baseline_key, right.baseline_key);
}

#[test]
fn tampering_any_keyed_field_invalidates_key_is_current() {
    let base = CapBaseline::establish(
        "world-1",
        "release-a",
        owned_set(&[CLASS_CHAT_READ, CLASS_CHAT_WRITE]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Accept,
        SAMPLE_AT,
    );
    assert!(base.key_is_current());

    let mut wrong_world = base.clone();
    wrong_world.world_id = "world-2".to_owned();
    assert!(!wrong_world.key_is_current());

    let mut wrong_release = base.clone();
    wrong_release.release_identity = "release-b".to_owned();
    assert!(!wrong_release.key_is_current());

    let mut wrong_classes = base.clone();
    wrong_classes.message_set.push(CLASS_NET_OUT.to_owned());
    assert!(!wrong_classes.key_is_current());

    let mut wrong_table = base.clone();
    wrong_table.table_version = CAP_CLASS_TABLE_VERSION.wrapping_add(1);
    assert!(!wrong_table.key_is_current());

    let mut wrong_key = base;
    wrong_key.baseline_key = "0".repeat(64);
    assert!(!wrong_key.key_is_current());
}

#[test]
fn history_kind_serde_wire_format_uses_exact_kebab_case() {
    let cases = [
        (BaselineHistoryKind::Accept, "\"accept\""),
        (BaselineHistoryKind::Narrow, "\"narrow\""),
        (BaselineHistoryKind::Pin, "\"pin\""),
        (BaselineHistoryKind::GrantPageEdit, "\"grant-page-edit\""),
        (BaselineHistoryKind::YoloAutoAccept, "\"yolo-auto-accept\""),
    ];

    for (variant, expected_json) in cases {
        let encoded = serde_json::to_string(&variant);
        assert_eq!(encoded.ok().as_deref(), Some(expected_json));
        let decoded = serde_json::from_str::<BaselineHistoryKind>(expected_json);
        assert_eq!(decoded.ok(), Some(variant));
    }

    assert!(serde_json::from_str::<BaselineHistoryKind>("\"unknown\"").is_err());
    assert!(serde_json::from_str::<BaselineHistoryKind>("\"GrantPageEdit\"").is_err());
}

#[test]
fn subsumption_shrink_triggers_narrowing_and_records_history() {
    let mut baseline = CapBaseline::establish(
        "world-sub",
        "release-1",
        owned_set(&[CLASS_FS_READ_ARBITRARY, CLASS_LAYOUT_BACKGROUND]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Accept,
        SAMPLE_AT,
    );

    let narrower_refs = ref_set(&[CLASS_FS_SANDBOX, CLASS_LAYOUT_PAGE]);
    assert_eq!(
        evaluate_connect(Some(&baseline), "release-2", Some(&narrower_refs)),
        ConnectVerdict::Proceed {
            message_set: vec![CLASS_FS_SANDBOX.to_owned(), CLASS_LAYOUT_PAGE.to_owned()],
            narrowed: true,
        }
    );

    assert!(baseline.narrow(
        "release-2",
        owned_set(&[CLASS_FS_SANDBOX, CLASS_LAYOUT_PAGE]),
        CAP_CLASS_TABLE_VERSION,
        "2026-12-23T08:20:00Z",
    ));
    assert!(baseline.key_is_current());
    assert_eq!(baseline.release_identity, "release-2");
    assert_eq!(baseline.history.len(), 2);
    assert_eq!(
        baseline.history.last().map(|entry| entry.kind),
        Some(BaselineHistoryKind::Narrow)
    );

    // Re-requesting the dropped broader classes now prompts as an expansion.
    let expanded_refs = ref_set(&[CLASS_FS_READ_ARBITRARY, CLASS_LAYOUT_PAGES]);
    let diff = baseline.evaluate(&expanded_refs);
    assert!(diff.triggers());
    assert_eq!(
        diff,
        CapDiff {
            new_classes: vec![
                CLASS_FS_READ_ARBITRARY.to_owned(),
                CLASS_LAYOUT_PAGES.to_owned(),
            ],
        }
    );
}

#[test]
fn same_release_short_circuit_after_revoke_or_denial_pins_current_drift() {
    // Drift pin (documented in EXPOSITION.md & PROPOSED_ISSUES.md):
    // `revoke_class` keeps `release_identity` and `table_version` unchanged, so
    // `baseline.evaluate(&orig)` triggers while `evaluate_connect` short-circuits
    // with `SameReleaseAndTable` on the same release.
    let mut baseline = CapBaseline::establish(
        "world-revoke",
        "release-a",
        owned_set(&[CLASS_CHAT_READ, CLASS_CHAT_WRITE]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Accept,
        SAMPLE_AT,
    );
    assert!(baseline.revoke_class(CLASS_CHAT_WRITE, "2026-12-23T08:21:00Z"));
    assert_eq!(baseline.release_identity, "release-a");
    assert_eq!(baseline.table_version, CAP_CLASS_TABLE_VERSION);

    let full_refs = ref_set(&[CLASS_CHAT_READ, CLASS_CHAT_WRITE]);
    let direct_diff = baseline.evaluate(&full_refs);
    assert!(direct_diff.triggers());
    assert_eq!(direct_diff.new_classes, vec![CLASS_CHAT_WRITE.to_owned()]);

    // Current implementation short-circuits before calling `baseline.evaluate`.
    assert_eq!(
        evaluate_connect(Some(&baseline), "release-a", Some(&full_refs)),
        ConnectVerdict::SameReleaseAndTable
    );
    // On a distinct release identity, `evaluate_connect` holds as expected.
    assert_eq!(
        evaluate_connect(Some(&baseline), "release-b", Some(&full_refs)),
        ConnectVerdict::Hold(direct_diff)
    );
}

#[test]
fn establish_retains_non_maximal_input_classes_pinning_current_drift() {
    // Drift pin (documented in EXPOSITION.md & PROPOSED_ISSUES.md):
    // `CapBaseline::message_set` doc states "sorted, maximal under the
    // subsumption order", but `establish` stores the raw sorted set without
    // calling `cap_diff::maximal_classes`.
    let baseline = CapBaseline::establish(
        "world-nonmax",
        "release-a",
        owned_set(&[CLASS_FS_READ_ARBITRARY, CLASS_FS_SANDBOX]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Accept,
        SAMPLE_AT,
    );
    assert_eq!(
        baseline.message_set,
        vec![
            CLASS_FS_READ_ARBITRARY.to_owned(),
            CLASS_FS_SANDBOX.to_owned(),
        ]
    );
    assert!(baseline.key_is_current());
}

#[test]
fn baseline_store_isolates_worlds_orders_lexicographically_and_round_trips_json() {
    let mut store = BaselineStore::new();
    for (world_id, class) in [
        ("world-z", CLASS_NET_OUT),
        ("world-a", CLASS_CHAT_READ),
        ("world-m", CLASS_DEVICE_LOCATION),
    ] {
        store.insert(CapBaseline::establish(
            world_id,
            "release-1",
            owned_set(&[class]),
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Pin,
            SAMPLE_AT,
        ));
    }

    let ordered_ids: Vec<&str> = store
        .baselines()
        .map(|entry| entry.world_id.as_str())
        .collect();
    assert_eq!(ordered_ids, vec!["world-a", "world-m", "world-z"]);

    // Mutate one world via get_mut without affecting peers.
    if let Some(world_m) = store.get_mut("world-m") {
        world_m.yolo_auto_accept(
            "release-2",
            owned_set(&[CLASS_DEVICE_LOCATION, CLASS_CHAT_WRITE]),
            CAP_CLASS_TABLE_VERSION,
            "2026-12-23T08:22:00Z",
        );
    }
    assert_eq!(
        store
            .get("world-m")
            .and_then(|entry| entry.history.last())
            .map(|entry| entry.kind),
        Some(BaselineHistoryKind::YoloAutoAccept)
    );
    assert_eq!(
        store.get("world-a").map(|entry| entry.history.len()),
        Some(1)
    );

    let encoded = serde_json::to_string(&store);
    assert!(encoded.is_ok());
    if let Ok(json) = encoded {
        let decoded = serde_json::from_str::<BaselineStore>(&json);
        assert_eq!(decoded.ok(), Some(store));
    }
}

#[test]
fn uncomputable_inputs_fail_closed_when_not_short_circuited() {
    let expected_hold = ConnectVerdict::Hold(uncomputable_diff());
    assert_eq!(evaluate_connect(None, "release-1", None), expected_hold);

    let baseline = CapBaseline::establish(
        "world-1",
        "release-1",
        owned_set(&[CLASS_CHAT_READ]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Accept,
        SAMPLE_AT,
    );
    assert_eq!(
        evaluate_connect(Some(&baseline), "release-2", None),
        expected_hold
    );
}

fn canonical_class_subset_strategy() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set(
        prop::sample::select(CANONICAL_SAMPLE_CLASSES).prop_map(ToOwned::to_owned),
        0..=6,
    )
}

fn history_kind_strategy() -> impl Strategy<Value = BaselineHistoryKind> {
    prop_oneof![
        Just(BaselineHistoryKind::Accept),
        Just(BaselineHistoryKind::Narrow),
        Just(BaselineHistoryKind::Pin),
        Just(BaselineHistoryKind::GrantPageEdit),
        Just(BaselineHistoryKind::YoloAutoAccept),
    ]
}

proptest! {
    #[test]
    fn prop_establish_produces_valid_key_and_json_round_trip(
        world_id in "[a-z0-9_-]{1,16}",
        release_id in "[a-z0-9_-]{1,16}",
        classes in canonical_class_subset_strategy(),
        table_version in 0_u32..16_u32,
        kind in history_kind_strategy(),
    ) {
        let baseline = CapBaseline::establish(
            &world_id,
            &release_id,
            classes.clone(),
            table_version,
            kind,
            SAMPLE_AT,
        );
        prop_assert!(is_lower_hex_sha256(&baseline.baseline_key));
        prop_assert!(baseline.key_is_current());
        prop_assert_eq!(baseline.history.len(), 1);
        prop_assert_eq!(baseline.history[0].kind, kind);
        let expected_vec: Vec<String> = classes.into_iter().collect();
        prop_assert_eq!(&baseline.message_set, &expected_vec);

        let encoded = serde_json::to_string(&baseline);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded = serde_json::from_str::<CapBaseline>(&json);
            prop_assert_eq!(decoded.ok(), Some(baseline));
        }
    }

    #[test]
    fn prop_baseline_key_separates_concatenation_boundaries(
        prefix in "[a-z0-9]{0,8}",
        mid in "[a-z0-9]{1,8}",
        suffix in "[a-z0-9]{0,8}",
        classes in canonical_class_subset_strategy(),
    ) {
        let world_a = format!("{prefix}{mid}");
        let release_b = format!("{mid}{suffix}");
        let left = CapBaseline::establish(
            &world_a,
            &suffix,
            classes.clone(),
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Accept,
            SAMPLE_AT,
        );
        let right = CapBaseline::establish(
            &prefix,
            &release_b,
            classes,
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Accept,
            SAMPLE_AT,
        );
        prop_assert_ne!(left.baseline_key, right.baseline_key);
    }

    #[test]
    fn prop_narrow_only_commits_covered_non_equal_sets(
        initial in canonical_class_subset_strategy(),
        next in canonical_class_subset_strategy(),
    ) {
        let mut baseline = CapBaseline::establish(
            "world-prop",
            "release-1",
            initial,
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Accept,
            SAMPLE_AT,
        );
        let next_refs: BTreeSet<&str> = next.iter().map(String::as_str).collect();
        let should_narrow = !baseline.evaluate(&next_refs).triggers()
            && next_refs != baseline.message_set();
        let changed = baseline.narrow(
            "release-2",
            next.clone(),
            CAP_CLASS_TABLE_VERSION,
            "2026-12-23T08:25:00Z",
        );

        prop_assert_eq!(changed, should_narrow);
        prop_assert!(baseline.key_is_current());
        if should_narrow {
            prop_assert_eq!(baseline.history.len(), 2);
            prop_assert_eq!(
                baseline.history.last().map(|entry| entry.kind),
                Some(BaselineHistoryKind::Narrow)
            );
            let expected: Vec<String> = next.into_iter().collect();
            prop_assert_eq!(&baseline.message_set, &expected);
        } else {
            prop_assert_eq!(baseline.history.len(), 1);
            prop_assert_eq!(baseline.release_identity, "release-1");
        }
    }

    #[test]
    fn prop_accept_minus_denied_excludes_exact_denied_subset(
        initial in canonical_class_subset_strategy(),
        next in canonical_class_subset_strategy(),
        denied in canonical_class_subset_strategy(),
    ) {
        let mut baseline = CapBaseline::establish(
            "world-prop",
            "release-1",
            initial,
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Accept,
            SAMPLE_AT,
        );
        let denied_refs: BTreeSet<&str> = denied.iter().map(String::as_str).collect();
        let expected: BTreeSet<String> = next
            .iter()
            .filter(|class| !denied.contains(*class))
            .cloned()
            .collect();

        baseline.accept_minus_denied(
            "release-2",
            next,
            &denied_refs,
            CAP_CLASS_TABLE_VERSION,
            "2026-12-23T08:26:00Z",
        );

        let actual: BTreeSet<String> = baseline.message_set.iter().cloned().collect();
        prop_assert_eq!(actual, expected);
        prop_assert!(baseline.key_is_current());
        prop_assert_eq!(
            baseline.history.last().map(|entry| entry.kind),
            Some(BaselineHistoryKind::Accept)
        );
    }

    #[test]
    fn prop_evaluate_connect_matches_evaluate_on_distinct_release(
        initial in canonical_class_subset_strategy(),
        next in canonical_class_subset_strategy(),
    ) {
        let baseline = CapBaseline::establish(
            "world-prop",
            "release-old",
            initial,
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Accept,
            SAMPLE_AT,
        );
        let next_refs: BTreeSet<&str> = next.iter().map(String::as_str).collect();
        let diff = baseline.evaluate(&next_refs);
        let verdict = evaluate_connect(Some(&baseline), "release-new", Some(&next_refs));

        if diff.triggers() {
            prop_assert_eq!(verdict, ConnectVerdict::Hold(diff));
        } else {
            let expected_narrowed = next_refs != baseline.message_set();
            let expected_vec: Vec<String> = next.into_iter().collect();
            prop_assert_eq!(
                verdict,
                ConnectVerdict::Proceed {
                    message_set: expected_vec,
                    narrowed: expected_narrowed,
                }
            );
        }
    }
}
