//! Additive property-based audit tests for `id_store::recommendation_object`.
//!
//! Covers parent/page envelope signing and verification, deterministic cursor
//! pagination, page immutability conflict detection, multi-tenant isolation,
//! legal-hold and comparison reference fences, TTL sweep boundaries, and input
//! validation bounds.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;
use id_store::recommendation_object::{
    Candidate, Cursor, HistoryRecord, MAX_PAGE_SIZE, ParentSpec, RecommendationError,
    RecommendationObjects, RecommendationSnapshot, RetentionClass, RetentionPolicy,
};
use proptest::prelude::*;

fn unique_candidates_strategy() -> impl Strategy<Value = Vec<Candidate>> {
    prop::collection::vec(
        ("[a-z0-9_-]{1,12}", 0_u64..10_000_u64, 0_u64..100_u64),
        0..=24,
    )
    .prop_map(|raw| {
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for (id, score_micros, arrival_sequence) in raw {
            if seen.insert(id.clone()) {
                out.push(Candidate {
                    id,
                    score_micros,
                    arrival_sequence,
                });
            }
        }
        out
    })
}

fn retention_class_strategy() -> impl Strategy<Value = RetentionClass> {
    prop_oneof![
        Just(RetentionClass::HotIntermediate),
        Just(RetentionClass::Comparison),
    ]
}

fn make_spec(
    tenant: &str,
    subject: &str,
    created_at: u64,
    cutoff_sequence: u64,
    page_size: u64,
    candidates: Vec<Candidate>,
    retention: RetentionClass,
) -> ParentSpec {
    ParentSpec {
        tenant: tenant.to_owned(),
        subject: subject.to_owned(),
        input_ref: String::from("history-input-ref"),
        algorithm: String::from("rank-v1"),
        model_version: String::from("model-2026-12"),
        created_at,
        cutoff_sequence,
        page_size,
        candidates,
        provenance: String::from("audit-proptest"),
        retention,
    }
}

fn expected_ranked(candidates: &[Candidate], cutoff: u64) -> Vec<Candidate> {
    let mut eligible: Vec<Candidate> = candidates
        .iter()
        .filter(|candidate| candidate.arrival_sequence <= cutoff)
        .cloned()
        .collect();
    eligible.sort_by(|left, right| {
        right
            .score_micros
            .cmp(&left.score_micros)
            .then_with(|| left.id.cmp(&right.id))
    });
    eligible
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn parent_sign_verify_round_trip_and_page_independence(
        tenant in "[a-z]{3,10}",
        subject in "[a-z0-9_-]{3,12}",
        created_at in 0_u64..1_000_000_u64,
        cutoff in 0_u64..=100_u64,
        page_size in 1_u64..=8_u64,
        candidates in unique_candidates_strategy(),
        retention in retention_class_strategy(),
        key_seed in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let dispatch = ProfileDispatch::default();
        let spec = make_spec(
            &tenant,
            &subject,
            created_at,
            cutoff,
            page_size,
            candidates,
            retention,
        );

        let Ok(signed) = RecommendationSnapshot::sign(spec.clone(), "signer-a", &key) else {
            return Err(TestCaseError::fail("valid ParentSpec failed to sign"));
        };
        let Ok(verified) = RecommendationSnapshot::verify(signed.envelope.clone(), &dispatch) else {
            return Err(TestCaseError::fail("signed parent envelope failed to verify"));
        };

        prop_assert_eq!(verified.id, signed.id);
        prop_assert_eq!(verified.spec, spec);

        let Ok(page) = signed.sign_page(signed.first_cursor(), "signer-a", &key) else {
            return Err(TestCaseError::fail("first page failed to sign"));
        };
        prop_assert_ne!(page.envelope_id, signed.id);
        prop_assert_eq!(page.parent, signed.id);
    }

    #[test]
    fn page_sign_verify_and_cursor_traversal_partitions_ranked(
        cutoff in 0_u64..=100_u64,
        page_size in 1_u64..=6_u64,
        candidates in unique_candidates_strategy(),
        key_seed in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let dispatch = ProfileDispatch::default();
        let expected = expected_ranked(&candidates, cutoff);
        let spec = make_spec(
            "tenant-alpha",
            "subject-1",
            1_000,
            cutoff,
            page_size,
            candidates,
            RetentionClass::HotIntermediate,
        );

        let Ok(snapshot) = RecommendationSnapshot::sign(spec, "signer-a", &key) else {
            return Err(TestCaseError::fail("parent sign failed"));
        };

        let mut store = RecommendationObjects::new(RetentionPolicy {
            hot_intermediate_ttl: 3_600,
            comparison_ttl: 86_400,
            history_ttl: 7_200,
        });
        let Ok(admitted_id) = store.admit_parent(snapshot.envelope.clone()) else {
            return Err(TestCaseError::fail("admit_parent failed"));
        };
        prop_assert_eq!(admitted_id, snapshot.id);
        prop_assert_eq!(store.admit_parent(snapshot.envelope.clone()), Ok(snapshot.id));

        let mut collected = Vec::new();
        let mut cursor = Some(snapshot.first_cursor());
        let mut pages_seen = 0_usize;

        while let Some(cur) = cursor {
            let Ok(page) = snapshot.sign_page(cur, "signer-a", &key) else {
                return Err(TestCaseError::fail("sign_page failed for valid cursor"));
            };
            let Ok(verified_page) = snapshot.verify_page(page.envelope.clone(), &dispatch) else {
                return Err(TestCaseError::fail("verify_page failed for signed page"));
            };
            prop_assert_eq!(verified_page.envelope_id, page.envelope_id);

            let Ok(admitted_page_id) = store.admit_page(page.envelope.clone()) else {
                return Err(TestCaseError::fail("admit_page failed"));
            };
            prop_assert_eq!(admitted_page_id, page.envelope_id);
            prop_assert_eq!(
                store.admit_page(page.envelope.clone()),
                Ok(page.envelope_id)
            );

            collected.extend(verified_page.content.entries.iter().cloned());
            pages_seen = pages_seen.saturating_add(1);
            cursor = verified_page.next_cursor();
        }

        prop_assert_eq!(collected, expected);
        prop_assert_eq!(store.page_count(&snapshot.id), pages_seen);
    }

    #[test]
    fn admit_page_detects_conflict_on_distinct_envelope_same_position(
        candidates in unique_candidates_strategy(),
        key_seed_a in any::<[u8; 32]>(),
        key_seed_b in any::<[u8; 32]>(),
    ) {
        prop_assume!(key_seed_a != key_seed_b);

        let key_a = SigningKey::from_bytes(&key_seed_a);
        let key_b = SigningKey::from_bytes(&key_seed_b);
        let spec = make_spec(
            "tenant-conflict",
            "subject-c",
            500,
            100,
            4,
            candidates,
            RetentionClass::HotIntermediate,
        );

        let Ok(snapshot) = RecommendationSnapshot::sign(spec, "signer-a", &key_a) else {
            return Err(TestCaseError::fail("parent sign failed"));
        };
        let Ok(page_a) = snapshot.sign_page(snapshot.first_cursor(), "signer-a", &key_a) else {
            return Err(TestCaseError::fail("page_a sign failed"));
        };
        let Ok(page_b) = snapshot.sign_page(snapshot.first_cursor(), "signer-b", &key_b) else {
            return Err(TestCaseError::fail("page_b sign failed"));
        };
        prop_assert_ne!(page_a.envelope_id, page_b.envelope_id);

        let mut store = RecommendationObjects::new(RetentionPolicy {
            hot_intermediate_ttl: 600,
            comparison_ttl: 3_600,
            history_ttl: 3_600,
        });
        let Ok(_) = store.admit_parent(snapshot.envelope.clone()) else {
            return Err(TestCaseError::fail("admit_parent failed"));
        };
        let Ok(_) = store.admit_page(page_a.envelope.clone()) else {
            return Err(TestCaseError::fail("admit_page page_a failed"));
        };
        prop_assert_eq!(
            store.admit_page(page_b.envelope),
            Err(RecommendationError::Conflict)
        );
    }

    #[test]
    fn tenant_isolation_blocks_cross_tenant_operations(
        tenant_a in "[a-z]{3,8}",
        tenant_b in "[a-z]{3,8}",
        candidates in unique_candidates_strategy(),
        key_seed in any::<[u8; 32]>(),
    ) {
        prop_assume!(tenant_a != tenant_b);

        let key = SigningKey::from_bytes(&key_seed);
        let spec = make_spec(
            &tenant_a,
            "subject-iso",
            100,
            100,
            5,
            candidates,
            RetentionClass::Comparison,
        );
        let Ok(snapshot) = RecommendationSnapshot::sign(spec, "signer-a", &key) else {
            return Err(TestCaseError::fail("parent sign failed"));
        };
        let Ok(page) = snapshot.sign_page(snapshot.first_cursor(), "signer-a", &key) else {
            return Err(TestCaseError::fail("page sign failed"));
        };

        let mut store = RecommendationObjects::new(RetentionPolicy {
            hot_intermediate_ttl: 60,
            comparison_ttl: 300,
            history_ttl: 300,
        });
        let Ok(id) = store.admit_parent(snapshot.envelope) else {
            return Err(TestCaseError::fail("admit_parent failed"));
        };
        let Ok(_) = store.admit_page(page.envelope) else {
            return Err(TestCaseError::fail("admit_page failed"));
        };
        store.record_history(
            "hist-1",
            HistoryRecord {
                tenant: tenant_a.clone(),
                input_ref: String::from("input-1"),
                created_at: 100,
            },
        );

        prop_assert_eq!(
            store.snapshot(&tenant_b, &id),
            Err(RecommendationError::Unauthorized)
        );
        prop_assert_eq!(
            store.page(&tenant_b, Cursor { parent: id, position: 0 }),
            Err(RecommendationError::Unauthorized)
        );
        prop_assert_eq!(
            store.set_legal_hold(&tenant_b, &id, true),
            Err(RecommendationError::Unauthorized)
        );
        prop_assert_eq!(
            store.compare(&tenant_b, &id, &id),
            Err(RecommendationError::Unauthorized)
        );
        prop_assert_eq!(
            store.delete(&tenant_b, &id),
            Err(RecommendationError::Unauthorized)
        );
        prop_assert_eq!(
            store.history(&tenant_b, "hist-1"),
            Err(RecommendationError::Unauthorized)
        );
        prop_assert_eq!(
            store.delete_history(&tenant_b, "hist-1"),
            Err(RecommendationError::Unauthorized)
        );
        prop_assert!(store.snapshot(&tenant_a, &id).is_ok());
        prop_assert!(store.history(&tenant_a, "hist-1").is_ok());
    }

    #[test]
    fn legal_hold_and_comparison_fence_block_delete_and_sweep(
        candidates in unique_candidates_strategy(),
        key_seed in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let spec_before = make_spec(
            "tenant-fence",
            "subject-f",
            10,
            100,
            4,
            candidates.clone(),
            RetentionClass::HotIntermediate,
        );
        let spec_after = make_spec(
            "tenant-fence",
            "subject-f",
            20,
            100,
            4,
            candidates,
            RetentionClass::Comparison,
        );

        let Ok(snap_a) = RecommendationSnapshot::sign(spec_before, "signer-a", &key) else {
            return Err(TestCaseError::fail("snap_a sign failed"));
        };
        let Ok(snap_b) = RecommendationSnapshot::sign(spec_after, "signer-a", &key) else {
            return Err(TestCaseError::fail("snap_b sign failed"));
        };
        let Ok(page_a) = snap_a.sign_page(snap_a.first_cursor(), "signer-a", &key) else {
            return Err(TestCaseError::fail("page_a sign failed"));
        };

        let mut store = RecommendationObjects::new(RetentionPolicy {
            hot_intermediate_ttl: 5,
            comparison_ttl: 10,
            history_ttl: 1_000,
        });
        let Ok(id_a) = store.admit_parent(snap_a.envelope) else {
            return Err(TestCaseError::fail("admit snap_a failed"));
        };
        let Ok(id_b) = store.admit_parent(snap_b.envelope) else {
            return Err(TestCaseError::fail("admit snap_b failed"));
        };
        let Ok(_) = store.admit_page(page_a.envelope) else {
            return Err(TestCaseError::fail("admit page_a failed"));
        };
        store.record_history(
            "hist-fence",
            HistoryRecord {
                tenant: String::from("tenant-fence"),
                input_ref: String::from("history-input-ref"),
                created_at: 10,
            },
        );

        let Ok(()) = store.set_legal_hold("tenant-fence", &id_a, true) else {
            return Err(TestCaseError::fail("set_legal_hold failed"));
        };
        let Ok(cmp) = store.compare("tenant-fence", &id_a, &id_b) else {
            return Err(TestCaseError::fail("compare failed"));
        };

        prop_assert_eq!(
            store.delete("tenant-fence", &id_a),
            Err(RecommendationError::LegalHold)
        );
        prop_assert_eq!(
            store.delete("tenant-fence", &id_b),
            Err(RecommendationError::Referenced)
        );

        let sweep_held = store.sweep(500);
        prop_assert!(sweep_held.snapshots.is_empty());
        prop_assert_eq!(store.snapshot_count(), 2);
        prop_assert_eq!(store.page_count(&id_a), 1);

        let Ok(()) = store.set_legal_hold("tenant-fence", &id_a, false) else {
            return Err(TestCaseError::fail("release legal hold failed"));
        };
        prop_assert_eq!(
            store.delete("tenant-fence", &id_a),
            Err(RecommendationError::Referenced)
        );
        prop_assert!(store.release_comparison(&cmp));
        prop_assert!(!store.release_comparison(&cmp));

        let Ok(removed_pages) = store.delete("tenant-fence", &id_a) else {
            return Err(TestCaseError::fail("delete after releasing fences failed"));
        };
        prop_assert_eq!(removed_pages, 1);
        prop_assert_eq!(store.page_count(&id_a), 0);
        prop_assert!(store.history("tenant-fence", "hist-fence").is_ok());
    }

    #[test]
    fn sweep_respects_per_class_ttl_boundary_and_history_independence(
        created_at in 0_u64..100_000_u64,
        hot_ttl in 1_u64..10_000_u64,
        comp_ttl in 1_u64..10_000_u64,
        history_extra in 1_u64..10_000_u64,
        retention in retention_class_strategy(),
        key_seed in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let policy = RetentionPolicy {
            hot_intermediate_ttl: hot_ttl,
            comparison_ttl: comp_ttl,
            history_ttl: hot_ttl.max(comp_ttl).saturating_add(history_extra),
        };
        let ttl = policy.ttl(retention);
        let deadline = created_at.saturating_add(ttl);

        let spec = make_spec(
            "tenant-ttl",
            "subject-ttl",
            created_at,
            50,
            2,
            vec![Candidate {
                id: String::from("c1"),
                score_micros: 100,
                arrival_sequence: 10,
            }],
            retention,
        );
        let Ok(snap) = RecommendationSnapshot::sign(spec, "signer-a", &key) else {
            return Err(TestCaseError::fail("sign failed"));
        };
        let Ok(page) = snap.sign_page(snap.first_cursor(), "signer-a", &key) else {
            return Err(TestCaseError::fail("page sign failed"));
        };

        let mut store = RecommendationObjects::new(policy);
        let Ok(id) = store.admit_parent(snap.envelope) else {
            return Err(TestCaseError::fail("admit_parent failed"));
        };
        let Ok(_) = store.admit_page(page.envelope) else {
            return Err(TestCaseError::fail("admit_page failed"));
        };
        store.record_history(
            "hist-ttl",
            HistoryRecord {
                tenant: String::from("tenant-ttl"),
                input_ref: String::from("history-input-ref"),
                created_at,
            },
        );

        let before = store.sweep(deadline.saturating_sub(1));
        prop_assert!(before.snapshots.is_empty());
        prop_assert_eq!(before.pages, 0);
        prop_assert_eq!(before.history, 0);
        prop_assert_eq!(store.snapshot_count(), 1);

        let at_deadline = store.sweep(deadline);
        prop_assert_eq!(at_deadline.snapshots, vec![id]);
        prop_assert_eq!(at_deadline.pages, 1);
        prop_assert_eq!(at_deadline.history, 0);
        prop_assert_eq!(store.snapshot_count(), 0);
        prop_assert_eq!(store.page_count(&id), 0);
        prop_assert!(store.history("tenant-ttl", "hist-ttl").is_ok());
    }

    #[test]
    fn duplicate_candidates_and_invalid_bounds_rejected_before_signing(
        dup_id in "[a-z0-9_-]{1,10}",
        score_a in 0_u64..10_000_u64,
        score_b in 0_u64..10_000_u64,
        oversized_delta in 1_u64..1_000_u64,
        key_seed in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);

        let dup_spec = make_spec(
            "tenant-dup",
            "subject-dup",
            1,
            10,
            2,
            vec![
                Candidate {
                    id: dup_id.clone(),
                    score_micros: score_a,
                    arrival_sequence: 1,
                },
                Candidate {
                    id: dup_id,
                    score_micros: score_b,
                    arrival_sequence: 2,
                },
            ],
            RetentionClass::HotIntermediate,
        );
        prop_assert_eq!(
            RecommendationSnapshot::sign(dup_spec, "signer-a", &key),
            Err(RecommendationError::DuplicateCandidate)
        );

        let empty_tenant = make_spec(
            "",
            "subject-empty",
            1,
            10,
            2,
            Vec::new(),
            RetentionClass::HotIntermediate,
        );
        prop_assert!(matches!(
            RecommendationSnapshot::sign(empty_tenant, "signer-a", &key),
            Err(RecommendationError::Malformed(_))
        ));

        let zero_page = make_spec(
            "tenant-zero",
            "subject-zero",
            1,
            10,
            0,
            Vec::new(),
            RetentionClass::HotIntermediate,
        );
        prop_assert!(matches!(
            RecommendationSnapshot::sign(zero_page, "signer-a", &key),
            Err(RecommendationError::Malformed(_))
        ));

        let over_page = make_spec(
            "tenant-over",
            "subject-over",
            1,
            10,
            MAX_PAGE_SIZE.saturating_add(oversized_delta),
            Vec::new(),
            RetentionClass::HotIntermediate,
        );
        prop_assert!(matches!(
            RecommendationSnapshot::sign(over_page, "signer-a", &key),
            Err(RecommendationError::Malformed(_))
        ));
    }
}
