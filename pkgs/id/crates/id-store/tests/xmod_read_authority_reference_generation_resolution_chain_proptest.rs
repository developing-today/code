//! Cross-module property-based integration tests spanning `read_authority`,
//! `reference_generation`, and `resolution_chain` (Refs #4405).
//!
//! Properties exercised:
//! 1. `resolve_read` four-level precedence (`Object > UserDefault > ServerConfig > Public`)
//!    and `role_for` owner-Admin invariance plus group-cap / user-max composition.
//! 2. `GenerationAuthority::fence_tombstone` fail-closed guards against active
//!    references (`StillReferenced`), open intents (`IntentsPending`), and unexpired
//!    leases (`LeasesActive`).
//! 3. `GenerationAuthority` resurrection lifecycle (`ordinary_put` blocked while
//!    tombstoned, `abort_resurrection` burns generation, `begin_resurrection` +
//!    `commit_resurrection` issues distinct `PhysicalKey`), and `delete_object`
//!    grace-window / delayed-delete isolation.
//! 4. `resolve_priority` skipping empty/unauthorized upstreams and preserving
//!    deterministic `candidate_id` digest ordering across collisions.
//! 5. `resolve_quorum` fail-closed policy bounds (`required == 0`, `required > len`),
//!    distinct-upstream agreement counting, and earliest-upstream tie-breaking.
//! 6. Cross-module bridge: resolving a signed `NameCandidate` target via
//!    `resolution_chain` into a `CanonicalId` registered in `GenerationAuthority`,
//!    gated by `read_authority`, and verifying tombstone isolation.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_store::name_candidates::{
    ComparisonProfile, NameCandidate, NameCandidateError, NameCandidateStore, NamePath,
};
use id_store::note_checkpoints::{GroupRoles, NoteAccess, NoteGrant, NotePrincipal, NoteRole};
use id_store::read_authority::{ReadDefaults, ReadLevel, resolve_read, role_for};
use id_store::reference_generation::{
    CanonicalId, GenerationAuthority, GenerationError, GenerationPhase,
};
use id_store::resolution_chain::{
    QuorumPolicy, UpstreamCandidates, resolve_priority, resolve_quorum,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn sign_candidate(
    name: &str,
    target: &[u8],
    source: &str,
    seed: u8,
) -> Result<NameCandidate, TestCaseError> {
    let signer = SigningKey::from_bytes(&[seed; 32]);
    let path = NamePath::new([name], ComparisonProfile::Exact)
        .map_err(|err| TestCaseError::fail(format!("NamePath::new failed: {err}")))?;
    NameCandidate::sign(path, target.to_vec(), source, "worlds", 1, &signer)
        .map_err(|err| TestCaseError::fail(format!("NameCandidate::sign failed: {err}")))
}

fn signer_set(seeds: &[u8]) -> BTreeSet<[u8; 32]> {
    seeds
        .iter()
        .map(|&s| SigningKey::from_bytes(&[s; 32]).verifying_key().to_bytes())
        .collect()
}

fn role_from_u8(v: u8) -> NoteRole {
    match v % 3 {
        0 => NoteRole::Read,
        1 => NoteRole::Write,
        _ => NoteRole::Admin,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `resolve_read` obeys strict `Object > UserDefault > ServerConfig > Public`
    /// precedence, and `role_for` preserves owner Admin invariance plus
    /// `max(user_grant, min(group_member_role, group_grant))`.
    #[test]
    fn read_authority_level_precedence_and_owner_invariance(
        owner in any::<[u8; 32]>(),
        reader in any::<[u8; 32]>(),
        group_bytes in any::<[u8; 32]>(),
        has_object in any::<bool>(),
        has_user in any::<bool>(),
        has_server in any::<bool>(),
        user_role_raw in any::<u8>(),
        group_grant_raw in any::<u8>(),
        group_member_raw in any::<u8>(),
    ) {
        prop_assume!(owner != reader);
        let group = Hash::from_bytes(group_bytes);
        let user_role = role_from_u8(user_role_raw);
        let group_grant_role = role_from_u8(group_grant_raw);
        let group_member_role = role_from_u8(group_member_raw);

        let obj_policy = NoteAccess::Scoped(vec![NoteGrant {
            principal: NotePrincipal::User(reader),
            role: user_role,
        }]);
        let user_policy = NoteAccess::Scoped(vec![NoteGrant {
            principal: NotePrincipal::Group(group),
            role: group_grant_role,
        }]);
        let server_policy = NoteAccess::Scoped(Vec::new());

        let defaults = ReadDefaults {
            user_default: has_user.then(|| user_policy.clone()),
            server_default: has_server.then(|| server_policy.clone()),
        };

        let resolved = resolve_read(has_object.then_some(&obj_policy), &defaults);
        if has_object {
            prop_assert_eq!(resolved.level, ReadLevel::Object);
            prop_assert_eq!(resolved.access.clone(), obj_policy);
        } else if has_user {
            prop_assert_eq!(resolved.level, ReadLevel::UserDefault);
            prop_assert_eq!(resolved.access.clone(), user_policy);
        } else if has_server {
            prop_assert_eq!(resolved.level, ReadLevel::ServerConfig);
            prop_assert_eq!(resolved.access.clone(), server_policy);
        } else {
            prop_assert_eq!(resolved.level, ReadLevel::Public);
            prop_assert_eq!(resolved.access.clone(), NoteAccess::Public);
        }

        let groups = GroupRoles::new(move |g, m| {
            if g == group && m == reader {
                Some(group_member_role)
            } else {
                None
            }
        });

        // Owner always resolves to Admin regardless of resolved access policy.
        prop_assert_eq!(
            role_for(owner, &resolved.access, owner, &groups),
            Some(NoteRole::Admin)
        );

        // Combined policy checks max(user_role, min(group_member_role, group_grant_role)).
        let combined = NoteAccess::Scoped(vec![
            NoteGrant {
                principal: NotePrincipal::User(reader),
                role: user_role,
            },
            NoteGrant {
                principal: NotePrincipal::Group(group),
                role: group_grant_role,
            },
        ]);
        let expected_role = user_role.max(group_member_role.min(group_grant_role));
        prop_assert_eq!(
            role_for(owner, &combined, reader, &groups),
            Some(expected_role)
        );
    }

    /// `GenerationAuthority::fence_tombstone` fails closed while any reference,
    /// open upload intent, or unexpired lease exists, and succeeds once cleared.
    #[test]
    fn reference_generation_fence_guards_against_refs_intents_and_leases(
        content_id in any::<[u8; 32]>(),
        payload_id in any::<[u8; 32]>(),
        intent_id in any::<[u8; 32]>(),
        ref_id in any::<[u8; 32]>(),
        lease_id in any::<[u8; 32]>(),
        now_tick in 1_u64..100_000,
        lease_delta in 1_u64..10_000,
    ) {
        let canonical = CanonicalId {
            content_id,
            payload_id,
        };
        let mut auth = GenerationAuthority::new();
        let initial_key = auth
            .register(canonical)
            .map_err(|err| TestCaseError::fail(format!("register failed: {err}")))?;
        prop_assert_eq!(initial_key.generation, 0);
        prop_assert!(auth.is_retrievable(&canonical), "assertion failed");

        // 1. Open intent blocks fencing with IntentsPending.
        auth.open_intent(&canonical, intent_id)
            .map_err(|err| TestCaseError::fail(format!("open_intent failed: {err}")))?;
        prop_assert_eq!(
            auth.fence_tombstone(&canonical, now_tick),
            Err(GenerationError::IntentsPending(content_id))
        );

        // 2. Committing intent converts it to a live reference -> StillReferenced.
        auth.commit_intent(&canonical, &intent_id, ref_id)
            .map_err(|err| TestCaseError::fail(format!("commit_intent failed: {err}")))?;
        prop_assert_eq!(
            auth.fence_tombstone(&canonical, now_tick),
            Err(GenerationError::StillReferenced(content_id))
        );

        let removed = auth
            .remove_reference(&canonical, &ref_id)
            .map_err(|err| TestCaseError::fail(format!("remove_reference failed: {err}")))?;
        prop_assert!(removed, "assertion failed");

        // 3. Unexpired lease (until_tick > now_tick) blocks fencing with LeasesActive.
        let until_tick = now_tick.saturating_add(lease_delta);
        auth.acquire_lease(&canonical, lease_id, until_tick)
            .map_err(|err| TestCaseError::fail(format!("acquire_lease failed: {err}")))?;
        prop_assert_eq!(
            auth.fence_tombstone(&canonical, now_tick),
            Err(GenerationError::LeasesActive(content_id))
        );

        // 4. Once now_tick reaches until_tick, lease is expired and fence succeeds.
        let fence = auth
            .fence_tombstone(&canonical, until_tick)
            .map_err(|err| TestCaseError::fail(format!("fence_tombstone failed: {err}")))?;
        prop_assert_eq!(fence.generation, 0);
        prop_assert_eq!(fence.key, initial_key);
        prop_assert_eq!(fence.fenced_at_tick, until_tick);
        prop_assert!(!auth.is_retrievable(&canonical), "assertion failed");
    }

    /// Tombstoned content rejects `ordinary_put`, burns aborted resurrections,
    /// advances generation on committed resurrection, and isolates delayed
    /// `delete_object` of the prior generation from the newly resurrected generation.
    #[test]
    fn reference_generation_resurrection_and_delayed_delete_isolation(
        content_id in any::<[u8; 32]>(),
        payload_id in any::<[u8; 32]>(),
        fence_tick in 10_u64..100_000,
        grace_ticks in 1_u64..5_000,
    ) {
        let canonical = CanonicalId {
            content_id,
            payload_id,
        };
        let mut auth = GenerationAuthority::new();
        let key_g0 = auth
            .register(canonical)
            .map_err(|err| TestCaseError::fail(format!("register failed: {err}")))?;

        let fence_g0 = auth
            .fence_tombstone(&canonical, fence_tick)
            .map_err(|err| TestCaseError::fail(format!("fence_tombstone failed: {err}")))?;

        // Ordinary put must fail while tombstoned.
        prop_assert_eq!(
            auth.ordinary_put(&canonical),
            Err(GenerationError::Tombstoned { generation: 0 })
        );

        // Aborted resurrection allocates g1 and burns it without publishing.
        let key_g1_aborted = auth
            .begin_resurrection(&canonical)
            .map_err(|err| TestCaseError::fail(format!("begin_resurrection(1) failed: {err}")))?;
        prop_assert_eq!(key_g1_aborted.generation, 1);
        auth.abort_resurrection(&canonical)
            .map_err(|err| TestCaseError::fail(format!("abort_resurrection failed: {err}")))?;
        prop_assert_eq!(
            auth.phase(&canonical, 1),
            Ok(Some(GenerationPhase::Allocated))
        );
        prop_assert!(!auth.is_retrievable(&canonical), "assertion failed");

        // Second resurrection allocates g2 and commits it live.
        let key_g2 = auth
            .begin_resurrection(&canonical)
            .map_err(|err| TestCaseError::fail(format!("begin_resurrection(2) failed: {err}")))?;
        prop_assert_eq!(key_g2.generation, 2);
        prop_assert_ne!(key_g0, key_g2);
        let committed_g2 = auth
            .commit_resurrection(&canonical)
            .map_err(|err| TestCaseError::fail(format!("commit_resurrection failed: {err}")))?;
        prop_assert_eq!(committed_g2, key_g2);
        prop_assert!(auth.is_retrievable(&canonical), "assertion failed");
        prop_assert!(auth.key_retrievable(&key_g2), "assertion failed");
        // The tombstoned g0 bytes remain retrievable until the fenced
        // delete runs (documented on `GenerationAuthority::key_retrievable`).
        prop_assert!(auth.key_retrievable(&key_g0), "assertion failed");

        // Deletion is disabled until both attestations are proven.
        let eligible_tick = fence_tick.saturating_add(grace_ticks);
        prop_assert_eq!(
            auth.delete_object(&key_g0, &fence_g0, eligible_tick, grace_ticks),
            Err(GenerationError::DeletionDisabled)
        );
        auth.attest_fence_proven();
        auth.attest_non_reuse_proven();

        // Grace window is enforced strictly before eligible_tick.
        prop_assert_eq!(
            auth.delete_object(&key_g0, &fence_g0, eligible_tick - 1, grace_ticks),
            Err(GenerationError::GraceNotElapsed {
                generation: 0,
                eligible_at_tick: eligible_tick,
            })
        );

        // Deleting g0 at eligible_tick deletes g0 only; g2 stays Live & retrievable.
        auth.delete_object(&key_g0, &fence_g0, eligible_tick, grace_ticks)
            .map_err(|err| TestCaseError::fail(format!("delete_object failed: {err}")))?;
        prop_assert_eq!(auth.phase(&canonical, 0), Ok(Some(GenerationPhase::Deleted)));
        prop_assert_eq!(auth.phase(&canonical, 2), Ok(Some(GenerationPhase::Live)));
        prop_assert!(auth.is_retrievable(&canonical), "assertion failed");
        prop_assert!(auth.key_retrievable(&key_g2), "assertion failed");
    }

    /// `resolve_priority` skips empty or unauthorized upstreams, returns every
    /// authorized collision from the first matching upstream in deterministic
    /// `candidate_id` digest order, and ignores lower-priority upstreams.
    #[test]
    fn resolution_chain_priority_skips_empty_and_preserves_order(
        name in "[a-z][a-z0-9-]{1,12}",
        target_a in proptest::collection::vec(any::<u8>(), 1..32),
        target_b in proptest::collection::vec(any::<u8>(), 1..32),
        target_c in proptest::collection::vec(any::<u8>(), 1..32),
    ) {
        prop_assume!(target_a != target_b);
        let query = NamePath::new([name.as_str()], ComparisonProfile::Exact)
            .map_err(|err| TestCaseError::fail(format!("NamePath::new failed: {err}")))?;

        let mut unauthorized_store = NameCandidateStore::default();
        unauthorized_store
            .insert(sign_candidate(&name, &target_c, "untrusted", 9)?)
            .map_err(|err| TestCaseError::fail(format!("insert unauthorized failed: {err}")))?;

        let mut first_valid = NameCandidateStore::default();
        let cand_a = sign_candidate(&name, &target_a, "guild", 1)?;
        let cand_b = sign_candidate(&name, &target_b, "guild", 2)?;
        first_valid
            .insert(cand_a)
            .map_err(|err| TestCaseError::fail(format!("insert a failed: {err}")))?;
        first_valid
            .insert(cand_b)
            .map_err(|err| TestCaseError::fail(format!("insert b failed: {err}")))?;

        let mut lower_store = NameCandidateStore::default();
        lower_store
            .insert(sign_candidate(&name, &target_c, "public", 3)?)
            .map_err(|err| TestCaseError::fail(format!("insert c failed: {err}")))?;

        let empty_signers = BTreeSet::new();
        let valid_signers = signer_set(&[1, 2]);
        let lower_signers = signer_set(&[3]);

        let upstreams = [
            UpstreamCandidates {
                authority: "skipped-unauthorized",
                store: &unauthorized_store,
                authorized_signers: &empty_signers,
            },
            UpstreamCandidates {
                authority: "primary-guild",
                store: &first_valid,
                authorized_signers: &valid_signers,
            },
            UpstreamCandidates {
                authority: "fallback-public",
                store: &lower_store,
                authorized_signers: &lower_signers,
            },
        ];

        let matched = resolve_priority(&query, &upstreams)
            .map_err(|err| TestCaseError::fail(format!("resolve_priority failed: {err}")))?;
        let Some(matched) = matched else {
            return Err(TestCaseError::fail("expected priority match"));
        };
        prop_assert_eq!(matched.authority, "primary-guild");
        prop_assert_eq!(matched.candidates.len(), 2);

        // Candidates are strictly ordered by candidate_id digest.
        let id0 = matched.candidates[0]
            .candidate_id()
            .map_err(|err| TestCaseError::fail(format!("candidate_id(0) failed: {err}")))?;
        let id1 = matched.candidates[1]
            .candidate_id()
            .map_err(|err| TestCaseError::fail(format!("candidate_id(1) failed: {err}")))?;
        prop_assert!(id0.digest() <= id1.digest(), "assertion failed");
    }

    /// `resolve_quorum` rejects zero or oversized policies, counts distinct
    /// agreeing upstreams (not duplicate candidates from one upstream), and
    /// breaks quorum ties by earliest agreeing upstream then target bytes.
    #[test]
    fn resolution_chain_quorum_threshold_and_earliest_tiebreak(
        name in "[a-z][a-z0-9-]{1,12}",
        target_early in proptest::collection::vec(any::<u8>(), 1..24),
        target_late in proptest::collection::vec(any::<u8>(), 1..24),
    ) {
        prop_assume!(target_early != target_late);
        prop_assert!(matches!(
            QuorumPolicy::new(0),
            Err(NameCandidateError::Invalid(_))
        ), "assertion failed");

        let query = NamePath::new([name.as_str()], ComparisonProfile::Exact)
            .map_err(|err| TestCaseError::fail(format!("NamePath::new failed: {err}")))?;

        let mut u0 = NameCandidateStore::default();
        u0.insert(sign_candidate(&name, &target_early, "u0", 1)?)
            .map_err(|err| TestCaseError::fail(format!("u0 insert failed: {err}")))?;

        let mut u1 = NameCandidateStore::default();
        u1.insert(sign_candidate(&name, &target_late, "u1", 2)?)
            .map_err(|err| TestCaseError::fail(format!("u1 insert failed: {err}")))?;

        let mut u2 = NameCandidateStore::default();
        u2.insert(sign_candidate(&name, &target_early, "u2", 3)?)
            .map_err(|err| TestCaseError::fail(format!("u2 insert early failed: {err}")))?;
        u2.insert(sign_candidate(&name, &target_late, "u2", 4)?)
            .map_err(|err| TestCaseError::fail(format!("u2 insert late failed: {err}")))?;

        let s0 = signer_set(&[1]);
        let s1 = signer_set(&[2]);
        let s2 = signer_set(&[3, 4]);

        let upstreams = [
            UpstreamCandidates {
                authority: "auth-0",
                store: &u0,
                authorized_signers: &s0,
            },
            UpstreamCandidates {
                authority: "auth-1",
                store: &u1,
                authorized_signers: &s1,
            },
            UpstreamCandidates {
                authority: "auth-2",
                store: &u2,
                authorized_signers: &s2,
            },
        ];

        // Quorum > upstreams.len() fails closed.
        let too_large = QuorumPolicy::new(4)
            .map_err(|err| TestCaseError::fail(format!("QuorumPolicy::new(4) failed: {err}")))?;
        prop_assert!(matches!(
            resolve_quorum(&query, &upstreams, too_large),
            Err(NameCandidateError::Invalid(_))
        ), "assertion failed");

        // Quorum == 3 has no 3-way agreement -> None.
        let strict_three = QuorumPolicy::new(3)
            .map_err(|err| TestCaseError::fail(format!("QuorumPolicy::new(3) failed: {err}")))?;
        prop_assert_eq!(resolve_quorum(&query, &upstreams, strict_three), Ok(None));

        // Quorum == 2: both targets have 2 agreeing upstreams; auth-0 < auth-1 wins.
        let two = QuorumPolicy::new(2)
            .map_err(|err| TestCaseError::fail(format!("QuorumPolicy::new(2) failed: {err}")))?;
        let winner = resolve_quorum(&query, &upstreams, two)
            .map_err(|err| TestCaseError::fail(format!("resolve_quorum(2) failed: {err}")))?;
        let Some(winner) = winner else {
            return Err(TestCaseError::fail("expected quorum=2 winner"));
        };
        prop_assert_eq!(winner.target, target_early);
        prop_assert_eq!(
            winner.agreeing_authorities,
            vec!["auth-0".to_owned(), "auth-2".to_owned()]
        );
    }

    /// Cross-module bridge: a 32-byte `ContentId` resolved by `resolve_quorum`
    /// registers cleanly in `GenerationAuthority`, is gated by `resolve_read` +
    /// `role_for`, and tombstoning flips retrievability without disturbing
    /// pure name-resolution or read-authority decisions.
    #[test]
    fn xmod_resolution_chain_to_generation_authority_and_read_gate(
        name in "[a-z][a-z0-9-]{1,12}",
        content_id in any::<[u8; 32]>(),
        payload_id in any::<[u8; 32]>(),
        owner in any::<[u8; 32]>(),
        reader in any::<[u8; 32]>(),
        fence_tick in 1_u64..50_000,
    ) {
        prop_assume!(owner != reader);
        let query = NamePath::new([name.as_str()], ComparisonProfile::Exact)
            .map_err(|err| TestCaseError::fail(format!("NamePath::new failed: {err}")))?;

        let mut u0 = NameCandidateStore::default();
        u0.insert(sign_candidate(&name, &content_id, "mirror-a", 5)?)
            .map_err(|err| TestCaseError::fail(format!("u0 insert failed: {err}")))?;
        let mut u1 = NameCandidateStore::default();
        u1.insert(sign_candidate(&name, &content_id, "mirror-b", 6)?)
            .map_err(|err| TestCaseError::fail(format!("u1 insert failed: {err}")))?;
        let s0 = signer_set(&[5]);
        let s1 = signer_set(&[6]);
        let upstreams = [
            UpstreamCandidates {
                authority: "mirror-a",
                store: &u0,
                authorized_signers: &s0,
            },
            UpstreamCandidates {
                authority: "mirror-b",
                store: &u1,
                authorized_signers: &s1,
            },
        ];

        let policy = QuorumPolicy::new(2)
            .map_err(|err| TestCaseError::fail(format!("QuorumPolicy::new(2) failed: {err}")))?;
        let resolved = resolve_quorum(&query, &upstreams, policy)
            .map_err(|err| TestCaseError::fail(format!("resolve_quorum failed: {err}")))?;
        let Some(resolved) = resolved else {
            return Err(TestCaseError::fail("expected quorum match"));
        };
        let resolved_id: [u8; 32] = resolved
            .target
            .as_slice()
            .try_into()
            .map_err(|_| TestCaseError::fail("resolved target was not 32 bytes"))?;
        prop_assert_eq!(resolved_id, content_id);

        let canonical = CanonicalId {
            content_id: resolved_id,
            payload_id,
        };
        let mut auth = GenerationAuthority::new();
        let key = auth
            .register(canonical)
            .map_err(|err| TestCaseError::fail(format!("register failed: {err}")))?;
        prop_assert!(auth.key_retrievable(&key), "assertion failed");

        // Scoped default denies ungranted reader while allowing owner.
        let defaults = ReadDefaults::user(NoteAccess::Scoped(Vec::new()));
        let read_decision = resolve_read(None, &defaults);
        prop_assert_eq!(read_decision.level, ReadLevel::UserDefault);
        let groups = GroupRoles::none();
        prop_assert_eq!(role_for(owner, &read_decision.access, reader, &groups), None);
        prop_assert_eq!(
            role_for(owner, &read_decision.access, owner, &groups),
            Some(NoteRole::Admin)
        );

        // Tombstoning the resolved content flips retrievability cleanly.
        let fence = auth
            .fence_tombstone(&canonical, fence_tick)
            .map_err(|err| TestCaseError::fail(format!("fence_tombstone failed: {err}")))?;
        prop_assert_eq!(fence.key, key);
        prop_assert!(!auth.is_retrievable(&canonical), "assertion failed");
    }
}
