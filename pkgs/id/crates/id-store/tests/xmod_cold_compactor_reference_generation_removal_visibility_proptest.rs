//! Cross-module property-based integration tests covering `cold_compactor`,
//! `reference_generation`, and `removal_visibility`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use proptest::prelude::*;

use id_store::cold_compactor::{
    ColdEvent, CompactionConfig, SubjectBloom, plan as plan_compaction,
};
use id_store::reference_generation::{
    CanonicalId, GenerationAuthority, GenerationError, GenerationPhase,
};
use id_store::removal_visibility::{
    ContentKind, HideDirective, MembershipState, RemovalVisibility, Visibility,
};

fn arb_cold_events() -> impl Strategy<Value = Vec<ColdEvent>> {
    prop::collection::vec(
        (
            "[a-z]{2,5}",
            "[a-z]{2,5}",
            "[a-z]{2,6}",
            "[a-z]{2,8}",
            1u64..64,
            128u64..4096,
            any::<u8>(),
        ),
        1..20,
    )
    .prop_map(|rows| {
        rows.into_iter()
            .map(
                |(tenant, graph, predicate, subject, seq, encoded_bytes, hbyte)| {
                    let mut hash = [0u8; 32];
                    hash[0] = hbyte;
                    hash[1..9].copy_from_slice(&seq.to_le_bytes());
                    ColdEvent {
                        tenant,
                        graph,
                        predicate,
                        subject,
                        seq,
                        encoded_bytes,
                        hash,
                    }
                },
            )
            .collect()
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_cold_compactor_bloom_roundtrip_and_permutation_invariance(
        events in arb_cold_events(),
        min_bytes in 256u64..2048,
        extra_target in 0u64..2048,
        extra_max in 0u64..4096,
    ) {
        let target_bytes = min_bytes.saturating_add(extra_target);
        let max_bytes = target_bytes.saturating_add(extra_max);
        let cfg = CompactionConfig {
            min_bytes,
            target_bytes,
            max_bytes,
        };
        prop_assert!(cfg.is_valid(), "assertion failed");

        let plan_fwd = plan_compaction(&events, &cfg);
        let mut reversed = events.clone();
        reversed.reverse();
        let plan_rev = plan_compaction(&reversed, &cfg);

        prop_assert_eq!(plan_fwd.manifest_digest(), plan_rev.manifest_digest());
        prop_assert_eq!(plan_fwd.total_events(), plan_rev.total_events());
        prop_assert_eq!(plan_fwd.total_bytes(), plan_rev.total_bytes());
        prop_assert_eq!(plan_fwd.duplicates_dropped, plan_rev.duplicates_dropped);
        prop_assert_eq!(plan_fwd.conflicts, plan_rev.conflicts);

        // SubjectBloom encode/decode round-trips losslessly and preserves zero false negatives.
        for seg in &plan_fwd.segments {
            let encoded = seg.subjects.encode();
            let decoded = SubjectBloom::decode(&encoded).unwrap();
            prop_assert_eq!(&decoded, &seg.subjects);
        }
        let mut all_subjects = SubjectBloom::with_expected_items(events.len().max(1));
        for ev in &events {
            all_subjects.insert(&ev.subject);
        }
        let rt = SubjectBloom::decode(&all_subjects.encode()).unwrap();
        for ev in &events {
            prop_assert!(rt.may_contain(&ev.subject), "assertion failed");
        }
    }

    #[test]
    fn prop_reference_generation_fence_resurrection_and_delayed_delete(
        content_byte in any::<u8>(),
        payload_byte in any::<u8>(),
        ref_byte in any::<u8>(),
        intent_byte in any::<u8>(),
        lease_byte in any::<u8>(),
        now_tick in 10u64..1000,
        grace_ticks in 1u64..500,
    ) {
        let canonical = CanonicalId {
            content_id: [content_byte; 32],
            payload_id: [payload_byte; 32],
        };
        let mut auth = GenerationAuthority::new();
        let key_g0 = auth.register(canonical).unwrap();
        prop_assert_eq!(key_g0.generation, 0);
        prop_assert!(auth.is_retrievable(&canonical), "assertion failed");

        // Open intent blocks fencing until committed or aborted.
        let intent = [intent_byte; 32];
        let reference = [ref_byte; 32];
        let lease = [lease_byte; 32];
        auth.open_intent(&canonical, intent).unwrap();
        prop_assert!(matches!(
            auth.fence_tombstone(&canonical, now_tick),
            Err(GenerationError::IntentsPending(_))
        ), "assertion failed");

        auth.commit_intent(&canonical, &intent, reference).unwrap();
        prop_assert!(matches!(
            auth.fence_tombstone(&canonical, now_tick),
            Err(GenerationError::StillReferenced(_))
        ), "assertion failed");
        prop_assert!(auth.remove_reference(&canonical, &reference).unwrap(), "assertion failed");

        // Active lease blocks fencing until expiry or explicit release.
        auth.acquire_lease(&canonical, lease, now_tick.saturating_add(5)).unwrap();
        prop_assert!(matches!(
            auth.fence_tombstone(&canonical, now_tick),
            Err(GenerationError::LeasesActive(_))
        ), "assertion failed");
        prop_assert!(auth.release_lease(&canonical, &lease).unwrap(), "assertion failed");

        // Atomic fence transitions g0 -> Tombstoned and blocks ordinary puts.
        let fence_g0 = auth.fence_tombstone(&canonical, now_tick).unwrap();
        prop_assert_eq!(auth.phase(&canonical, 0), Ok(Some(GenerationPhase::Tombstoned)));
        prop_assert!(!auth.is_retrievable(&canonical), "assertion failed");
        prop_assert!(matches!(
            auth.ordinary_put(&canonical),
            Err(GenerationError::Tombstoned { generation: 0 })
        ), "assertion failed");

        // Aborted resurrection burns generation 1; committed resurrection publishes generation 2.
        let key_g1_aborted = auth.begin_resurrection(&canonical).unwrap();
        prop_assert_eq!(key_g1_aborted.generation, 1);
        auth.abort_resurrection(&canonical).unwrap();
        let key_g2 = auth.begin_resurrection(&canonical).unwrap();
        prop_assert_eq!(key_g2.generation, 2);
        let committed_g2 = auth.commit_resurrection(&canonical).unwrap();
        prop_assert_eq!(committed_g2, key_g2);
        prop_assert_ne!(key_g0, key_g2);
        prop_assert!(auth.is_retrievable(&canonical), "assertion failed");

        // Delayed delete of g0 requires attestations and grace period, and never harms live g2.
        prop_assert!(matches!(
            auth.delete_object(&key_g0, &fence_g0, now_tick.saturating_add(grace_ticks), grace_ticks),
            Err(GenerationError::DeletionDisabled)
        ), "assertion failed");
        auth.attest_fence_proven();
        auth.attest_non_reuse_proven();
        prop_assert!(matches!(
            auth.delete_object(&key_g0, &fence_g0, now_tick.saturating_add(grace_ticks - 1), grace_ticks),
            Err(GenerationError::GraceNotElapsed { generation: 0, .. })
        ), "assertion failed");
        auth.delete_object(&key_g0, &fence_g0, now_tick.saturating_add(grace_ticks), grace_ticks)
            .unwrap();
        prop_assert_eq!(auth.phase(&canonical, 0), Ok(Some(GenerationPhase::Deleted)));
        prop_assert_eq!(auth.phase(&canonical, 2), Ok(Some(GenerationPhase::Live)));
        prop_assert!(auth.key_retrievable(&key_g2), "assertion failed");
        prop_assert!(!auth.key_retrievable(&key_g0), "assertion failed");
    }

    #[test]
    fn prop_removal_visibility_oracle_and_serde_roundtrip(
        content_id in "[a-z0-9_-]{1,16}",
        is_doc in any::<bool>(),
        concurrent_with_removal in any::<bool>(),
        voided in any::<bool>(),
        has_hide in any::<bool>(),
        issuer in "[a-z]{1,8}",
        reason in "[a-z ]{1,16}",
    ) {
        let kind = if is_doc { ContentKind::Document } else { ContentKind::Tag };
        let membership = if voided { MembershipState::Voided } else { MembershipState::Active };
        let hide = has_hide.then(|| HideDirective {
            issued_by: issuer,
            reason,
        });

        let kept = RemovalVisibility::kept(content_id.clone(), kind, membership);
        prop_assert!(kept.is_visible(), "assertion failed");
        prop_assert_eq!(kept.visibility(), Visibility::Visible);

        let record = RemovalVisibility {
            content_id,
            kind,
            concurrent_with_removal,
            membership,
            hide,
        };
        let expected = if concurrent_with_removal && has_hide {
            Visibility::Hidden
        } else {
            Visibility::Visible
        };
        prop_assert_eq!(record.visibility(), expected);
        prop_assert_eq!(record.is_visible(), expected == Visibility::Visible);

        let json = serde_json::to_string(&record).unwrap();
        let decoded: RemovalVisibility = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, record);
    }
}
