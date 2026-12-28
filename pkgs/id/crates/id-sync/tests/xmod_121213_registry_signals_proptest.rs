//! Property-based and boundary tests for `id_sync::registry_signals`.
//!
//! Covers permutation invariance and republication deduplication in `SignalLists::verified`,
//! curator expiry/visibility/contested invariants, continuity ordering, clock-regression
//! detection, equivocation reporting, and history state-transition deduplication
//! (Refs #18466).

use std::collections::BTreeSet;

use anyhow::Result;
use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_signals::{HistoryState, SignalLists};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;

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
            name: String::from("Harbor"),
            description: String::from(description),
            subject: Subject::Endpoint {
                node_id: [8; 32],
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: vec![String::from("sailing")],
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

    #[test]
    fn verified_is_permutation_invariant_and_keeps_latest_republication(
        reg_a_seed in 1_u8..=40,
        reg_b_seed in 41_u8..=80,
        world_seed in 81_u8..=120,
        repub_delta in 1_u64..500,
        rotate_by in 0usize..8,
    ) {
        let wid = world_id(world_seed);
        let expires_at = BASE_NOW + 86_400;

        let mut reg_a = make_registry(reg_a_seed, "policy-a").map_err(to_prop_err)?;
        let ann1 = make_announcement(
            world_seed,
            1,
            BASE_NOW - 500,
            expires_at,
            Visibility::Listed,
            "first",
        )
        .map_err(to_prop_err)?;
        reg_a.include(ann1, BASE_NOW - 400).map_err(to_prop_err)?;
        let a_s1_early = reg_a.publish(BASE_NOW - 300).map_err(to_prop_err)?;
        let a_s1_late = reg_a
            .publish(BASE_NOW - 300 + repub_delta)
            .map_err(to_prop_err)?;

        let mut reg_b = make_registry(reg_b_seed, "policy-b").map_err(to_prop_err)?;
        let ann2 = make_announcement(
            world_seed,
            2,
            BASE_NOW - 200,
            expires_at,
            Visibility::Listed,
            "second",
        )
        .map_err(to_prop_err)?;
        reg_b.include(ann2, BASE_NOW - 100).map_err(to_prop_err)?;
        let b_s1 = reg_b.publish(BASE_NOW - 50).map_err(to_prop_err)?;

        let lists = vec![a_s1_early.clone(), a_s1_late.clone(), b_s1.clone()];
        let mut rotated = lists.clone();
        let shift = rotate_by % rotated.len();
        rotated.rotate_left(shift);

        let sig_orig = SignalLists::verified(&lists)
            .map_err(to_prop_err)?
            .signals(&wid, BASE_NOW);
        let sig_rot = SignalLists::verified(&rotated)
            .map_err(to_prop_err)?
            .signals(&wid, BASE_NOW);

        prop_assert_eq!(&sig_orig, &sig_rot);
        prop_assert_eq!(sig_orig.curators.len(), 2);
        prop_assert!(sig_orig.curators[0].registry_key < sig_orig.curators[1].registry_key);

        // Registry A's republished snapshot must carry the newer published_at timestamp.
        let key_a = world_id(reg_a_seed);
        let curator_a = sig_orig
            .curators
            .iter()
            .find(|c| c.registry_key == key_a);
        prop_assert_eq!(
            curator_a.map(|c| c.published_at),
            Some(BASE_NOW - 300 + repub_delta)
        );
    }

    #[test]
    fn curators_and_contested_respect_expiry_and_delisting(
        ttl in 60_u64..10_000,
        query_offset in 0_u64..12_000,
        delist_reg_a in any::<bool>(),
    ) {
        let world_seed = 91;
        let wid = world_id(world_seed);
        let issued_at = BASE_NOW - 50;
        let expires_at = issued_at + ttl;

        let mut reg_a = make_registry(10, "policy-a").map_err(to_prop_err)?;
        let ann = make_announcement(
            world_seed,
            1,
            issued_at,
            expires_at,
            Visibility::Listed,
            "desc",
        )
        .map_err(to_prop_err)?;
        reg_a.include(ann.clone(), issued_at + 10).map_err(to_prop_err)?;
        let a_s1 = reg_a.publish(issued_at + 15).map_err(to_prop_err)?;

        let mut lists = vec![a_s1];
        if delist_reg_a {
            reg_a
                .delist(wid, "removed", issued_at + 20)
                .map_err(to_prop_err)?;
            let a_s2 = reg_a.publish(issued_at + 25).map_err(to_prop_err)?;
            lists.push(a_s2);
        }

        let mut reg_b = make_registry(20, "policy-b").map_err(to_prop_err)?;
        reg_b.include(ann, issued_at + 10).map_err(to_prop_err)?;
        let b_s1 = reg_b.publish(issued_at + 30).map_err(to_prop_err)?;
        lists.push(b_s1);

        let verified = SignalLists::verified(&lists).map_err(to_prop_err)?;
        let now = issued_at + query_offset;
        let signals = verified.signals(&wid, now);

        let is_live = now < expires_at;
        let expected_curators = if !is_live {
            0
        } else if delist_reg_a {
            1
        } else {
            2
        };
        prop_assert_eq!(signals.curators.len(), expected_curators);
        prop_assert_eq!(signals.contested, is_live && delist_reg_a);
    }

    #[test]
    fn continuity_sorts_links_flags_regressions_and_detects_equivocation(
        raw_seqs in prop::collection::btree_set(1_u64..100, 2..=6),
        timestamps in prop::collection::vec(0_u64..5_000, 6),
        add_conflict in any::<bool>(),
    ) {
        let world_seed = 77;
        let wid = world_id(world_seed);
        let expires_at = BASE_NOW + 86_400;
        let seqs: Vec<u64> = raw_seqs.into_iter().collect();

        let mut reg_a = make_registry(11, "policy-a").map_err(to_prop_err)?;
        let mut lists = Vec::new();
        let mut expected_times = Vec::new();

        for (idx, &seq) in seqs.iter().enumerate() {
            let issued_at = BASE_NOW - 10_000 + timestamps[idx];
            expected_times.push((seq, issued_at));
            let ann = make_announcement(
                world_seed,
                seq,
                issued_at,
                expires_at,
                Visibility::Listed,
                "canonical",
            )
            .map_err(to_prop_err)?;
            reg_a
                .include(ann, BASE_NOW + u64::try_from(idx).unwrap_or(0))
                .map_err(to_prop_err)?;
            lists.push(reg_a.publish(BASE_NOW + 100 + u64::try_from(idx).unwrap_or(0)).map_err(to_prop_err)?);
        }

        let conflict_seq = seqs[0];
        if add_conflict {
            let mut reg_b = make_registry(22, "policy-b").map_err(to_prop_err)?;
            let conflicting_ann = make_announcement(
                world_seed,
                conflict_seq,
                expected_times[0].1,
                expires_at,
                Visibility::Listed,
                "divergent-copy",
            )
            .map_err(to_prop_err)?;
            reg_b.include(conflicting_ann, BASE_NOW + 50).map_err(to_prop_err)?;
            lists.push(reg_b.publish(BASE_NOW + 200).map_err(to_prop_err)?);
        }

        let continuity = SignalLists::verified(&lists)
            .map_err(to_prop_err)?
            .continuity(&wid);

        let actual_seqs: Vec<u64> = continuity.links.iter().map(|l| l.seq).collect();
        prop_assert_eq!(&actual_seqs, &seqs);
        prop_assert_eq!(continuity.latest().map(|l| l.seq), seqs.last().copied());

        let expected_regressions: Vec<u64> = continuity
            .links
            .windows(2)
            .filter(|w| w[1].issued_at < w[0].issued_at)
            .map(|w| w[1].seq)
            .collect();
        prop_assert_eq!(&continuity.regressions, &expected_regressions);

        let min_t = continuity.links.iter().map(|l| l.issued_at).min().unwrap_or(0);
        let max_t = continuity.links.iter().map(|l| l.issued_at).max().unwrap_or(0);
        prop_assert_eq!(continuity.span_seconds(), max_t - min_t);

        if add_conflict {
            prop_assert_eq!(continuity.conflicting_seqs, vec![conflict_seq]);
        } else {
            prop_assert!(continuity.conflicting_seqs.is_empty());
        }
    }

    #[test]
    fn history_relisted_flag_and_state_deduplication_invariants(
        steps in prop::collection::vec(any::<bool>(), 1..=6),
    ) {
        let world_seed = 66;
        let wid = world_id(world_seed);
        let expires_at = BASE_NOW + 86_400;

        let mut reg = make_registry(33, "policy-h").map_err(to_prop_err)?;
        let mut lists = Vec::new();
        let mut currently_listed = false;
        let mut ann_seq = 1_u64;

        for (idx, want_listed) in steps.into_iter().enumerate() {
            let t = BASE_NOW + u64::try_from(idx).unwrap_or(0) * 10;
            if want_listed && !currently_listed {
                let ann = make_announcement(
                    world_seed,
                    ann_seq,
                    BASE_NOW - 100,
                    expires_at,
                    Visibility::Listed,
                    "listed",
                )
                .map_err(to_prop_err)?;
                reg.include(ann, t).map_err(to_prop_err)?;
                ann_seq += 1;
                currently_listed = true;
            } else if !want_listed && currently_listed {
                reg.delist(wid, "paused", t).map_err(to_prop_err)?;
                currently_listed = false;
            }
            lists.push(reg.publish(t + 1).map_err(to_prop_err)?);
        }

        let history = SignalLists::verified(&lists)
            .map_err(to_prop_err)?
            .history(&wid);

        if history.is_empty() {
            // Only possible if every step wanted delisted before ever listing.
            prop_assert!(!currently_listed);
            return Ok(());
        }

        prop_assert_eq!(history.len(), 1);
        let entry = &history[0];

        // Consecutive events never carry identical states.
        for pair in entry.events.windows(2) {
            prop_assert_ne!(&pair[0].state, &pair[1].state);
        }
        prop_assert_eq!(entry.current(), entry.events.last().map(|e| &e.state));

        // relisted() holds iff a Delisted event precedes a Listed event.
        let mut seen_delisted = false;
        let mut expected_relisted = false;
        for ev in &entry.events {
            match ev.state {
                HistoryState::Delisted { .. } => seen_delisted = true,
                HistoryState::Listed { .. } if seen_delisted => expected_relisted = true,
                HistoryState::Listed { .. } | HistoryState::Absent => {}
            }
        }
        prop_assert_eq!(entry.relisted(), expected_relisted);
    }
}

#[test]
fn empty_lists_produce_empty_signals_and_zero_span() -> Result<()> {
    let wid = world_id(5);
    let verified = SignalLists::verified(&[])?;
    let signals = verified.signals(&wid, BASE_NOW);
    assert!(signals.curators.is_empty());
    assert!(signals.history.is_empty());
    assert!(signals.continuity.links.is_empty());
    assert_eq!(signals.continuity.span_seconds(), 0);
    assert!(signals.continuity.latest().is_none());
    assert!(!signals.contested);
    Ok(())
}

#[test]
fn contradictory_same_seq_registry_lists_are_rejected() -> Result<()> {
    let mut reg = make_registry(4, "policy-one")?;
    let ann = make_announcement(
        7,
        1,
        BASE_NOW - 100,
        BASE_NOW + 3_600,
        Visibility::Listed,
        "harbor",
    )?;
    reg.include(ann, BASE_NOW - 50)?;
    let list_a = reg.publish(BASE_NOW)?;

    let mut list_b = list_a.clone();
    list_b.list.policy = String::from("policy-two");
    let list_b = resign_list(list_b, 4)?;

    let err = match SignalLists::verified(&[list_a, list_b]) {
        Ok(_) => anyhow::bail!("expected contradictory same-seq lists to fail"),
        Err(err) => err,
    };
    let msg = format!("{err}");
    assert!(msg.contains("two different lists at seq 1"));
    Ok(())
}

#[test]
fn modified_registry_signature_is_rejected_with_position() -> Result<()> {
    let mut reg = make_registry(6, "policy-sig")?;
    let ann = make_announcement(
        8,
        1,
        BASE_NOW - 100,
        BASE_NOW + 3_600,
        Visibility::Listed,
        "harbor",
    )?;
    reg.include(ann, BASE_NOW - 50)?;
    let mut bad = reg.publish(BASE_NOW)?;
    bad.signature[0] ^= 0xff;

    let err = match SignalLists::verified(&[bad]) {
        Ok(_) => anyhow::bail!("expected invalid registry signature to fail"),
        Err(err) => err,
    };
    let msg = format!("{err}");
    assert!(msg.contains("registry list 0 does not verify"));
    Ok(())
}

#[test]
fn distinct_world_ids_are_isolated() -> Result<()> {
    let wid_a = world_id(15);
    let wid_b = world_id(16);
    let mut reg = make_registry(17, "policy-iso")?;
    let ann_a = make_announcement(
        15,
        1,
        BASE_NOW - 100,
        BASE_NOW + 3_600,
        Visibility::Listed,
        "world-a",
    )?;
    reg.include(ann_a, BASE_NOW - 50)?;
    let list = reg.publish(BASE_NOW)?;

    let lists = [list];
    let verified = SignalLists::verified(&lists)?;
    let sig_a = verified.signals(&wid_a, BASE_NOW);
    let sig_b = verified.signals(&wid_b, BASE_NOW);
    assert_eq!(sig_a.curators.len(), 1);
    assert!(sig_b.curators.is_empty());
    assert!(sig_b.history.is_empty());
    let seen: BTreeSet<[u8; 32]> = sig_a.curators.iter().map(|c| c.registry_key).collect();
    assert_eq!(seen.len(), 1);
    Ok(())
}
