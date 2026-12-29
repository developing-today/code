//! Cross-module property-based invariants for `owner_review`, `cap_notice`,
//! and `cap_disclosure`
//! (Run 67, 2026-12-25T01:07:17Z, Refs #20785, Refs #4403).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::cap_disclosure::{
    BoundCapabilityScan, CapabilityDisclosure, DisclosureError, ReleaseAuditTarget,
    ReleaseCapabilityDisclosure, ReleaseDisclosureError,
};
use id_caps::cap_notice::{
    GRANT_ON_USE_HONESTY_LINE, NoticeChoice, apply_choice, honesty_line_for_policy,
    uncomputable_notice,
};
use id_caps::owner_review::{DEFAULT_REVIEW_TTL_SECS, ReviewError, ReviewQueue, short_key};
use id_caps::used_caps::UsedCaps;
use proptest::prelude::*;

fn arb_known_caps() -> impl Strategy<Value = BTreeSet<String>> {
    prop::sample::subsequence(
        vec![
            "Ui",
            "Line",
            "RocJson",
            "RocText",
            "time.now",
            "records.read",
        ],
        0..=6,
    )
    .prop_map(|v| v.into_iter().map(str::to_owned).collect())
}

proptest! {
    #[test]
    fn owner_review_queue_short_key_format_and_empty_queue_fail_closed(
        agent_key in any::<[u8; 32]>(),
        req_id in 0u64..10_000u64,
        ttl in 1u64..=DEFAULT_REVIEW_TTL_SECS,
        now in 0u64..1_000_000u64,
    ) {
        let sk = short_key(&agent_key);
        prop_assert!(!sk.is_empty());
        prop_assert!(sk.bytes().all(|b| b.is_ascii_hexdigit()));
        prop_assert_eq!(sk, short_key(&agent_key));

        let mut queue = ReviewQueue::new(ttl);
        prop_assert!(queue.pending().is_empty());
        prop_assert!(queue.request(req_id).is_none());
        prop_assert!(queue.expire(now).is_empty());
        // Denying an unknown request fails closed without adding resolutions.
        let err = queue.deny(req_id, "owner-a", now);
        prop_assert!(matches!(err, Err(ReviewError::NotPending { .. })), "expected NotPending");
        prop_assert!(queue.resolutions().is_empty());
    }

    #[test]
    fn cap_notice_uncomputable_always_prompts_and_choices_never_silently_upgrade(
        world_name in "[a-z][a-z0-9_-]{2,14}",
        policy in prop::sample::select(vec!["grant-on-use", "ask", "deny", "explicit"]),
        new_msgs in prop::collection::btree_set("[a-z]{3,10}", 1..=5),
    ) {
        let notice = uncomputable_notice(&world_name, policy);
        prop_assert!(notice.uncomputable);
        prop_assert!(notice.should_prompt());
        prop_assert_eq!(
            notice.grant_on_use,
            honesty_line_for_policy(policy) == Some(GRANT_ON_USE_HONESTY_LINE)
        );
        prop_assert!(notice.fetch_source_lines().is_empty());

        let empty_denied: BTreeSet<&str> = BTreeSet::new();
        // DontConnect never connects and never mutates the baseline.
        let dc = apply_choice(NoticeChoice::DontConnect, &notice, &new_msgs, &empty_denied);
        prop_assert!(!dc.connects);
        prop_assert_eq!(dc.remembered, None);
        prop_assert!(!dc.load_bearing_refusal);

        // ConnectOnce connects without re-baselining.
        let once = apply_choice(NoticeChoice::ConnectOnce, &notice, &new_msgs, &empty_denied);
        prop_assert!(once.connects);
        prop_assert_eq!(once.remembered, None);

        // Denying the load-bearing uncomputable class refuses connection fail-closed.
        let deniable: BTreeSet<&str> = notice.deniable_classes();
        prop_assert!(!deniable.is_empty());
        let refused = apply_choice(NoticeChoice::ConnectAndRemember, &notice, &new_msgs, &deniable);
        prop_assert!(!refused.connects);
        prop_assert!(refused.load_bearing_refusal);
        prop_assert_eq!(refused.remembered, None);
    }

    #[test]
    fn cap_disclosure_and_release_binding_enforce_target_match_and_unknown_rejection(
        requested in arb_known_caps(),
        used in arb_known_caps(),
        release1 in any::<[u8; 32]>(),
        release2 in any::<[u8; 32]>(),
        program in any::<[u8; 32]>(),
        analyzer in any::<[u8; 32]>(),
        partial in any::<bool>(),
    ) {
        prop_assume!(release1 != release2);

        // Missing scan stays unknown, never certified-empty.
        let no_scan = CapabilityDisclosure::from_scan(requested.clone(), None)
            .expect("known requested caps valid");
        prop_assert!(no_scan.is_unknown());
        prop_assert!(!no_scan.is_certified());
        prop_assert_eq!(no_scan.certified_used(), None);
        prop_assert_eq!(no_scan.requested_caps(), &requested);

        // Unknown requested capability fails closed with DisclosureError::UnknownRequested.
        let mut with_unknown = requested.clone();
        with_unknown.insert("nonexistent.cap.xyz".to_owned());
        let bad = CapabilityDisclosure::from_scan(with_unknown, None);
        prop_assert!(matches!(bad, Err(DisclosureError::UnknownRequested(_))));

        // Uncertified UsedCaps stays NotCertified and bound scan rejects mismatched target.
        let uc = UsedCaps::new(
            used,
            false,
            BTreeSet::from(["main".to_owned()]),
            partial,
            BTreeSet::new(),
        )
        .expect("uncertified scan");
        let target = ReleaseAuditTarget {
            release: release1,
            program,
        };
        let wrong_target = ReleaseAuditTarget {
            release: release2,
            program,
        };
        let mismatched = ReleaseCapabilityDisclosure::from_bound_scan(
            target,
            requested.clone(),
            Some(BoundCapabilityScan {
                target: wrong_target,
                analyzer,
                used: &uc,
            }),
        );
        prop_assert_eq!(mismatched, Err(ReleaseDisclosureError::TargetMismatch));

        let bound = ReleaseCapabilityDisclosure::from_bound_scan(
            target,
            requested,
            Some(BoundCapabilityScan {
                target,
                analyzer,
                used: &uc,
            }),
        )
        .expect("matching target succeeds");
        prop_assert_eq!(bound.format_name(), "id.release-capability-audit.v1");
        prop_assert!(!bound.disclosure().is_certified());
        prop_assert!(bound.analyzer_blake3().is_some());
    }
}
