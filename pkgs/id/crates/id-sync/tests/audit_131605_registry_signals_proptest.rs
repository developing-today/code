//! Property-based tests for `id_sync::registry_signals`.
//!
//! Covers curator expiry and visibility boundaries, relisting and contested
//! world signal invariants, continuity ordering, `span_seconds`, clock
//! regression detection, equivocation reporting, and tampered-signature
//! rejection in `SignalLists::verified`.
//!
//! Refs #18466.

use anyhow::Result;
use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_signals::{HistoryState, SignalLists};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_600_000;

fn to_prop_err(err: impl std::fmt::Display) -> TestCaseError {
    TestCaseError::fail(format!("{err}"))
}

fn world_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn world_id(seed: u8) -> [u8; 32] {
    world_key(seed).verifying_key().to_bytes()
}

fn make_registry(seed: u8, policy: &str) -> Result<Registry> {
    Registry::new(SigningKey::from_bytes(&[seed; 32]), policy)
}

fn make_announcement(
    seed: u8,
    seq: u64,
    issued_at: u64,
    expires_at: u64,
    visibility: Visibility,
    description: &str,
) -> Result<SignedAnnouncement> {
    let key = world_key(seed);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: String::from("Beacon"),
            description: String::from(description),
            subject: Subject::Endpoint {
                node_id: [9; 32],
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: vec![String::from("sync")],
            visibility,
            issued_at,
            expires_at,
            seq,
            facts_hash: None,
        },
    )
}

fn resign_list(mut list: SignedRegistryList, reg_seed: u8) -> Result<SignedRegistryList> {
    let signing = SigningKey::from_bytes(&[reg_seed; 32]);
    let body = list.list.encode_body()?;
    list.signature = signing.sign(&body).to_bytes();
    Ok(list)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `curators(wid, now)` includes a world strictly when `now < expires_at`
    /// and `visibility == Visibility::Listed`, and excludes it at `now == expires_at`
    /// or after expiry. An unlisted announcement never reaches `curators`:
    /// `Registry::include` refuses it at submission, so the registry that
    /// was offered it publishes an empty list.
    #[test]
    fn prop_curators_respect_expiry_and_visibility_boundaries(
        reg_seed in 1_u8..=40,
        world_seed in 41_u8..=80,
        seq in 1_u64..=500,
        ttl in 10_u64..=86_400,
        extra_past in 1_u64..=10_000,
    ) {
        let wid = world_id(world_seed);
        let issued_at = BASE_NOW;
        let expires_at = BASE_NOW + ttl;

        let mut reg = make_registry(reg_seed, "open").map_err(to_prop_err)?;
        let listed = make_announcement(
            world_seed,
            seq,
            issued_at,
            expires_at,
            Visibility::Listed,
            "listed",
        )
        .map_err(to_prop_err)?;
        reg.include(listed, issued_at + 1).map_err(to_prop_err)?;
        let snap = reg.publish(issued_at + 2).map_err(to_prop_err)?;

        let lists = vec![snap];
        let signals = SignalLists::verified(&lists).map_err(to_prop_err)?;

        let active = signals.curators(&wid, expires_at - 1);
        prop_assert_eq!(active.len(), 1);
        prop_assert_eq!(active[0].announcement_seq, seq);

        prop_assert!(signals.curators(&wid, expires_at).is_empty());
        prop_assert!(signals.curators(&wid, expires_at + extra_past).is_empty());

        // Unlisted announcement must never appear in `curators`.
        // Production refuses it one step earlier, at submission:
        // `Registry::include` (crates/id-sync/src/registry.rs:360-364)
        // runs `verify_at(now)` and then bails with "an unlisted
        // announcement is never submitted to a registry" when the
        // visibility is not `Listed` — the same rule production's own
        // `inclusion_rules` test asserts (registry.rs:838-842). At
        // `issued_at + 1` this announcement is otherwise live
        // (`ttl >= 10`), so the refusal is the visibility rule, not
        // expiry. The offered registry therefore publishes empty.
        let mut reg_u = make_registry(reg_seed.wrapping_add(100), "unlisted").map_err(to_prop_err)?;
        let unlisted = make_announcement(
            world_seed,
            seq + 1,
            issued_at,
            expires_at,
            Visibility::Unlisted,
            "unlisted",
        )
        .map_err(to_prop_err)?;
        let include_outcome = reg_u.include(unlisted, issued_at + 1);
        let include_err_text = match &include_outcome {
            Ok(_) => String::new(),
            Err(err) => format!("{err}"),
        };
        prop_assert!(
            include_outcome.is_err(),
            "Registry::include must refuse an unlisted announcement"
        );
        prop_assert!(
            include_err_text
                .contains("an unlisted announcement is never submitted to a registry"),
            "include refusal must name the unlisted rule"
        );
        let snap_u = reg_u.publish(issued_at + 2).map_err(to_prop_err)?;
        let unlisted_lists = vec![snap_u];
        let unlisted_signals = SignalLists::verified(&unlisted_lists).map_err(to_prop_err)?;
        prop_assert!(unlisted_signals.curators(&wid, issued_at + 5).is_empty());
    }

    /// Relisting a world sets `RegistryHistory::relisted()` to `true`, and
    /// concurrent delisting on one registry while another still lists an
    /// unexpired announcement marks `WorldSignals::contested` as `true` until expiry.
    #[test]
    fn prop_history_relisted_and_contested_invariants(
        reg_a_seed in 1_u8..=40,
        reg_b_seed in 41_u8..=80,
        world_seed in 81_u8..=120,
        ttl in 100_u64..=10_000,
    ) {
        let wid = world_id(world_seed);
        let expires_at = BASE_NOW + ttl;

        let mut reg_a = make_registry(reg_a_seed, "strict").map_err(to_prop_err)?;
        let ann1 = make_announcement(world_seed, 1, BASE_NOW, expires_at, Visibility::Listed, "v1")
            .map_err(to_prop_err)?;
        reg_a.include(ann1.clone(), BASE_NOW + 1).map_err(to_prop_err)?;
        let a1 = reg_a.publish(BASE_NOW + 2).map_err(to_prop_err)?;

        reg_a.delist(wid, "policy-review", BASE_NOW + 3).map_err(to_prop_err)?;
        let a2 = reg_a.publish(BASE_NOW + 4).map_err(to_prop_err)?;

        let mut reg_b = make_registry(reg_b_seed, "permissive").map_err(to_prop_err)?;
        reg_b.include(ann1, BASE_NOW + 1).map_err(to_prop_err)?;
        let b1 = reg_b.publish(BASE_NOW + 2).map_err(to_prop_err)?;

        // Contested while reg_a is delisted and reg_b still actively curates.
        let contested_lists = vec![a1.clone(), a2.clone(), b1];
        let sl_contested = SignalLists::verified(&contested_lists).map_err(to_prop_err)?;
        let ws_now = sl_contested.signals(&wid, BASE_NOW + 10);
        prop_assert!(ws_now.contested);
        let ws_expired = sl_contested.signals(&wid, expires_at);
        prop_assert!(!ws_expired.contested);

        // Relisting on reg_a flips `relisted()` to true and `current()` to Listed.
        let ann2 = make_announcement(world_seed, 2, BASE_NOW + 5, expires_at, Visibility::Listed, "v2")
            .map_err(to_prop_err)?;
        reg_a.include(ann2, BASE_NOW + 6).map_err(to_prop_err)?;
        let a3 = reg_a.publish(BASE_NOW + 7).map_err(to_prop_err)?;

        let relisted_lists = vec![a1, a2, a3];
        let sl_relisted = SignalLists::verified(&relisted_lists).map_err(to_prop_err)?;
        let hist = sl_relisted.history(&wid);
        prop_assert_eq!(hist.len(), 1);
        prop_assert!(hist[0].relisted());
        prop_assert!(matches!(hist[0].current(), Some(HistoryState::Listed { .. })), "expected Listed current state");
    }

    /// Continuity reports ascending `seq` links, exact `span_seconds()`,
    /// backward-clock `regressions`, and `conflicting_seqs` when two distinct
    /// signed announcements share a sequence number.
    #[test]
    fn prop_continuity_span_regressions_and_equivocation(
        reg_a_seed in 1_u8..=40,
        reg_b_seed in 41_u8..=80,
        world_seed in 81_u8..=120,
        gap in 10_u64..=1_000,
        regress_by in 1_u64..=500,
    ) {
        let wid = world_id(world_seed);
        let t1 = BASE_NOW + 1_000;
        let t2 = t1 - regress_by;
        let t3 = t1 + gap;
        let exp = t3 + 86_400;

        let mut reg_a = make_registry(reg_a_seed, "a").map_err(to_prop_err)?;
        let a_s1 = make_announcement(world_seed, 1, t1, exp, Visibility::Listed, "alpha")
            .map_err(to_prop_err)?;
        reg_a.include(a_s1, t1 + 1).map_err(to_prop_err)?;
        let snap_a1 = reg_a.publish(t1 + 2).map_err(to_prop_err)?;

        let a_s2 = make_announcement(world_seed, 2, t2, exp, Visibility::Listed, "beta")
            .map_err(to_prop_err)?;
        reg_a.include(a_s2, t1 + 3).map_err(to_prop_err)?;
        let snap_a2 = reg_a.publish(t1 + 4).map_err(to_prop_err)?;

        let a_s3 = make_announcement(world_seed, 3, t3, exp, Visibility::Listed, "gamma")
            .map_err(to_prop_err)?;
        reg_a.include(a_s3, t3 + 1).map_err(to_prop_err)?;
        let snap_a3 = reg_a.publish(t3 + 2).map_err(to_prop_err)?;

        // Equivocating announcement at seq=1 with different description on reg_b.
        let mut reg_b = make_registry(reg_b_seed, "b").map_err(to_prop_err)?;
        let b_s1_conflict = make_announcement(world_seed, 1, t1, exp, Visibility::Listed, "alpha-alt")
            .map_err(to_prop_err)?;
        reg_b.include(b_s1_conflict, t1 + 1).map_err(to_prop_err)?;
        let snap_b1 = reg_b.publish(t1 + 2).map_err(to_prop_err)?;

        let lists = vec![snap_a1, snap_a2, snap_a3, snap_b1];
        let sl = SignalLists::verified(&lists).map_err(to_prop_err)?;
        let cont = sl.continuity(&wid);

        prop_assert_eq!(cont.links.len(), 3);
        prop_assert_eq!(cont.links[0].seq, 1);
        prop_assert_eq!(cont.links[1].seq, 2);
        prop_assert_eq!(cont.links[2].seq, 3);
        prop_assert_eq!(cont.latest(), Some(&cont.links[2]));
        prop_assert_eq!(cont.span_seconds(), t3 - t2);
        prop_assert_eq!(cont.regressions, vec![2]);
        prop_assert_eq!(cont.conflicting_seqs, vec![1]);
    }

    /// Flipping any byte in a `SignedRegistryList` signature causes
    /// `SignalLists::verified` to fail closed.
    #[test]
    fn prop_verified_rejects_tampered_list_signature(
        reg_seed in 1_u8..=80,
        world_seed in 81_u8..=120,
        flip_idx in 0usize..64,
        flip_mask in 1_u8..=255,
    ) {
        let mut reg = make_registry(reg_seed, "verify").map_err(to_prop_err)?;
        let ann = make_announcement(world_seed, 1, BASE_NOW, BASE_NOW + 3600, Visibility::Listed, "ok")
            .map_err(to_prop_err)?;
        reg.include(ann, BASE_NOW + 1).map_err(to_prop_err)?;
        let mut snap = reg.publish(BASE_NOW + 2).map_err(to_prop_err)?;

        // Valid re-signed snapshot passes.
        let valid = resign_list(snap.clone(), reg_seed).map_err(to_prop_err)?;
        prop_assert!(SignalLists::verified(&[valid]).is_ok());

        // Corrupted signature fails.
        snap.signature[flip_idx] ^= flip_mask;
        prop_assert!(SignalLists::verified(&[snap]).is_err());
    }
}
