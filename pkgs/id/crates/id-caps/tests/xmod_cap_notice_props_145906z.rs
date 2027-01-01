//! Property-based tests for [`id_caps::cap_notice`] (#12921, #5959, #5960, #18746, #5999).
//!
//! Producer batch `id-caps-cap-notice-145906z-v1` (Run 198).

use std::collections::BTreeSet;

use id_caps::cap_baseline::{BaselineHistoryKind, BaselineStore, CapBaseline};
use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_DEVICE_LOCATION,
    CLASS_FS_READ_SELECTED, CLASS_NET_OUT, CLASS_UNKNOWN, resolve_cap_class,
};
use id_caps::cap_diff::{compare, message_set};
use id_caps::cap_notice::{
    AppliedChoice, GRANT_ON_USE_HONESTY_LINE, NoticeChoice, apply_choice, grant_page_listing,
    honesty_line_for_policy, notice_for_diff, uncomputable_notice,
};
use id_caps::world_caps::{HttpFetchSource, PROVIDER_REGISTRY};
use proptest::prelude::*;

const SAMPLE_AT: &str = "2026-12-30T14:59:06Z";

const SAMPLE_CAP_NAMES: &[&str] = &[
    "chat.history",
    "chat.say",
    "http.fetch",
    "client.file.read",
    "loc.position",
    "custom.unregistered.cap",
];

const SAMPLE_CLASSES: &[&str] = &[
    CLASS_CHAT_READ,
    CLASS_CHAT_WRITE,
    CLASS_NET_OUT,
    CLASS_FS_READ_SELECTED,
    CLASS_DEVICE_LOCATION,
    CLASS_UNKNOWN,
];

fn select_owned_from_mask(pool: &[&str], mask: u8) -> BTreeSet<String> {
    pool.iter()
        .enumerate()
        .filter(|(idx, _)| (mask & (1u8 << idx)) != 0)
        .map(|(_, item)| (*item).to_owned())
        .collect()
}

fn select_refs_from_mask<'a>(pool: &[&'a str], mask: u8) -> BTreeSet<&'a str> {
    pool.iter()
        .enumerate()
        .filter(|(idx, _)| (mask & (1u8 << idx)) != 0)
        .map(|(_, item)| *item)
        .collect()
}

fn arb_policy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("grant-on-use".to_owned()),
        Just("deny".to_owned()),
        Just("prompt".to_owned()),
        Just(String::new()),
        "[a-z-]{1,16}",
    ]
}

fn arb_fetch_source() -> impl Strategy<Value = HttpFetchSource> {
    (
        "[a-z0-9.-]{1,24}(:[0-9]{2,5})?",
        prop_oneof![
            Just(None),
            Just(Some(0u64)),
            Just(Some(60_000u64)),
            Just(Some(u64::MAX)),
            any::<u64>().prop_map(Some),
        ],
    )
        .prop_map(|(entry, capture_lifetime_ms)| HttpFetchSource {
            entry,
            capture_lifetime_ms,
        })
}

proptest! {
    #[test]
    fn prop_notice_for_diff_delta_grouping_and_deniable_invariants(
        baseline_mask in 0u8..64u8,
        declared_mask in 0u8..64u8,
        optional_mask in 0u8..64u8,
        load_bearing_mask in 0u8..64u8,
        policy in arb_policy(),
    ) {
        let baseline_classes = select_owned_from_mask(SAMPLE_CLASSES, baseline_mask);
        let declared = select_owned_from_mask(SAMPLE_CAP_NAMES, declared_mask);
        let optional = select_owned_from_mask(SAMPLE_CAP_NAMES, optional_mask);
        let load_bearing = select_refs_from_mask(SAMPLE_CLASSES, load_bearing_mask);

        let accepted = CapBaseline::establish(
            "world-prop",
            "release-1",
            baseline_classes,
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Accept,
            SAMPLE_AT,
        );
        let new_set = message_set(&PROVIDER_REGISTRY, &declared, &optional);
        let diff = accepted.evaluate(&new_set);
        let notice = notice_for_diff(
            "world-prop",
            &PROVIDER_REGISTRY,
            &declared,
            &optional,
            &load_bearing,
            &diff,
            &[],
            &policy,
        );

        prop_assert_eq!(notice.should_prompt(), diff.triggers());
        prop_assert!(!notice.uncomputable);
        prop_assert_eq!(notice.grant_on_use, policy == "grant-on-use");

        let expected_classes: BTreeSet<&str> = diff.new_classes.iter().map(String::as_str).collect();
        let actual_classes: BTreeSet<&str> = notice
            .client_side
            .iter()
            .chain(&notice.server_side)
            .map(|line| line.class.as_str())
            .collect();
        prop_assert_eq!(actual_classes, expected_classes);

        prop_assert!(notice.client_side.iter().all(|line| line.deniable));
        prop_assert!(notice.server_side.iter().all(|line| !line.deniable));

        let expected_deniable: BTreeSet<&str> = notice
            .client_side
            .iter()
            .map(|line| line.class.as_str())
            .collect();
        prop_assert_eq!(notice.deniable_classes(), expected_deniable);

        for line in notice.client_side.iter().chain(&notice.server_side) {
            prop_assert_eq!(line.load_bearing, load_bearing.contains(line.class.as_str()));
            let expected_msg = resolve_cap_class(&line.class)
                .message
                .unwrap_or(&line.class);
            prop_assert_eq!(line.message.as_str(), expected_msg);
        }
    }

    #[test]
    fn prop_apply_choice_denial_and_load_bearing_refusal_semantics(
        baseline_mask in 0u8..64u8,
        declared_mask in 0u8..64u8,
        load_bearing_mask in 0u8..64u8,
        denied_mask in 0u8..64u8,
        choice_idx in 0u8..3u8,
    ) {
        let baseline_classes = select_owned_from_mask(SAMPLE_CLASSES, baseline_mask);
        let declared = select_owned_from_mask(SAMPLE_CAP_NAMES, declared_mask);
        let load_bearing = select_refs_from_mask(SAMPLE_CLASSES, load_bearing_mask);
        let denied = select_refs_from_mask(SAMPLE_CLASSES, denied_mask);
        let choice = match choice_idx {
            0 => NoticeChoice::ConnectOnce,
            1 => NoticeChoice::ConnectAndRemember,
            _ => NoticeChoice::DontConnect,
        };

        let accepted = CapBaseline::establish(
            "world-choice",
            "release-1",
            baseline_classes,
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Accept,
            SAMPLE_AT,
        );
        let new_refs = message_set(&PROVIDER_REGISTRY, &declared, &BTreeSet::new());
        let diff = accepted.evaluate(&new_refs);
        let notice = notice_for_diff(
            "world-choice",
            &PROVIDER_REGISTRY,
            &declared,
            &BTreeSet::new(),
            &load_bearing,
            &diff,
            &[],
            "deny",
        );

        let new_owned: BTreeSet<String> = new_refs.iter().map(|s| (*s).to_owned()).collect();
        let applied = apply_choice(choice, &notice, &new_owned, &denied);

        if choice == NoticeChoice::DontConnect {
            prop_assert_eq!(
                applied,
                AppliedChoice {
                    connects: false,
                    remembered: None,
                    load_bearing_refusal: false,
                }
            );
        } else {
            let deniable = notice.deniable_classes();
            let effective_denied: BTreeSet<&str> = denied
                .iter()
                .copied()
                .filter(|cls| deniable.contains(cls))
                .collect();
            let expects_refusal = notice
                .client_side
                .iter()
                .any(|line| line.load_bearing && effective_denied.contains(line.class.as_str()));

            if expects_refusal {
                prop_assert_eq!(
                    applied,
                    AppliedChoice {
                        connects: false,
                        remembered: None,
                        load_bearing_refusal: true,
                    }
                );
            } else {
                prop_assert!(applied.connects);
                prop_assert!(!applied.load_bearing_refusal);
                match choice {
                    NoticeChoice::ConnectOnce => {
                        prop_assert_eq!(applied.remembered, None);
                    }
                    NoticeChoice::ConnectAndRemember => {
                        let expected_remembered: BTreeSet<String> = new_owned
                            .iter()
                            .filter(|cls| !effective_denied.contains(cls.as_str()))
                            .cloned()
                            .collect();
                        prop_assert_eq!(applied.remembered.as_ref(), Some(&expected_remembered));

                        let remembered_refs: BTreeSet<&str> = expected_remembered
                            .iter()
                            .map(String::as_str)
                            .collect();
                        let next_diff = compare(&remembered_refs, &new_refs);
                        let expected_reprompt: BTreeSet<&str> = effective_denied
                            .iter()
                            .copied()
                            .filter(|cls| new_refs.contains(cls))
                            .collect();
                        let actual_reprompt: BTreeSet<&str> = next_diff
                            .new_classes
                            .iter()
                            .map(String::as_str)
                            .collect();
                        prop_assert_eq!(actual_reprompt, expected_reprompt);
                    }
                    NoticeChoice::DontConnect => {}
                }
            }
        }
    }

    #[test]
    fn prop_uncomputable_notice_and_honesty_line_gating(
        world_name in "[a-zA-Z0-9_-]{1,24}",
        policy in arb_policy(),
    ) {
        let expected_honesty = (policy == "grant-on-use").then_some(GRANT_ON_USE_HONESTY_LINE);
        prop_assert_eq!(honesty_line_for_policy(&policy), expected_honesty);

        let notice = uncomputable_notice(&world_name, &policy);
        prop_assert_eq!(notice.world_name.as_str(), world_name.as_str());
        prop_assert!(notice.should_prompt());
        prop_assert!(notice.uncomputable);
        prop_assert_eq!(notice.grant_on_use, policy == "grant-on-use");
        prop_assert!(notice.server_side.is_empty());
        prop_assert!(notice.fetch_sources.is_empty());
        prop_assert!(notice.fetch_source_lines().is_empty());
        prop_assert_eq!(notice.client_side.len(), 1);
        if let Some(first) = notice.client_side.first() {
            prop_assert_eq!(first.class.as_str(), CLASS_UNKNOWN);
            prop_assert!(first.deniable);
            prop_assert!(first.load_bearing);
            let expected_msg = resolve_cap_class(CLASS_UNKNOWN)
                .message
                .unwrap_or(CLASS_UNKNOWN);
            prop_assert_eq!(first.message.as_str(), expected_msg);
        }

        let new_set: BTreeSet<String> = [CLASS_UNKNOWN.to_owned()].into_iter().collect();
        let deny_unknown: BTreeSet<&str> = [CLASS_UNKNOWN].into_iter().collect();
        for choice in [NoticeChoice::ConnectOnce, NoticeChoice::ConnectAndRemember] {
            let applied = apply_choice(choice, &notice, &new_set, &deny_unknown);
            prop_assert_eq!(
                applied,
                AppliedChoice {
                    connects: false,
                    remembered: None,
                    load_bearing_refusal: true,
                }
            );
        }
    }

    #[test]
    fn prop_fetch_source_lines_preserves_order_and_lifetime_format(
        sources in proptest::collection::vec(arb_fetch_source(), 0..=8),
        trigger_diff in any::<bool>(),
    ) {
        let accepted = CapBaseline::establish(
            "world-fetch",
            "release-1",
            [CLASS_CHAT_READ.to_owned()].into_iter().collect(),
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Accept,
            SAMPLE_AT,
        );
        let declared: BTreeSet<String> = if trigger_diff {
            ["chat.history", "http.fetch"]
                .into_iter()
                .map(ToOwned::to_owned)
                .collect()
        } else {
            ["chat.history"].into_iter().map(ToOwned::to_owned).collect()
        };
        let new_refs = message_set(&PROVIDER_REGISTRY, &declared, &BTreeSet::new());
        let diff = accepted.evaluate(&new_refs);
        let notice = notice_for_diff(
            "world-fetch",
            &PROVIDER_REGISTRY,
            &declared,
            &BTreeSet::new(),
            &BTreeSet::new(),
            &diff,
            &sources,
            "deny",
        );

        prop_assert_eq!(notice.should_prompt(), trigger_diff);
        prop_assert_eq!(&notice.fetch_sources, &sources);
        let lines = notice.fetch_source_lines();
        prop_assert_eq!(lines.len(), sources.len());
        for (source, line) in sources.iter().zip(lines.iter()) {
            let expected = match source.capture_lifetime_ms {
                Some(ms) => format!(
                    "{} (captured responses stay valid for {ms} ms)",
                    source.entry
                ),
                None => source.entry.clone(),
            };
            prop_assert_eq!(line, &expected);
        }
    }

    #[test]
    fn prop_grant_page_listing_orders_worlds_and_preserves_histories(
        world_entries in proptest::collection::vec(
            ("[a-z0-9]{1,8}", 1u8..64u8, any::<bool>()),
            1..=6,
        ),
    ) {
        let mut store = BaselineStore::new();
        let mut expected_ids = BTreeSet::new();

        for (raw_id, class_mask, revoke_first) in world_entries {
            let world_id = format!("world-{raw_id}");
            let classes = select_owned_from_mask(SAMPLE_CLASSES, class_mask);
            let mut record = CapBaseline::establish(
                &world_id,
                "release-a",
                classes.clone(),
                CAP_CLASS_TABLE_VERSION,
                BaselineHistoryKind::Accept,
                SAMPLE_AT,
            );
            if let Some(first_class) = revoke_first.then(|| classes.iter().next()).flatten() {
                record.revoke_class(first_class, SAMPLE_AT);
            }
            expected_ids.insert(world_id);
            store.insert(record);
        }

        let listing = grant_page_listing(&store);
        prop_assert_eq!(listing.len(), expected_ids.len());

        for pair in listing.windows(2) {
            if let [left, right] = pair {
                prop_assert!(left.world_id < right.world_id);
            }
        }

        for row in &listing {
            prop_assert_eq!(row.table_version, CAP_CLASS_TABLE_VERSION);
            prop_assert!(!row.history.is_empty());
            if let Some(first_entry) = row.history.first() {
                prop_assert_eq!(first_entry.kind, BaselineHistoryKind::Accept);
            }
            if let Some(stored) = store.get(&row.world_id) {
                prop_assert_eq!(&row.baseline_key, &stored.baseline_key);
                prop_assert_eq!(&row.history, &stored.history);
                prop_assert_eq!(row.current.len(), stored.message_set.len());
            }
            for line in &row.current {
                prop_assert!(line.deniable);
                prop_assert!(!line.load_bearing);
                let expected_msg = resolve_cap_class(&line.class)
                    .message
                    .unwrap_or(&line.class);
                prop_assert_eq!(line.message.as_str(), expected_msg);
            }
        }
    }
}
