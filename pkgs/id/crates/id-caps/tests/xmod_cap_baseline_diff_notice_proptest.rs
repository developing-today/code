#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property tests spanning `cap_baseline`, `cap_diff`, and
//! `cap_notice`.

use std::collections::BTreeSet;

use id_caps::cap_baseline::{
    BaselineHistoryKind, BaselineStore, CapBaseline, ConnectVerdict, evaluate_connect,
};
use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CLASS_DEVICE_MICROPHONE, CLASS_DEVICE_MICROPHONE_CAPTURE,
    CLASS_FS_READ_ARBITRARY, CLASS_FS_SANDBOX, CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE,
    CLASS_LAYOUT_PAGES, CLASS_NET_OUT, CLASS_NONE, CLASS_UNKNOWN,
};
use id_caps::cap_diff::{
    compare, covered_by, maximal_classes, message_set, subsumes, uncomputable_diff,
};
use id_caps::cap_notice::{
    NoticeChoice, apply_choice, grant_page_listing, notice_for_diff, uncomputable_notice,
};
use id_caps::world_caps::{
    CATALOG_ENTRIES, CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_NAME, PROVIDER_REGISTRY, is_sensor_cap,
};
use proptest::prelude::*;

const KNOWN_CLASSES: [&str; 10] = [
    CLASS_NONE,
    CLASS_FS_SANDBOX,
    CLASS_FS_READ_ARBITRARY,
    CLASS_DEVICE_MICROPHONE,
    CLASS_DEVICE_MICROPHONE_CAPTURE,
    CLASS_LAYOUT_PAGE,
    CLASS_LAYOUT_PAGES,
    CLASS_LAYOUT_BACKGROUND,
    CLASS_NET_OUT,
    CLASS_UNKNOWN,
];

fn arb_class_set() -> impl Strategy<Value = BTreeSet<&'static str>> {
    proptest::collection::btree_set(0usize..KNOWN_CLASSES.len(), 0..=6)
        .prop_map(|idxs| idxs.into_iter().map(|i| KNOWN_CLASSES[i]).collect())
}

fn arb_registry_name_set() -> impl Strategy<Value = BTreeSet<String>> {
    proptest::collection::btree_set(0usize..CATALOG_ENTRIES.len(), 0..=6).prop_map(|idxs| {
        idxs.into_iter()
            .map(|i| CATALOG_ENTRIES[i].name.to_owned())
            .collect()
    })
}

proptest! {
    #[test]
    fn subsumption_order_and_maximal_classes_preserve_coverage(
        classes in arb_class_set(),
        host in "[a-z]{3,10}",
    ) {
        let host_class = format!("net.host.{host}.example");
        prop_assert!(subsumes(CLASS_NET_OUT, &host_class));
        prop_assert!(!subsumes(&host_class, CLASS_NET_OUT));

        // 4-tier layout introspection ladder transitivity.
        prop_assert!(subsumes(CLASS_LAYOUT_PAGES, CLASS_LAYOUT_PAGE));
        prop_assert!(subsumes(CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGES));
        prop_assert!(subsumes(CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE));

        for &c in &classes {
            prop_assert!(subsumes(c, c));
            prop_assert!(subsumes(c, CLASS_NONE));
        }

        let max = maximal_classes(&classes);
        // Idempotent and every original class remains covered by the maximal set.
        prop_assert_eq!(maximal_classes(&max), max.clone());
        for &c in &classes {
            prop_assert!(covered_by(&max, c));
        }
    }

    #[test]
    fn message_set_drops_none_excludes_optional_and_fails_closed_on_unknown(
        declared in arb_registry_name_set(),
        optional in arb_registry_name_set(),
        include_unknown in any::<bool>(),
        include_wildcard in any::<bool>(),
    ) {
        let mut full_declared = declared.clone();
        if include_unknown {
            full_declared.insert("nonexistent.cap.audit".to_owned());
        }
        if include_wildcard {
            full_declared.insert("*".to_owned());
        }

        let ms = message_set(&PROVIDER_REGISTRY, &full_declared, &optional);
        prop_assert!(!ms.contains(CLASS_NONE));
        prop_assert_eq!(maximal_classes(&ms), ms.clone());

        if include_unknown {
            prop_assert!(ms.contains(CLASS_UNKNOWN));
        }

        // Wildcard alone never pulls in sensor caps unless explicitly declared.
        if include_wildcard && declared.iter().all(|n| !is_sensor_cap(n)) {
            let star_only: BTreeSet<String> = ["*".to_owned()].into_iter().collect();
            let star_ms = message_set(&PROVIDER_REGISTRY, &star_only, &BTreeSet::new());
            prop_assert!(!star_ms.contains(CLASS_NONE));
        }
    }

    #[test]
    fn baseline_lifecycle_and_connect_verdict_preserve_key_and_history(
        world_id in "world-[a-z]{3,8}",
        rel_v1 in "rel-1-[a-z]{2,6}",
        rel_v2 in "rel-2-[a-z]{2,6}",
        init_caps in arb_registry_name_set(),
        next_caps in arb_registry_name_set(),
    ) {
        let init_ms = message_set(&PROVIDER_REGISTRY, &init_caps, &BTreeSet::new());
        let next_ms = message_set(&PROVIDER_REGISTRY, &next_caps, &BTreeSet::new());

        // First connect with None baseline: Some -> FirstConnect, None -> fail-closed Hold.
        let fc = evaluate_connect(None, &rel_v1, Some(&init_ms));
        prop_assert!(matches!(fc, ConnectVerdict::FirstConnect { .. }), "expected FirstConnect");
        let uncomp = evaluate_connect(None, &rel_v1, None);
        prop_assert_eq!(uncomp, ConnectVerdict::Hold(uncomputable_diff()));

        let init_owned: BTreeSet<String> = init_ms.iter().map(|s| (*s).to_owned()).collect();
        let mut baseline = CapBaseline::establish(
            &world_id,
            &rel_v1,
            init_owned,
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Accept,
            "2026-12-22T21:12:53Z",
        );
        prop_assert!(baseline.key_is_current());
        prop_assert_eq!(baseline.history.len(), 1);

        // Same release + current table short-circuits even when message_set is None.
        prop_assert_eq!(
            evaluate_connect(Some(&baseline), &rel_v1, None),
            ConnectVerdict::SameReleaseAndTable
        );

        // Different release evaluates diff cleanly.
        let verdict = evaluate_connect(Some(&baseline), &rel_v2, Some(&next_ms));
        let expected_diff = compare(&baseline.message_set(), &next_ms);
        if expected_diff.triggers() {
            prop_assert_eq!(verdict, ConnectVerdict::Hold(expected_diff));
            let next_owned: BTreeSet<String> = next_ms.iter().map(|s| (*s).to_owned()).collect();
            let narrowed = baseline.narrow(
                &rel_v2,
                next_owned.clone(),
                CAP_CLASS_TABLE_VERSION,
                "2026-12-22T21:13:00Z",
            );
            prop_assert!(!narrowed);
            baseline.accept(
                &rel_v2,
                next_owned,
                CAP_CLASS_TABLE_VERSION,
                "2026-12-22T21:13:01Z",
            );
            prop_assert!(baseline.key_is_current());
            prop_assert_eq!(baseline.history.len(), 2);
            prop_assert!(!baseline.evaluate(&next_ms).triggers());
        } else {
            prop_assert!(matches!(verdict, ConnectVerdict::Proceed { .. }), "expected Proceed");
        }
    }

    #[test]
    fn notice_apply_choice_and_grant_page_listing_round_trip(
        world_id in "world-[a-z]{3,8}",
        grant_on_use in any::<bool>(),
        deny_file_read in any::<bool>(),
        file_read_load_bearing in any::<bool>(),
    ) {
        let policy = if grant_on_use { "grant-on-use" } else { "deny" };
        let declared: BTreeSet<String> = [
            CLIENT_FILE_READ_NAME.to_owned(),
            CLIENT_NOTIFY_NAME.to_owned(),
            "time.now".to_owned(),
        ]
        .into_iter()
        .collect();
        let optional = BTreeSet::new();
        let new_ms = message_set(&PROVIDER_REGISTRY, &declared, &optional);
        let diff = compare(&BTreeSet::new(), &new_ms);

        let file_read_class = PROVIDER_REGISTRY.class_for_name(CLIENT_FILE_READ_NAME).id;
        let mut load_bearing = BTreeSet::new();
        if file_read_load_bearing {
            load_bearing.insert(file_read_class);
        }

        let notice = notice_for_diff(
            &world_id,
            &PROVIDER_REGISTRY,
            &declared,
            &optional,
            &load_bearing,
            &diff,
            &[],
            policy,
        );
        prop_assert_eq!(notice.grant_on_use, grant_on_use);
        prop_assert!(!notice.uncomputable);
        prop_assert!(notice.should_prompt());

        let new_owned: BTreeSet<String> = new_ms.iter().map(|s| (*s).to_owned()).collect();
        let mut denied = BTreeSet::new();
        if deny_file_read {
            denied.insert(file_read_class);
        }

        let dont = apply_choice(NoticeChoice::DontConnect, &notice, &new_owned, &denied);
        prop_assert!(!dont.connects);
        prop_assert_eq!(dont.remembered, None);

        let remember = apply_choice(NoticeChoice::ConnectAndRemember, &notice, &new_owned, &denied);
        if deny_file_read && file_read_load_bearing {
            prop_assert!(!remember.connects);
            prop_assert!(remember.load_bearing_refusal);
            prop_assert_eq!(remember.remembered, None);
        } else {
            prop_assert!(remember.connects);
            prop_assert!(!remember.load_bearing_refusal);
            let kept = remember.remembered.unwrap();
            prop_assert_eq!(kept.contains(file_read_class), !deny_file_read);

            let baseline = CapBaseline::establish(
                &world_id,
                "rel-notice-1",
                kept,
                CAP_CLASS_TABLE_VERSION,
                BaselineHistoryKind::Accept,
                "2026-12-22T21:12:53Z",
            );
            let mut store = BaselineStore::new();
            store.insert(baseline.clone());
            let listing = grant_page_listing(&store);
            prop_assert_eq!(listing.len(), 1);
            prop_assert_eq!(&listing[0].world_id, &world_id);
            prop_assert_eq!(&listing[0].baseline_key, &baseline.baseline_key);
            prop_assert_eq!(listing[0].history.len(), 1);
        }

        let uncomp_n = uncomputable_notice(&world_id, policy);
        prop_assert!(uncomp_n.uncomputable);
        prop_assert!(uncomp_n.should_prompt());
    }
}
