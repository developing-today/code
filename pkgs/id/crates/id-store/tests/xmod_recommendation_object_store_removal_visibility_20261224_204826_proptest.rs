//! Cross-module property-based tests for `recommendation_object`,
//! `recommendation_store`, and `removal_visibility` in `id-store`.
//!
//! Covers:
//! 1. `RemovalVisibility` truth-table invariants (keep-by-default, explicit
//!    hide-only hiding, membership voidness independence, JSON round-trip).
//! 2. `recommendation_object` deterministic ranking, cutoff filtering,
//!    multi-page cursor traversal, and invalid page position rejection.
//! 3. `RecommendationObjects` tenant isolation, legal-hold protection,
//!    comparison reference protection, and TTL sweep boundaries.
//! 4. `RecommendationStore<MemoryBackend>` persistence, idempotency,
//!    optimistic-concurrency generation checks, and `before_after` rank diffs.
//! 5. Cross-module `RemovalVisibility` filtering over `RecommendationStore`
//!    persisted pages.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_store::recommendation_object::{
    Candidate, Cursor, ParentSpec, RecommendationError, RecommendationObjects,
    RecommendationSnapshot, RetentionClass, RetentionPolicy, page_at, ranked,
};
use id_store::recommendation_store::{
    IdempotencyKey, MemoryBackend, Principal, RecommendationStore, StoreError,
};
use id_store::removal_visibility::{
    ContentKind, HideDirective, MembershipState, RemovalVisibility, Visibility,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn content_kind_strategy() -> impl Strategy<Value = ContentKind> {
    prop_oneof![Just(ContentKind::Document), Just(ContentKind::Tag)]
}

fn membership_strategy() -> impl Strategy<Value = MembershipState> {
    prop_oneof![Just(MembershipState::Active), Just(MembershipState::Voided)]
}

fn retention_class_strategy() -> impl Strategy<Value = RetentionClass> {
    prop_oneof![
        Just(RetentionClass::HotIntermediate),
        Just(RetentionClass::Comparison),
    ]
}

fn hide_directive_strategy() -> impl Strategy<Value = Option<HideDirective>> {
    prop::option::of(
        ("[a-z0-9_-]{1,12}", "[a-z0-9 _-]{1,24}")
            .prop_map(|(issued_by, reason)| HideDirective { issued_by, reason }),
    )
}

fn unique_candidates_strategy(max_len: usize) -> impl Strategy<Value = Vec<Candidate>> {
    prop::collection::vec(
        ("[a-z0-9_-]{1,10}", 0_u64..10_000_u64, 0_u64..64_u64),
        0..=max_len,
    )
    .prop_map(|raw| {
        let mut seen = BTreeSet::new();
        let mut out = Vec::with_capacity(raw.len());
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

fn make_parent_spec(
    tenant: &str,
    created_at: u64,
    cutoff_sequence: u64,
    page_size: u64,
    candidates: Vec<Candidate>,
    retention: RetentionClass,
) -> ParentSpec {
    ParentSpec {
        tenant: tenant.to_owned(),
        subject: "subject-alpha".to_owned(),
        input_ref: "history:ref-1".to_owned(),
        algorithm: "score-desc-id-asc-v1".to_owned(),
        model_version: "model-v1".to_owned(),
        created_at,
        cutoff_sequence,
        page_size,
        candidates,
        provenance: "ranker@audit-node".to_owned(),
        retention,
    }
}

fn sign_all_pages(
    snap: &RecommendationSnapshot,
    signer_id: &str,
    key: &SigningKey,
) -> Result<Vec<id_store::recommendation_object::RecommendationPage>, RecommendationError> {
    let mut pages = Vec::new();
    let mut cursor = Some(snap.first_cursor());
    while let Some(cur) = cursor {
        let page = snap.sign_page(cur, signer_id, key)?;
        cursor = page.next_cursor();
        pages.push(page);
    }
    Ok(pages)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn removal_visibility_truth_table_and_json_roundtrip(
        content_id in "[a-z0-9_-]{1,16}",
        kind in content_kind_strategy(),
        concurrent_with_removal in any::<bool>(),
        membership in membership_strategy(),
        hide in hide_directive_strategy(),
    ) {
        let record = RemovalVisibility {
            content_id: content_id.clone(),
            kind,
            concurrent_with_removal,
            membership,
            hide: hide.clone(),
        };

        let expected = if concurrent_with_removal && hide.is_some() {
            Visibility::Hidden
        } else {
            Visibility::Visible
        };
        prop_assert_eq!(record.visibility(), expected);
        prop_assert_eq!(record.is_visible(), expected == Visibility::Visible);

        let kept = RemovalVisibility::kept(content_id, kind, membership);
        prop_assert!(kept.concurrent_with_removal);
        prop_assert!(kept.hide.is_none());
        prop_assert_eq!(kept.visibility(), Visibility::Visible);
        prop_assert!(kept.is_visible());

        let encoded = serde_json::to_string(&record)
            .map_err(|err| TestCaseError::fail(format!("json encode failed: {err}")))?;
        let decoded: RemovalVisibility = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("json decode failed: {err}")))?;
        prop_assert_eq!(decoded, record);
    }

    #[test]
    fn recommendation_pagination_covers_ranked_candidates_and_rejects_bad_positions(
        candidates in unique_candidates_strategy(24),
        cutoff in 0_u64..=64_u64,
        page_size in 1_u64..=6_u64,
        retention in retention_class_strategy(),
        key_seed in 1_u8..=250_u8,
    ) {
        let expected_ranked = ranked(&candidates, cutoff);
        for item in &expected_ranked {
            prop_assert!(item.arrival_sequence <= cutoff);
        }
        for pair in expected_ranked.windows(2) {
            let (left, right) = (&pair[0], &pair[1]);
            prop_assert!(
                left.score_micros > right.score_micros
                    || (left.score_micros == right.score_micros && left.id < right.id)
            );
        }

        let spec = make_parent_spec(
            "tenant-a",
            1_700_000_000,
            cutoff,
            page_size,
            candidates.clone(),
            retention,
        );
        let key = signing_key(key_seed);
        let snap = RecommendationSnapshot::sign(spec, "signer-1", &key)
            .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;

        let pages = sign_all_pages(&snap, "signer-1", &key)
            .map_err(|err| TestCaseError::fail(format!("sign_all_pages failed: {err}")))?;
        prop_assert!(!pages.is_empty());

        let mut flattened = Vec::new();
        for (idx, page) in pages.iter().enumerate() {
            prop_assert_eq!(page.parent, snap.id);
            let is_last = idx + 1 == pages.len();
            prop_assert_eq!(page.content.done, is_last);
            prop_assert_eq!(page.next_cursor().is_none(), is_last);
            flattened.extend(page.content.entries.iter().cloned());
        }
        prop_assert_eq!(flattened, expected_ranked.clone());

        if page_size > 1 {
            let unaligned = page_at(&candidates, cutoff, page_size, 1);
            prop_assert_eq!(unaligned, Err(RecommendationError::InvalidPagePosition));
        }

        let total_len = u64::try_from(expected_ranked.len()).unwrap_or(u64::MAX);
        let past_end = total_len.saturating_add(page_size);
        let past_end_res = page_at(&candidates, cutoff, page_size, past_end);
        prop_assert_eq!(past_end_res, Err(RecommendationError::InvalidPagePosition));
    }

    #[test]
    fn recommendation_objects_isolation_hold_comparison_and_sweep(
        candidates_a in unique_candidates_strategy(12),
        candidates_b in unique_candidates_strategy(12),
        created_at in 1_000_u64..100_000_u64,
        hot_ttl in 10_u64..500_u64,
        cmp_ttl in 500_u64..2_000_u64,
        extra_elapsed in 0_u64..3_000_u64,
        key_seed in 1_u8..=250_u8,
    ) {
        let policy = RetentionPolicy {
            hot_intermediate_ttl: hot_ttl,
            comparison_ttl: cmp_ttl,
            history_ttl: hot_ttl,
        };
        let mut objects = RecommendationObjects::new(policy);
        let key = signing_key(key_seed);

        let snap_a = RecommendationSnapshot::sign(
            make_parent_spec(
                "tenant-a",
                created_at,
                64,
                3,
                candidates_a,
                RetentionClass::HotIntermediate,
            ),
            "signer-a",
            &key,
        )
        .map_err(|err| TestCaseError::fail(format!("sign a failed: {err}")))?;
        let snap_b = RecommendationSnapshot::sign(
            make_parent_spec(
                "tenant-a",
                created_at.saturating_add(1),
                64,
                3,
                candidates_b,
                RetentionClass::Comparison,
            ),
            "signer-a",
            &key,
        )
        .map_err(|err| TestCaseError::fail(format!("sign b failed: {err}")))?;

        let id_a = objects
            .admit_parent(snap_a.envelope.clone())
            .map_err(|err| TestCaseError::fail(format!("admit a failed: {err}")))?;
        let id_b = objects
            .admit_parent(snap_b.envelope.clone())
            .map_err(|err| TestCaseError::fail(format!("admit b failed: {err}")))?;

        let pages_a = sign_all_pages(&snap_a, "signer-a", &key)
            .map_err(|err| TestCaseError::fail(format!("pages a failed: {err}")))?;
        for page in &pages_a {
            let _ = objects
                .admit_page(page.envelope.clone())
                .map_err(|err| TestCaseError::fail(format!("admit page failed: {err}")))?;
        }
        prop_assert_eq!(objects.page_count(&id_a), pages_a.len());

        prop_assert_eq!(
            objects.snapshot("tenant-other", &id_a),
            Err(RecommendationError::Unauthorized)
        );
        prop_assert_eq!(
            objects.delete("tenant-other", &id_a),
            Err(RecommendationError::Unauthorized)
        );

        objects
            .set_legal_hold("tenant-a", &id_a, true)
            .map_err(|err| TestCaseError::fail(format!("hold failed: {err}")))?;
        prop_assert_eq!(
            objects.delete("tenant-a", &id_a),
            Err(RecommendationError::LegalHold)
        );

        let now = created_at.saturating_add(cmp_ttl).saturating_add(extra_elapsed);
        let sweep_held = objects.sweep(now);
        prop_assert!(!sweep_held.snapshots.contains(&id_a));
        prop_assert!(objects.snapshot("tenant-a", &id_a).is_ok());

        objects
            .set_legal_hold("tenant-a", &id_a, false)
            .map_err(|err| TestCaseError::fail(format!("release hold failed: {err}")))?;

        let snap_b_re = RecommendationSnapshot::sign(
            make_parent_spec(
                "tenant-a",
                created_at.saturating_add(2),
                64,
                3,
                Vec::new(),
                RetentionClass::Comparison,
            ),
            "signer-a",
            &key,
        )
        .map_err(|err| TestCaseError::fail(format!("sign b2 failed: {err}")))?;
        if extra_elapsed >= 1 {
            prop_assert!(sweep_held.snapshots.contains(&id_b));
        }
        let id_b2 = objects
            .admit_parent(snap_b_re.envelope.clone())
            .map_err(|err| TestCaseError::fail(format!("admit b2 failed: {err}")))?;

        let cmp = objects
            .compare("tenant-a", &id_a, &id_b2)
            .map_err(|err| TestCaseError::fail(format!("compare failed: {err}")))?;
        prop_assert_eq!(
            objects.delete("tenant-a", &id_a),
            Err(RecommendationError::Referenced)
        );
        prop_assert!(objects.release_comparison(&cmp));
        let removed_pages = objects
            .delete("tenant-a", &id_a)
            .map_err(|err| TestCaseError::fail(format!("delete after release failed: {err}")))?;
        prop_assert_eq!(removed_pages, pages_a.len());
    }

    #[test]
    fn recommendation_store_persistence_idempotency_and_before_after_diff(
        before_candidates in unique_candidates_strategy(14),
        after_candidates in unique_candidates_strategy(14),
        cutoff in 10_u64..=64_u64,
        page_size in 1_u64..=5_u64,
        key_seed in 1_u8..=250_u8,
    ) {
        let policy = RetentionPolicy {
            hot_intermediate_ttl: 300,
            comparison_ttl: 3_600,
            history_ttl: 300,
        };
        let mut store = RecommendationStore::open(MemoryBackend::new(), policy);
        let admin = Principal {
            tenant: "tenant-alpha".to_owned(),
            id: "admin-1".to_owned(),
            admin: true,
        };
        let reader = Principal {
            tenant: "tenant-alpha".to_owned(),
            id: "reader-1".to_owned(),
            admin: false,
        };
        let key = signing_key(key_seed);

        let before_snap = RecommendationSnapshot::sign(
            make_parent_spec(
                "tenant-alpha",
                10_000,
                cutoff,
                page_size,
                before_candidates.clone(),
                RetentionClass::Comparison,
            ),
            "signer-1",
            &key,
        )
        .map_err(|err| TestCaseError::fail(format!("sign before failed: {err}")))?;
        let after_snap = RecommendationSnapshot::sign(
            make_parent_spec(
                "tenant-alpha",
                10_100,
                cutoff,
                page_size,
                after_candidates.clone(),
                RetentionClass::Comparison,
            ),
            "signer-1",
            &key,
        )
        .map_err(|err| TestCaseError::fail(format!("sign after failed: {err}")))?;

        let before_id = store
            .admit_parent(&admin, before_snap.envelope.clone())
            .map_err(|err| TestCaseError::fail(format!("store admit before failed: {err}")))?;
        let after_id = store
            .admit_parent(&admin, after_snap.envelope.clone())
            .map_err(|err| TestCaseError::fail(format!("store admit after failed: {err}")))?;

        for page in sign_all_pages(&before_snap, "signer-1", &key)
            .map_err(|err| TestCaseError::fail(format!("pages before failed: {err}")))?
        {
            let _ = store
                .admit_page(&admin, page.envelope)
                .map_err(|err| TestCaseError::fail(format!("admit before page failed: {err}")))?;
        }
        for page in sign_all_pages(&after_snap, "signer-1", &key)
            .map_err(|err| TestCaseError::fail(format!("pages after failed: {err}")))?
        {
            let _ = store
                .admit_page(&admin, page.envelope)
                .map_err(|err| TestCaseError::fail(format!("admit after page failed: {err}")))?;
        }

        let hold_key = IdempotencyKey("hold-req-1".to_owned());
        prop_assert_eq!(
            store.set_legal_hold(&reader, &hold_key, &before_id, true, None),
            Err(StoreError::Unauthorized)
        );

        let gen1 = store
            .set_legal_hold(&admin, &hold_key, &before_id, true, None)
            .map_err(|err| TestCaseError::fail(format!("set_legal_hold failed: {err}")))?;
        let gen1_repeat = store
            .set_legal_hold(&admin, &hold_key, &before_id, true, None)
            .map_err(|err| TestCaseError::fail(format!("idempotent hold failed: {err}")))?;
        prop_assert_eq!(gen1, gen1_repeat);

        let stale_key = IdempotencyKey("hold-req-stale".to_owned());
        prop_assert_eq!(
            store.set_legal_hold(&admin, &stale_key, &before_id, false, Some(gen1.saturating_add(1))),
            Err(StoreError::Stale)
        );

        let cmp_key = IdempotencyKey("cmp-req-1".to_owned());
        let cmp = store
            .compare(&admin, &cmp_key, &before_id, &after_id)
            .map_err(|err| TestCaseError::fail(format!("compare failed: {err}")))?;
        let diff = store
            .before_after(&admin, &cmp)
            .map_err(|err| TestCaseError::fail(format!("before_after failed: {err}")))?;

        let expected_before = ranked(&before_candidates, cutoff);
        let expected_after = ranked(&after_candidates, cutoff);
        prop_assert!(diff.before.complete);
        prop_assert!(diff.after.complete);
        prop_assert_eq!(diff.before.ranked, expected_before.clone());
        prop_assert_eq!(diff.after.ranked, expected_after.clone());

        let before_pos: BTreeMap<&str, usize> = expected_before
            .iter()
            .enumerate()
            .map(|(i, c)| (c.id.as_str(), i))
            .collect();
        let after_pos: BTreeMap<&str, usize> = expected_after
            .iter()
            .enumerate()
            .map(|(i, c)| (c.id.as_str(), i))
            .collect();
        let all_ids: BTreeSet<&str> = before_pos
            .keys()
            .copied()
            .chain(after_pos.keys().copied())
            .collect();

        let expected_changed_ids: Vec<&str> = all_ids
            .into_iter()
            .filter(|id| before_pos.get(id) != after_pos.get(id))
            .collect();
        let actual_changed_ids: Vec<&str> = diff.changes.iter().map(|c| c.id.as_str()).collect();
        prop_assert_eq!(actual_changed_ids, expected_changed_ids);
    }

    #[test]
    fn cross_module_removal_visibility_filters_store_pages_deterministically(
        candidates in unique_candidates_strategy(18),
        cutoff in 0_u64..=64_u64,
        page_size in 1_u64..=5_u64,
        flags in prop::collection::vec(
            (content_kind_strategy(), any::<bool>(), membership_strategy(), hide_directive_strategy()),
            18..=18,
        ),
        key_seed in 1_u8..=250_u8,
    ) {
        let policy = RetentionPolicy {
            hot_intermediate_ttl: 600,
            comparison_ttl: 3_600,
            history_ttl: 600,
        };
        let mut store = RecommendationStore::open(MemoryBackend::new(), policy);
        let principal = Principal {
            tenant: "tenant-vis".to_owned(),
            id: "reader-vis".to_owned(),
            admin: true,
        };
        let key = signing_key(key_seed);

        let snap = RecommendationSnapshot::sign(
            make_parent_spec(
                "tenant-vis",
                20_000,
                cutoff,
                page_size,
                candidates.clone(),
                RetentionClass::HotIntermediate,
            ),
            "signer-vis",
            &key,
        )
        .map_err(|err| TestCaseError::fail(format!("sign vis failed: {err}")))?;

        let snap_id = store
            .admit_parent(&principal, snap.envelope.clone())
            .map_err(|err| TestCaseError::fail(format!("admit vis parent failed: {err}")))?;
        for page in sign_all_pages(&snap, "signer-vis", &key)
            .map_err(|err| TestCaseError::fail(format!("sign vis pages failed: {err}")))?
        {
            let _ = store
                .admit_page(&principal, page.envelope)
                .map_err(|err| TestCaseError::fail(format!("admit vis page failed: {err}")))?;
        }

        let mut visibility_map = BTreeMap::new();
        for (idx, candidate) in candidates.iter().enumerate() {
            let (kind, concurrent, membership, hide) = &flags[idx % flags.len()];
            let record = RemovalVisibility {
                content_id: candidate.id.clone(),
                kind: *kind,
                concurrent_with_removal: *concurrent,
                membership: *membership,
                hide: hide.clone(),
            };
            visibility_map.insert(candidate.id.clone(), record);
        }

        let stored_pages = store
            .pages(&principal, &snap_id)
            .map_err(|err| TestCaseError::fail(format!("read stored pages failed: {err}")))?;
        let first_page = store
            .page(
                &principal,
                Cursor {
                    parent: snap_id,
                    position: 0,
                },
            )
            .map_err(|err| TestCaseError::fail(format!("read first page failed: {err}")))?;
        prop_assert!(first_page.is_some());

        let visible_from_store: Vec<Candidate> = stored_pages
            .iter()
            .flat_map(|p| p.content.entries.iter())
            .filter(|c| {
                visibility_map
                    .get(&c.id)
                    .is_none_or(RemovalVisibility::is_visible)
            })
            .cloned()
            .collect();

        let visible_from_ranked: Vec<Candidate> = ranked(&candidates, cutoff)
            .into_iter()
            .filter(|c| {
                visibility_map
                    .get(&c.id)
                    .is_none_or(RemovalVisibility::is_visible)
            })
            .collect();

        prop_assert_eq!(visible_from_store.clone(), visible_from_ranked);

        for candidate in &visible_from_store {
            if let Some(rec) = visibility_map.get(&candidate.id) {
                prop_assert!(!(rec.concurrent_with_removal && rec.hide.is_some()));
            }
        }
        for candidate in ranked(&candidates, cutoff) {
            if let Some(rec) = visibility_map.get(&candidate.id)
                && rec.membership == MembershipState::Voided
                && rec.hide.is_none()
            {
                prop_assert!(
                    visible_from_store.iter().any(|c| c.id == candidate.id),
                    "voided membership without explicit hide must remain visible"
                );
            }
        }
    }
}
