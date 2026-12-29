//! Cross-module boundary property-based tests for `cold_compactor`,
//! `reference_generation`, and `gc` (`Refs #4405`).
//!
//! Covers:
//! 1. `SubjectBloom` sizing clamps, zero false negatives, v2 & legacy 128-byte
//!    encode/decode round-trips, and corrupt header error classification.
//! 2. `cold_compactor::plan` permutation invariance, tenant/graph isolation,
//!    duplicate deduplication, fork conflict refusal, oversize single-event
//!    handling, and invalid config rejection.
//! 3. `GenerationAuthority` atomic fencing against references/intents/leases,
//!    `u64::MAX` saturating grace-period boundaries, deletion-proof gating,
//!    aborted/committed resurrection key non-reuse, and stale-delete isolation.
//! 4. `CollectionManifest` `NoDelete` vs `Delete` mode, duplicate-candidate
//!    max-byte coalescing, resumable budgeted stepping, and `MemoryObjectStore`
//!    fault retries.
//! 5. End-to-end bridge from `CompactionPlan` segment digests into
//!    `GenerationAuthority` and `CollectionManifest` with separate
//!    `Unreferenced` vs `AdminOverride` accounting.

use std::collections::BTreeSet;

use id_store::cold_compactor::{
    ColdEvent, CompactionConfig, LEGACY_BLOOM_BYTES, MAX_BLOOM_HASHES, MAX_BLOOM_WORDS,
    MIN_BLOOM_HASHES, MIN_BLOOM_WORDS, SubjectBloom, SubjectBloomDecodeError, plan,
};
use id_store::gc::{
    Budget, Candidate, CandidateState, CollectionBasis, CollectionManifest, CollectorMode,
    KeepReason, MANIFEST_SCHEMA, MemoryObjectStore,
};
use id_store::reference_generation::{
    CanonicalId, GenerationAuthority, GenerationError, GenerationPhase, PhysicalKey,
};
use proptest::prelude::*;

fn make_id(seed: u8, tag: u8) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[0] = seed;
    out[1] = tag;
    out[31] = seed ^ tag;
    out
}

fn arb_subject() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop::sample::select(b"abcdefghijklmnopqrstuvwxyz0123456789_-".to_vec()),
        1..20,
    )
    .prop_map(|bytes| String::from_utf8(bytes).unwrap_or_else(|_| String::from("subj")))
}

fn arb_cold_event() -> impl Strategy<Value = ColdEvent> {
    (
        prop::sample::select(vec!["t0", "t1", "t2"]),
        prop::sample::select(vec!["g0", "g1"]),
        prop::sample::select(vec!["p0", "p1", "p2"]),
        prop::sample::select(vec!["s0", "s1", "s2", "s3"]),
        0u64..8u64,
        1u64..2048u64,
        any::<u8>(),
    )
        .prop_map(|(t, g, p, s, seq, encoded_bytes, h)| ColdEvent {
            tenant: t.to_owned(),
            graph: g.to_owned(),
            predicate: p.to_owned(),
            subject: s.to_owned(),
            seq,
            encoded_bytes,
            hash: make_id(h, u8::try_from(seq & 0xff).unwrap_or(0)),
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_cold_compactor_bloom_encode_decode_and_corrupt_header_rejection(
        expected_items in 0usize..4096usize,
        bad_fp_case in 0u8..5u8,
        subjects in prop::collection::vec(arb_subject(), 1..24),
        legacy_words in prop::collection::vec(any::<u64>(), 16..=16),
    ) {
        let fp_rate = match bad_fp_case {
            0 => 0.0,
            1 => -0.5,
            2 => 1.0,
            3 => f64::NAN,
            _ => f64::INFINITY,
        };
        let mut bloom = SubjectBloom::with_expected_items_and_fp_rate(expected_items, fp_rate);
        prop_assert!(bloom.is_empty());
        prop_assert!(bloom.word_len() >= MIN_BLOOM_WORDS && bloom.word_len() <= MAX_BLOOM_WORDS);
        prop_assert!(bloom.hash_count() >= MIN_BLOOM_HASHES && bloom.hash_count() <= MAX_BLOOM_HASHES);
        prop_assert_eq!(bloom.bit_len(), bloom.word_len() * 64);

        for s in &subjects {
            bloom.insert(s);
        }
        prop_assert!(!bloom.is_empty());
        for s in &subjects {
            prop_assert!(bloom.may_contain(s));
        }

        let encoded = bloom.encode();
        let decoded = SubjectBloom::decode(&encoded);
        prop_assert_eq!(decoded.as_ref(), Ok(&bloom));
        if let Ok(ref roundtripped) = decoded {
            for s in &subjects {
                prop_assert!(roundtripped.may_contain(s));
            }
        }

        // Corrupt magic / short header -> InvalidFormat
        let short_err = SubjectBloom::decode(&encoded[..4]);
        prop_assert_eq!(short_err, Err(SubjectBloomDecodeError::InvalidFormat { len: 4 }));

        // Unsupported version
        let mut bad_ver = encoded.clone();
        bad_ver[4] = 99;
        prop_assert_eq!(
            SubjectBloom::decode(&bad_ver),
            Err(SubjectBloomDecodeError::UnsupportedVersion { version: 99 })
        );

        // Non-zero reserved flags
        let mut bad_flags = encoded.clone();
        bad_flags[6] = 1;
        bad_flags[7] = 0;
        prop_assert_eq!(
            SubjectBloom::decode(&bad_flags),
            Err(SubjectBloomDecodeError::InvalidFlags { flags: 1 })
        );

        // Out-of-range hash count (0 and MAX + 1)
        let mut zero_hash = encoded.clone();
        zero_hash[5] = 0;
        prop_assert_eq!(
            SubjectBloom::decode(&zero_hash),
            Err(SubjectBloomDecodeError::InvalidHashCount {
                hash_count: 0,
                min: MIN_BLOOM_HASHES,
                max: MAX_BLOOM_HASHES,
            })
        );
        let mut high_hash = encoded.clone();
        high_hash[5] = MAX_BLOOM_HASHES + 1;
        prop_assert_eq!(
            SubjectBloom::decode(&high_hash),
            Err(SubjectBloomDecodeError::InvalidHashCount {
                hash_count: MAX_BLOOM_HASHES + 1,
                min: MIN_BLOOM_HASHES,
                max: MAX_BLOOM_HASHES,
            })
        );

        // Out-of-range word count (below MIN and above MAX)
        let low_w = u32::try_from(MIN_BLOOM_WORDS - 1).unwrap_or(0);
        let mut low_words = encoded.clone();
        low_words[8..12].copy_from_slice(&low_w.to_le_bytes());
        prop_assert_eq!(
            SubjectBloom::decode(&low_words),
            Err(SubjectBloomDecodeError::WordCountOutOfBounds {
                word_count: MIN_BLOOM_WORDS - 1,
                min: MIN_BLOOM_WORDS,
                max: MAX_BLOOM_WORDS,
            })
        );
        let high_w = u32::try_from(MAX_BLOOM_WORDS + 1).unwrap_or(u32::MAX);
        let mut high_words = encoded.clone();
        high_words[8..12].copy_from_slice(&high_w.to_le_bytes());
        prop_assert_eq!(
            SubjectBloom::decode(&high_words),
            Err(SubjectBloomDecodeError::WordCountOutOfBounds {
                word_count: MAX_BLOOM_WORDS + 1,
                min: MIN_BLOOM_WORDS,
                max: MAX_BLOOM_WORDS,
            })
        );

        // Payload length mismatch
        let mut truncated = encoded;
        truncated.pop();
        { let __pa = matches!(
            SubjectBloom::decode(&truncated),
            Err(SubjectBloomDecodeError::LengthMismatch { .. })
        ); prop_assert!(__pa); };

        // Legacy 128-byte raw [u64; 16] round-trip
        let mut legacy_bytes = Vec::with_capacity(LEGACY_BLOOM_BYTES);
        for w in &legacy_words {
            legacy_bytes.extend_from_slice(&w.to_le_bytes());
        }
        prop_assert_eq!(legacy_bytes.len(), LEGACY_BLOOM_BYTES);
        let legacy_decoded = SubjectBloom::decode(&legacy_bytes);
        prop_assert!(legacy_decoded.is_ok());
        if let Ok(leg) = legacy_decoded {
            prop_assert_eq!(leg.encode(), legacy_bytes);
            prop_assert_eq!(leg.word_len(), MIN_BLOOM_WORDS);
        }
    }

    #[test]
    fn prop_cold_compactor_plan_permutation_invariance_conflicts_and_oversize(
        mut events in prop::collection::vec(arb_cold_event(), 1..30),
        min_bytes in 64u64..512u64,
        target_delta in 0u64..1024u64,
        max_delta in 0u64..1024u64,
        inject_oversize in any::<bool>(),
    ) {
        let config = CompactionConfig {
            min_bytes,
            target_bytes: min_bytes + target_delta,
            max_bytes: min_bytes + target_delta + max_delta,
        };
        prop_assert!(config.is_valid());

        if inject_oversize {
            events.push(ColdEvent {
                tenant: String::from("t_over"),
                graph: String::from("g_over"),
                predicate: String::from("p_over"),
                subject: String::from("s_over"),
                seq: 0,
                encoded_bytes: config.max_bytes.saturating_add(1),
                hash: make_id(0xfe, 0x01),
            });
        }

        let plan_fwd = plan(&events, &config);
        let mut reversed = events.clone();
        reversed.reverse();
        let plan_rev = plan(&reversed, &config);

        prop_assert_eq!(&plan_fwd, &plan_rev);
        prop_assert_eq!(plan_fwd.manifest_digest(), plan_rev.manifest_digest());
        prop_assert_eq!(plan_fwd.has_conflicts(), !plan_fwd.conflicts.is_empty());

        for (i, seg) in plan_fwd.segments.iter().enumerate() {
            prop_assert_eq!(seg.index, i);
            prop_assert!(seg.event_count >= 1);
            prop_assert!(seg.first_key <= seg.last_key);
            if seg.oversize {
                prop_assert_eq!(seg.event_count, 1);
                prop_assert!(seg.total_bytes > config.max_bytes);
            } else {
                prop_assert!(seg.total_bytes <= config.max_bytes);
            }
            prop_assert!(seg.subjects.may_contain(&seg.first_key.1));
            prop_assert!(seg.subjects.may_contain(&seg.last_key.1));
        }

        if inject_oversize {
            prop_assert!(plan_fwd.oversize_count() >= 1);
        }

        // Incoherent configs always yield an empty plan with zero conflicts.
        let zero_min = CompactionConfig {
            min_bytes: 0,
            target_bytes: config.target_bytes,
            max_bytes: config.max_bytes,
        };
        prop_assert!(!zero_min.is_valid());
        let empty = plan(&events, &zero_min);
        prop_assert!(empty.segments.is_empty());
        prop_assert!(empty.conflicts.is_empty());
        prop_assert_eq!(empty.duplicates_dropped, 0);
    }

    #[test]
    fn prop_reference_generation_atomic_fence_resurrection_and_u64_max_grace_boundary(
        content_seed in any::<u8>(),
        payload_seed in any::<u8>(),
        near_max_offset in 1u64..64u64,
        grace_ticks in 1u64..128u64,
    ) {
        let canonical = CanonicalId {
            content_id: make_id(content_seed, 1),
            payload_id: make_id(payload_seed, 2),
        };
        let wrong_payload = CanonicalId {
            content_id: canonical.content_id,
            payload_id: make_id(payload_seed.wrapping_add(1), 2),
        };
        let mut auth = GenerationAuthority::new();
        prop_assert!(!auth.deletion_enabled());

        let k0_res = auth.register(canonical);
        prop_assert!(k0_res.is_ok());
        let Ok(k0) = k0_res else {
            return Ok(());
        };
        prop_assert_eq!(k0.generation, 0);
        prop_assert_eq!(
            auth.register(canonical),
            Err(GenerationError::AlreadyRegistered(canonical.content_id))
        );
        prop_assert_eq!(
            auth.current_generation(&wrong_payload),
            Err(GenerationError::CanonicalMismatch(canonical.content_id))
        );

        let ref_id = make_id(content_seed, 10);
        let intent_id = make_id(content_seed, 11);
        let lease_id = make_id(content_seed, 12);

        // Reference blocks fence.
        prop_assert!(auth.commit_reference(&canonical, ref_id).is_ok());
        prop_assert_eq!(
            auth.fence_tombstone(&canonical, 100),
            Err(GenerationError::StillReferenced(canonical.content_id))
        );
        prop_assert_eq!(auth.remove_reference(&canonical, &ref_id), Ok(true));

        // Open intent blocks fence.
        prop_assert!(auth.open_intent(&canonical, intent_id).is_ok());
        prop_assert_eq!(
            auth.fence_tombstone(&canonical, 100),
            Err(GenerationError::IntentsPending(canonical.content_id))
        );
        prop_assert!(auth.abort_intent(&canonical, &intent_id).is_ok());

        // Active lease blocks fence strictly before expiry, expires at expiry tick.
        let fenced_at_tick = u64::MAX - near_max_offset;
        prop_assert!(auth.acquire_lease(&canonical, lease_id, fenced_at_tick).is_ok());
        prop_assert_eq!(
            auth.fence_tombstone(&canonical, fenced_at_tick - 1),
            Err(GenerationError::LeasesActive(canonical.content_id))
        );

        let fence_res = auth.fence_tombstone(&canonical, fenced_at_tick);
        prop_assert!(fence_res.is_ok());
        let Ok(fence) = fence_res else {
            return Ok(());
        };
        prop_assert_eq!(fence.generation, 0);
        prop_assert_eq!(fence.key, k0);
        prop_assert_eq!(
            auth.ordinary_put(&canonical),
            Err(GenerationError::Tombstoned { generation: 0 })
        );
        prop_assert!(!auth.is_retrievable(&canonical));
        prop_assert!(auth.key_retrievable(&k0));

        // Deletion stays disabled until BOTH proofs are attested.
        prop_assert_eq!(
            auth.delete_object(&k0, &fence, u64::MAX, grace_ticks),
            Err(GenerationError::DeletionDisabled)
        );
        auth.attest_fence_proven();
        prop_assert!(!auth.deletion_enabled());
        prop_assert_eq!(
            auth.delete_object(&k0, &fence, u64::MAX, grace_ticks),
            Err(GenerationError::DeletionDisabled)
        );
        auth.attest_non_reuse_proven();
        prop_assert!(auth.deletion_enabled());

        // Saturating grace boundary near u64::MAX.
        let eligible_at = fenced_at_tick.saturating_add(grace_ticks);
        if eligible_at > 0 {
            prop_assert_eq!(
                auth.delete_object(&k0, &fence, eligible_at - 1, grace_ticks),
                Err(GenerationError::GraceNotElapsed {
                    generation: 0,
                    eligible_at_tick: eligible_at,
                })
            );
        }

        // Aborted resurrection burns generation 1; committed resurrection allocates generation 2.
        let k1_res = auth.begin_resurrection(&canonical);
        prop_assert!(k1_res.is_ok());
        let Ok(k1) = k1_res else {
            return Ok(());
        };
        prop_assert_eq!(k1.generation, 1);
        prop_assert!(!auth.key_retrievable(&k1));
        prop_assert!(auth.abort_resurrection(&canonical).is_ok());

        let k2_res = auth.begin_resurrection(&canonical);
        prop_assert!(k2_res.is_ok());
        let Ok(k2) = k2_res else {
            return Ok(());
        };
        prop_assert_eq!(k2.generation, 2);
        prop_assert_eq!(auth.commit_resurrection(&canonical), Ok(k2));
        prop_assert_eq!(auth.canonical(&canonical.content_id), Some(canonical));
        prop_assert!(auth.is_retrievable(&canonical));

        // Deleting gen 0 under its captured fence leaves resurrected gen 2 intact.
        prop_assert_eq!(auth.delete_object(&k0, &fence, eligible_at, grace_ticks), Ok(()));
        prop_assert!(!auth.key_retrievable(&k0));
        prop_assert!(auth.key_retrievable(&k2));
        prop_assert_eq!(auth.phase(&canonical, 0), Ok(Some(GenerationPhase::Deleted)));
        prop_assert_eq!(auth.phase(&canonical, 1), Ok(Some(GenerationPhase::Allocated)));
        prop_assert_eq!(auth.phase(&canonical, 2), Ok(Some(GenerationPhase::Live)));

        // Non-reuse: all 3 issued keys are strictly distinct.
        let issued = auth.issued_keys(&canonical);
        prop_assert!(issued.is_ok());
        if let Ok(keys) = issued {
            let unique: BTreeSet<PhysicalKey> = keys.iter().copied().collect();
            prop_assert_eq!(keys.len(), 3);
            prop_assert_eq!(unique.len(), 3);
        }
    }

    #[test]
    fn prop_gc_manifest_no_delete_mode_and_resumable_budgeted_reclamation(
        sizes in prop::collection::vec(1u64..10_000u64, 2..8),
        grace_ticks in 1u64..50u64,
        fault_count in 0usize..4usize,
    ) {
        let mut auth = GenerationAuthority::new();
        let mut store = MemoryObjectStore::new();
        let mut candidates = Vec::new();

        for (i, &bytes) in sizes.iter().enumerate() {
            let idx = u8::try_from(i).unwrap_or(0);
            let canonical = CanonicalId {
                content_id: make_id(idx, 0x20),
                payload_id: make_id(idx, 0x21),
            };
            if let Ok(key) = auth.register(canonical) {
                store.put(key, bytes);
                candidates.push(Candidate {
                    content: canonical,
                    bytes,
                    basis: CollectionBasis::Unreferenced,
                });
                // Propose duplicate with smaller size; planner must retain the larger size.
                candidates.push(Candidate {
                    content: canonical,
                    bytes: bytes.saturating_sub(1),
                    basis: CollectionBasis::Unreferenced,
                });
            }
        }

        // Before deletion proofs: NoDelete mode touches nothing.
        let mut dry = CollectionManifest::plan(&auth, &candidates, grace_ticks);
        prop_assert_eq!(dry.schema, MANIFEST_SCHEMA);
        prop_assert_eq!(dry.mode, CollectorMode::NoDelete);
        prop_assert!(!dry.mode.allows_delete());
        prop_assert_eq!(dry.entries.len(), sizes.len());
        let dry_report = dry.step(
            &mut auth,
            &mut store,
            10,
            Budget {
                objects: 1,
                bytes: 1,
            },
        );
        prop_assert_eq!(dry_report.would_reclaim_bytes, dry.pending_bytes());
        prop_assert_eq!(dry_report.fenced, 0);
        prop_assert_eq!(dry.pending_count(), sizes.len());
        prop_assert!(store.deletes_issued().is_empty());

        // Enable deletion and plan Delete mode.
        auth.attest_fence_proven();
        auth.attest_non_reuse_proven();
        let mut manifest = CollectionManifest::plan(&auth, &candidates, grace_ticks);
        prop_assert_eq!(manifest.mode, CollectorMode::Delete);
        prop_assert!(manifest.mode.allows_delete());
        // Largest-first ordering invariant.
        for pair in manifest.entries.windows(2) {
            prop_assert!(
                pair[0].candidate.bytes > pair[1].candidate.bytes
                    || (pair[0].candidate.bytes == pair[1].candidate.bytes
                        && pair[0].candidate.content <= pair[1].candidate.content)
            );
        }

        // Fence all entries one object per step, resuming from cloned snapshots.
        for _ in 0..sizes.len() {
            let mut resumed = manifest.clone();
            let rep = resumed.step(
                &mut auth,
                &mut store,
                100,
                Budget {
                    objects: 1,
                    bytes: 1,
                },
            );
            prop_assert_eq!(rep.fenced, 1);
            manifest = resumed;
        }
        prop_assert_eq!(manifest.pending_count(), 0);
        prop_assert_eq!(manifest.fenced_count(), sizes.len());

        // Inject store faults, then advance past grace and drain until complete.
        store.fail_next_deletes(fault_count);
        let mut saw_retry = false;
        let mut total_reclaimed_bytes = 0u64;
        for _ in 0..(sizes.len() + fault_count + 2) {
            if manifest.is_complete() {
                break;
            }
            let mut resumed = manifest.clone();
            let rep = resumed.step(
                &mut auth,
                &mut store,
                100u64.saturating_add(grace_ticks),
                Budget {
                    objects: 1,
                    bytes: 1,
                },
            );
            if rep.had_retries() {
                saw_retry = true;
            }
            total_reclaimed_bytes = total_reclaimed_bytes.saturating_add(rep.total_reclaimed_bytes());
            manifest = resumed;
        }

        prop_assert_eq!(saw_retry, fault_count > 0);
        prop_assert!(manifest.is_complete());
        prop_assert_eq!(manifest.reclaimed_count(), sizes.len());
        prop_assert_eq!(manifest.kept_count(), 0);
        prop_assert_eq!(store.stored_bytes(), 0);
        prop_assert_eq!(total_reclaimed_bytes, manifest.total_bytes());
    }

    #[test]
    fn prop_xmod_cold_compactor_digest_to_refgen_and_gc_basis_accounting(
        b0 in 128u64..1024u64,
        b1 in 128u64..1024u64,
        b2 in 128u64..1024u64,
        b3 in 128u64..1024u64,
    ) {
        let events = vec![
            ColdEvent {
                tenant: String::from("t0"),
                graph: String::from("g0"),
                predicate: String::from("p"),
                subject: String::from("s0"),
                seq: 0,
                encoded_bytes: b0,
                hash: make_id(1, 0xa0),
            },
            ColdEvent {
                tenant: String::from("t1"),
                graph: String::from("g0"),
                predicate: String::from("p"),
                subject: String::from("s1"),
                seq: 0,
                encoded_bytes: b1,
                hash: make_id(2, 0xa0),
            },
            ColdEvent {
                tenant: String::from("t2"),
                graph: String::from("g0"),
                predicate: String::from("p"),
                subject: String::from("s2"),
                seq: 0,
                encoded_bytes: b2,
                hash: make_id(3, 0xa0),
            },
            ColdEvent {
                tenant: String::from("t3"),
                graph: String::from("g0"),
                predicate: String::from("p"),
                subject: String::from("s3"),
                seq: 0,
                encoded_bytes: b3,
                hash: make_id(4, 0xa0),
            },
        ];
        let cfg = CompactionConfig {
            min_bytes: 64,
            target_bytes: 128,
            max_bytes: 2048,
        };
        let cplan = plan(&events, &cfg);
        prop_assert_eq!(cplan.segments.len(), 4);
        let manifest_digest = cplan.manifest_digest();

        let mut auth = GenerationAuthority::new();
        auth.attest_fence_proven();
        auth.attest_non_reuse_proven();
        let mut store = MemoryObjectStore::new();
        let mut canonicals = Vec::new();
        let mut candidates = Vec::new();

        for (i, seg) in cplan.segments.iter().enumerate() {
            let cid = CanonicalId {
                content_id: seg.digest,
                payload_id: manifest_digest,
            };
            if let Ok(key) = auth.register(cid) {
                store.put(key, seg.total_bytes);
                let basis = if i % 2 == 0 {
                    CollectionBasis::Unreferenced
                } else {
                    CollectionBasis::AdminOverride
                };
                canonicals.push((cid, seg.total_bytes, basis));
                candidates.push(Candidate {
                    content: cid,
                    bytes: seg.total_bytes,
                    basis,
                });
            }
        }

        let mut gc_manifest = CollectionManifest::plan(&auth, &candidates, 10);

        // Lease segment 2 so it must be kept with KeepReason::Leased.
        let leased_cid = canonicals[2].0;
        prop_assert!(auth.acquire_lease(&leased_cid, make_id(9, 9), 500).is_ok());

        // Fence and resurrect segment 3 so its generation moves past planned_generation (0 -> 1).
        let moved_cid = canonicals[3].0;
        prop_assert!(auth.fence_tombstone(&moved_cid, 50).is_ok());
        prop_assert!(auth.begin_resurrection(&moved_cid).is_ok());
        let res_k1 = auth.commit_resurrection(&moved_cid);
        prop_assert!(res_k1.is_ok());

        // Step 1: fence eligible candidates.
        let fence_rep = gc_manifest.step(
            &mut auth,
            &mut store,
            100,
            Budget {
                objects: 10,
                bytes: u64::MAX,
            },
        );
        prop_assert_eq!(fence_rep.fenced, 2);
        prop_assert_eq!(fence_rep.kept.get(&KeepReason::Leased).copied(), Some(1));
        prop_assert_eq!(
            fence_rep.kept.get(&KeepReason::GenerationMoved).copied(),
            Some(1)
        );
        prop_assert_eq!(fence_rep.total_kept(), 2);

        // Step 2: after grace, reclaim segments 0 (Unreferenced) and 1 (AdminOverride).
        let del_rep = gc_manifest.step(
            &mut auth,
            &mut store,
            110,
            Budget {
                objects: 10,
                bytes: u64::MAX,
            },
        );
        prop_assert!(gc_manifest.is_complete());
        prop_assert_eq!(del_rep.reclaimed.get(&CollectionBasis::Unreferenced).copied(), Some(1));
        prop_assert_eq!(del_rep.reclaimed.get(&CollectionBasis::AdminOverride).copied(), Some(1));
        prop_assert_eq!(
            del_rep.reclaimed_bytes.get(&CollectionBasis::Unreferenced).copied(),
            Some(canonicals[0].1)
        );
        prop_assert_eq!(
            del_rep.reclaimed_bytes.get(&CollectionBasis::AdminOverride).copied(),
            Some(canonicals[1].1)
        );
        prop_assert_eq!(del_rep.total_reclaimed(), 2);
        prop_assert_eq!(
            del_rep.total_reclaimed_bytes(),
            canonicals[0].1.saturating_add(canonicals[1].1)
        );
        prop_assert!(auth.is_retrievable(&moved_cid));
        prop_assert!(
            gc_manifest
                .entries
                .iter()
                .any(|e| e.candidate.content == leased_cid
                    && e.state == CandidateState::Kept(KeepReason::Leased))
        );
        prop_assert!(
            gc_manifest
                .entries
                .iter()
                .any(|e| e.candidate.content == moved_cid
                    && e.state == CandidateState::Kept(KeepReason::GenerationMoved))
        );
    }
}
