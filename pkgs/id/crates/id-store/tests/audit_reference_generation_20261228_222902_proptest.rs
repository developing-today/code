//! Property-based audit suite for `id_store::reference_generation`.
//!
//! Run telemetry:
//! - Active runtime model: Gemini (runtime exposes only the generic name `Gemini`)
//! - UTC timestamp: 2026-12-28T22:29:02Z
//! - Local timestamp: 2026-12-28T16:29:02-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-28T22:29:02Z|2026-12-28T16:29:02-06:00`
//! - Target module: `pkgs/id/crates/id-store/src/reference_generation.rs` (Rank #01, `03cf22e0f76e`)
//!
//! Invariants covered:
//! 1. Canonical payload mismatches and duplicate registrations reject with
//!    `CanonicalMismatch` / `AlreadyRegistered` while leaving authority state
//!    unchanged, and `PhysicalKey::render` matches `gen/<hex>/<gen>`.
//! 2. `fence_tombstone` enforces strict blocker precedence
//!    (`StillReferenced` > `IntentsPending` > `LeasesActive`) and exact strict
//!    lease expiry (`now_tick < until_tick` blocks; `now_tick == until_tick`
//!    allows fencing).
//! 3. Aborted resurrections permanently burn their allocated generations in
//!    `GenerationPhase::Allocated`, never reuse keys, and keep `issued_keys`
//!    strictly monotonic while preserving `CanonicalId`.
//! 4. Physical deletion refuses with `DeletionDisabled` unless both proof
//!    flags are attested, respects `fenced_at_tick.saturating_add(grace_ticks)`
//!    boundaries, and rejects double deletion with `WrongPhase`.
//! 5. Stale/tampered fences reject with `StaleFence`, and a valid delayed
//!    delete of generation `g` leaves a resurrected `g+1` live and retrievable
//!    both before and after cloning (restart equivalence).
//! 6. Intent commits and fences are mutually atomic, unopened intents reject
//!    with `UnknownIntent`, and ordinary writer calls reject with `Tombstoned`
//!    after fencing.

use std::collections::BTreeSet;

use id_store::reference_generation::{
    CanonicalId, GenerationAuthority, GenerationError, GenerationFence, GenerationPhase,
    PhysicalKey,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_canonical_mismatch_and_already_registered_preserve_state(
        content_id in any::<[u8; 32]>(),
        payload_a in any::<[u8; 32]>(),
        payload_b in any::<[u8; 32]>(),
        intent_id in any::<[u8; 32]>(),
        ref_id in any::<[u8; 32]>(),
        lease_id in any::<[u8; 32]>(),
    ) {
        prop_assume!(payload_a != payload_b);
        let canon_a = CanonicalId {
            content_id,
            payload_id: payload_a,
        };
        let canon_b = CanonicalId {
            content_id,
            payload_id: payload_b,
        };

        let mut auth = GenerationAuthority::new();
        let key0 = auth
            .register(canon_a)
            .map_err(|err| TestCaseError::fail(format!("register failed: {err}")))?;
        prop_assert_eq!(
            key0,
            PhysicalKey {
                content_id,
                generation: 0,
            }
        );
        prop_assert_eq!(key0.render(), format!("gen/{}/0", hex::encode(content_id)));
        prop_assert_eq!(auth.canonical(&content_id), Some(canon_a));

        let snapshot = auth.clone();
        prop_assert_eq!(
            auth.register(canon_a),
            Err(GenerationError::AlreadyRegistered(content_id))
        );
        prop_assert_eq!(
            auth.register(canon_b),
            Err(GenerationError::AlreadyRegistered(content_id))
        );
        prop_assert_eq!(
            auth.current_generation(&canon_b),
            Err(GenerationError::CanonicalMismatch(content_id))
        );
        prop_assert_eq!(
            auth.current_key(&canon_b),
            Err(GenerationError::CanonicalMismatch(content_id))
        );
        prop_assert_eq!(
            auth.phase(&canon_b, 0),
            Err(GenerationError::CanonicalMismatch(content_id))
        );
        prop_assert_eq!(
            auth.issued_keys(&canon_b),
            Err(GenerationError::CanonicalMismatch(content_id))
        );
        prop_assert!(!auth.is_retrievable(&canon_b));
        prop_assert_eq!(
            auth.ordinary_put(&canon_b),
            Err(GenerationError::CanonicalMismatch(content_id))
        );
        prop_assert_eq!(
            auth.open_intent(&canon_b, intent_id),
            Err(GenerationError::CanonicalMismatch(content_id))
        );
        prop_assert_eq!(
            auth.commit_reference(&canon_b, ref_id),
            Err(GenerationError::CanonicalMismatch(content_id))
        );
        prop_assert_eq!(
            auth.acquire_lease(&canon_b, lease_id, 100),
            Err(GenerationError::CanonicalMismatch(content_id))
        );
        prop_assert_eq!(
            auth.fence_tombstone(&canon_b, 100),
            Err(GenerationError::CanonicalMismatch(content_id))
        );
        prop_assert_eq!(
            auth.begin_resurrection(&canon_b),
            Err(GenerationError::CanonicalMismatch(content_id))
        );
        prop_assert_eq!(auth, snapshot);
    }

    #[test]
    fn prop_fence_blocker_precedence_and_lease_expiry_boundary(
        content_id in any::<[u8; 32]>(),
        payload_id in any::<[u8; 32]>(),
        ref_id in any::<[u8; 32]>(),
        intent_id in any::<[u8; 32]>(),
        lease_id in any::<[u8; 32]>(),
        until_tick in 1u64..=100_000u64,
    ) {
        let canon = CanonicalId {
            content_id,
            payload_id,
        };
        let mut auth = GenerationAuthority::new();
        let key0 = auth
            .register(canon)
            .map_err(|err| TestCaseError::fail(format!("register failed: {err}")))?;

        auth.commit_reference(&canon, ref_id)
            .map_err(|err| TestCaseError::fail(format!("commit_reference failed: {err}")))?;
        auth.open_intent(&canon, intent_id)
            .map_err(|err| TestCaseError::fail(format!("open_intent failed: {err}")))?;
        auth.acquire_lease(&canon, lease_id, until_tick)
            .map_err(|err| TestCaseError::fail(format!("acquire_lease failed: {err}")))?;

        let before_expiry = until_tick.saturating_sub(1);

        // 1. Live reference blocks first.
        prop_assert_eq!(
            auth.fence_tombstone(&canon, before_expiry),
            Err(GenerationError::StillReferenced(content_id))
        );

        // 2. After removing reference, open intent blocks next.
        let removed = auth
            .remove_reference(&canon, &ref_id)
            .map_err(|err| TestCaseError::fail(format!("remove_reference failed: {err}")))?;
        prop_assert!(removed);
        prop_assert_eq!(
            auth.fence_tombstone(&canon, before_expiry),
            Err(GenerationError::IntentsPending(content_id))
        );

        // 3. After aborting intent, active lease blocks strictly before until_tick.
        auth.abort_intent(&canon, &intent_id)
            .map_err(|err| TestCaseError::fail(format!("abort_intent failed: {err}")))?;
        prop_assert_eq!(
            auth.fence_tombstone(&canon, before_expiry),
            Err(GenerationError::LeasesActive(content_id))
        );

        // 4. At exact until_tick, lease is expired and fence succeeds.
        let fence = auth
            .fence_tombstone(&canon, until_tick)
            .map_err(|err| TestCaseError::fail(format!("fence_tombstone failed: {err}")))?;
        prop_assert_eq!(fence.content, canon);
        prop_assert_eq!(fence.generation, 0);
        prop_assert_eq!(fence.key, key0);
        prop_assert_eq!(fence.fenced_at_tick, until_tick);
        prop_assert_eq!(
            auth.phase(&canon, 0)
                .map_err(|err| TestCaseError::fail(format!("phase failed: {err}")))?,
            Some(GenerationPhase::Tombstoned)
        );
        prop_assert!(!auth.is_retrievable(&canon));
        prop_assert!(auth.key_retrievable(&key0));
    }

    #[test]
    fn prop_aborted_resurrections_burn_generations_monotonically_without_reuse(
        content_id in any::<[u8; 32]>(),
        payload_id in any::<[u8; 32]>(),
        aborts in 1usize..=5usize,
        fence_tick in 0u64..=10_000u64,
    ) {
        let canon = CanonicalId {
            content_id,
            payload_id,
        };
        let mut auth = GenerationAuthority::new();
        let _key0 = auth
            .register(canon)
            .map_err(|err| TestCaseError::fail(format!("register failed: {err}")))?;

        // Cannot resurrect while Live.
        prop_assert_eq!(
            auth.begin_resurrection(&canon),
            Err(GenerationError::WrongPhase {
                generation: 0,
                phase: GenerationPhase::Live,
            })
        );

        let _fence = auth
            .fence_tombstone(&canon, fence_tick)
            .map_err(|err| TestCaseError::fail(format!("fence failed: {err}")))?;

        let mut burned_gens = Vec::new();
        for step in 1..=aborts {
            let expected_gen = u64::try_from(step)
                .map_err(|err| TestCaseError::fail(format!("gen conversion failed: {err}")))?;
            let alloc_key = auth
                .begin_resurrection(&canon)
                .map_err(|err| TestCaseError::fail(format!("begin_resurrection failed: {err}")))?;
            prop_assert_eq!(alloc_key.generation, expected_gen);
            prop_assert!(!auth.key_retrievable(&alloc_key));
            prop_assert_eq!(
                auth.begin_resurrection(&canon),
                Err(GenerationError::ResurrectionPending {
                    generation: expected_gen,
                })
            );

            auth.abort_resurrection(&canon)
                .map_err(|err| TestCaseError::fail(format!("abort_resurrection failed: {err}")))?;
            prop_assert_eq!(
                auth.abort_resurrection(&canon),
                Err(GenerationError::NoResurrectionPending)
            );
            prop_assert_eq!(
                auth.commit_resurrection(&canon),
                Err(GenerationError::NoResurrectionPending)
            );
            burned_gens.push(expected_gen);
        }

        let live_gen = u64::try_from(aborts + 1)
            .map_err(|err| TestCaseError::fail(format!("live_gen conversion failed: {err}")))?;
        let final_key = auth
            .begin_resurrection(&canon)
            .map_err(|err| TestCaseError::fail(format!("final begin failed: {err}")))?;
        prop_assert_eq!(final_key.generation, live_gen);

        let committed_key = auth
            .commit_resurrection(&canon)
            .map_err(|err| TestCaseError::fail(format!("commit_resurrection failed: {err}")))?;
        prop_assert_eq!(committed_key, final_key);
        prop_assert_eq!(
            auth.current_generation(&canon)
                .map_err(|err| TestCaseError::fail(format!("current_generation failed: {err}")))?,
            live_gen
        );
        prop_assert!(auth.is_retrievable(&canon));
        prop_assert!(auth.key_retrievable(&committed_key));
        prop_assert_eq!(auth.canonical(&content_id), Some(canon));

        for burned in burned_gens {
            prop_assert_eq!(
                auth.phase(&canon, burned)
                    .map_err(|err| TestCaseError::fail(format!("burned phase failed: {err}")))?,
                Some(GenerationPhase::Allocated)
            );
        }

        let issued = auth
            .issued_keys(&canon)
            .map_err(|err| TestCaseError::fail(format!("issued_keys failed: {err}")))?;
        prop_assert_eq!(issued.len(), aborts + 2);
        let unique: BTreeSet<PhysicalKey> = issued.iter().copied().collect();
        prop_assert_eq!(unique.len(), issued.len());
    }

    #[test]
    fn prop_deletion_proof_gates_and_grace_period_saturating_boundary(
        content_id in any::<[u8; 32]>(),
        payload_id in any::<[u8; 32]>(),
        fenced_at_tick in 0u64..=100_000u64,
        grace_ticks in 1u64..=100_000u64,
        prove_fence_first in any::<bool>(),
    ) {
        let canon = CanonicalId {
            content_id,
            payload_id,
        };
        let mut auth = GenerationAuthority::new();
        let key0 = auth
            .register(canon)
            .map_err(|err| TestCaseError::fail(format!("register failed: {err}")))?;
        let fence = auth
            .fence_tombstone(&canon, fenced_at_tick)
            .map_err(|err| TestCaseError::fail(format!("fence failed: {err}")))?;

        let eligible = fenced_at_tick.saturating_add(grace_ticks);

        // Neither proof attested -> DeletionDisabled, state untouched.
        prop_assert!(!auth.deletion_enabled());
        let before = auth.clone();
        prop_assert_eq!(
            auth.delete_object(&key0, &fence, eligible, grace_ticks),
            Err(GenerationError::DeletionDisabled)
        );
        prop_assert_eq!(&auth, &before);

        // Only one proof attested -> still DeletionDisabled.
        if prove_fence_first {
            auth.attest_fence_proven();
        } else {
            auth.attest_non_reuse_proven();
        }
        prop_assert!(!auth.deletion_enabled());
        let before_half = auth.clone();
        prop_assert_eq!(
            auth.delete_object(&key0, &fence, eligible, grace_ticks),
            Err(GenerationError::DeletionDisabled)
        );
        prop_assert_eq!(&auth, &before_half);

        // Second proof attested -> deletion enabled.
        if prove_fence_first {
            auth.attest_non_reuse_proven();
        } else {
            auth.attest_fence_proven();
        }
        prop_assert!(auth.deletion_enabled());

        // One tick before eligible -> GraceNotElapsed.
        let too_early = eligible.saturating_sub(1);
        prop_assert_eq!(
            auth.delete_object(&key0, &fence, too_early, grace_ticks),
            Err(GenerationError::GraceNotElapsed {
                generation: 0,
                eligible_at_tick: eligible,
            })
        );
        prop_assert!(auth.key_retrievable(&key0));

        // Exact eligible tick -> Deleted.
        auth.delete_object(&key0, &fence, eligible, grace_ticks)
            .map_err(|err| TestCaseError::fail(format!("delete_object failed: {err}")))?;
        prop_assert_eq!(
            auth.phase(&canon, 0)
                .map_err(|err| TestCaseError::fail(format!("phase failed: {err}")))?,
            Some(GenerationPhase::Deleted)
        );
        prop_assert!(!auth.key_retrievable(&key0));

        // Double delete -> WrongPhase(Deleted).
        prop_assert_eq!(
            auth.delete_object(&key0, &fence, eligible, grace_ticks),
            Err(GenerationError::WrongPhase {
                generation: 0,
                phase: GenerationPhase::Deleted,
            })
        );
    }

    #[test]
    fn prop_stale_fence_and_delayed_delete_never_harm_resurrected_generation(
        content_id in any::<[u8; 32]>(),
        payload_id in any::<[u8; 32]>(),
        fenced_at_tick in 1u64..=50_000u64,
        grace_ticks in 0u64..=50_000u64,
    ) {
        let canon = CanonicalId {
            content_id,
            payload_id,
        };
        let mut auth = GenerationAuthority::new();
        auth.attest_fence_proven();
        auth.attest_non_reuse_proven();

        let key0 = auth
            .register(canon)
            .map_err(|err| TestCaseError::fail(format!("register failed: {err}")))?;
        let fence0 = auth
            .fence_tombstone(&canon, fenced_at_tick)
            .map_err(|err| TestCaseError::fail(format!("fence0 failed: {err}")))?;

        let _alloc1 = auth
            .begin_resurrection(&canon)
            .map_err(|err| TestCaseError::fail(format!("begin_resurrection failed: {err}")))?;
        let key1 = auth
            .commit_resurrection(&canon)
            .map_err(|err| TestCaseError::fail(format!("commit_resurrection failed: {err}")))?;

        // Model restart by cloning authority.
        let mut restarted = auth.clone();
        let delete_tick = fenced_at_tick.saturating_add(grace_ticks);

        // Presenting fence0 against live key1 rejects with WrongPhase.
        prop_assert_eq!(
            restarted.delete_object(&key1, &fence0, delete_tick, grace_ticks),
            Err(GenerationError::WrongPhase {
                generation: 1,
                phase: GenerationPhase::Live,
            })
        );

        // Presenting a tampered fence against key0 rejects with StaleFence.
        let tampered_fence = GenerationFence {
            fenced_at_tick: fenced_at_tick.saturating_sub(1),
            ..fence0
        };
        prop_assert_eq!(
            restarted.delete_object(&key0, &tampered_fence, delete_tick, grace_ticks),
            Err(GenerationError::StaleFence {
                presented: tampered_fence,
                recorded: fence0,
            })
        );

        // Valid delayed delete of gen 0 leaves resurrected gen 1 live and retrievable.
        restarted
            .delete_object(&key0, &fence0, delete_tick, grace_ticks)
            .map_err(|err| TestCaseError::fail(format!("delayed delete failed: {err}")))?;
        prop_assert!(!restarted.key_retrievable(&key0));
        prop_assert!(restarted.key_retrievable(&key1));
        prop_assert!(restarted.is_retrievable(&canon));
        prop_assert_eq!(
            restarted
                .current_key(&canon)
                .map_err(|err| TestCaseError::fail(format!("current_key failed: {err}")))?,
            key1
        );
    }

    #[test]
    fn prop_commit_intent_vs_fence_atomicity_and_unknown_intent_rejection(
        content_id in any::<[u8; 32]>(),
        payload_id in any::<[u8; 32]>(),
        intent_id in any::<[u8; 32]>(),
        other_intent_id in any::<[u8; 32]>(),
        ref_id in any::<[u8; 32]>(),
        lease_id in any::<[u8; 32]>(),
        fence_first in any::<bool>(),
    ) {
        prop_assume!(intent_id != other_intent_id);
        let canon = CanonicalId {
            content_id,
            payload_id,
        };
        let mut auth = GenerationAuthority::new();
        let _key0 = auth
            .register(canon)
            .map_err(|err| TestCaseError::fail(format!("register failed: {err}")))?;

        prop_assert_eq!(
            auth.commit_intent(&canon, &other_intent_id, ref_id),
            Err(GenerationError::UnknownIntent(other_intent_id))
        );
        prop_assert_eq!(
            auth.abort_intent(&canon, &other_intent_id),
            Err(GenerationError::UnknownIntent(other_intent_id))
        );

        if fence_first {
            let _fence = auth
                .fence_tombstone(&canon, 10)
                .map_err(|err| TestCaseError::fail(format!("fence_first failed: {err}")))?;
            prop_assert_eq!(
                auth.open_intent(&canon, intent_id),
                Err(GenerationError::Tombstoned { generation: 0 })
            );
            prop_assert_eq!(
                auth.commit_intent(&canon, &intent_id, ref_id),
                Err(GenerationError::Tombstoned { generation: 0 })
            );
            prop_assert_eq!(
                auth.commit_reference(&canon, ref_id),
                Err(GenerationError::Tombstoned { generation: 0 })
            );
            prop_assert_eq!(
                auth.acquire_lease(&canon, lease_id, 50),
                Err(GenerationError::Tombstoned { generation: 0 })
            );
            prop_assert_eq!(
                auth.ordinary_put(&canon),
                Err(GenerationError::Tombstoned { generation: 0 })
            );
        } else {
            auth.open_intent(&canon, intent_id)
                .map_err(|err| TestCaseError::fail(format!("open_intent failed: {err}")))?;
            prop_assert_eq!(
                auth.fence_tombstone(&canon, 10),
                Err(GenerationError::IntentsPending(content_id))
            );
            auth.commit_intent(&canon, &intent_id, ref_id)
                .map_err(|err| TestCaseError::fail(format!("commit_intent failed: {err}")))?;
            prop_assert_eq!(
                auth.fence_tombstone(&canon, 10),
                Err(GenerationError::StillReferenced(content_id))
            );
            let first_rm = auth
                .remove_reference(&canon, &ref_id)
                .map_err(|err| TestCaseError::fail(format!("first remove failed: {err}")))?;
            let second_rm = auth
                .remove_reference(&canon, &ref_id)
                .map_err(|err| TestCaseError::fail(format!("second remove failed: {err}")))?;
            prop_assert!(first_rm);
            prop_assert!(!second_rm);
            let fence = auth
                .fence_tombstone(&canon, 10)
                .map_err(|err| TestCaseError::fail(format!("fence after rm failed: {err}")))?;
            prop_assert_eq!(fence.generation, 0);
        }
    }
}
