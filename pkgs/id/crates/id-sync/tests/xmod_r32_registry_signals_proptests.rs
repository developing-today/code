//! Property-based tests for `registry` and `registry_signals`
//! (Run 32, Rank 2 `2bbc4858d5200170`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{MAX_POLICY_CHARS, MAX_REASON_CHARS, Registry, SignedRegistryList};
use id_sync::registry_signals::{HistoryState, SignalLists};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;
const DAY: u64 = 24 * 60 * 60;

fn make_world(
    seed: [u8; 32],
    name: &str,
    seq: u64,
    issued_at: u64,
    expires_at: u64,
    visibility: Visibility,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&seed);
    let announcement = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: String::new(),
        subject: Subject::Endpoint {
            node_id: seed,
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: Vec::new(),
        visibility,
        issued_at,
        expires_at,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&key, announcement).expect("valid announcement signs")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn registry_publish_round_trip_and_resume_preserves_state(
        reg_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        policy in "[a-zA-Z0-9 _.-]{1,64}",
        world_seq in 1u64..1000u64,
    ) {
        let key = SigningKey::from_bytes(&reg_seed);
        let mut reg = Registry::new(key.clone(), policy.clone()).expect("valid policy");
        let w = make_world(world_seed, "Harbor", world_seq, BASE_NOW, BASE_NOW + 3 * DAY, Visibility::Listed);
        let wid = w.announcement.world_id;

        let inc_seq = reg.include(w, BASE_NOW + 10).expect("include listed world");
        prop_assert_eq!(inc_seq, 1);

        let published = reg.publish(BASE_NOW + 20).expect("publish succeeds");
        prop_assert!(published.verify().is_ok());
        prop_assert!(published.verify_from(&reg.registry_key()).is_ok());

        let bytes = published.to_bytes().expect("serialize signed list");
        let decoded = SignedRegistryList::from_bytes(&bytes).expect("deserialize signed list");
        prop_assert_eq!(decoded.list.policy.clone(), policy);
        prop_assert_eq!(decoded.list.seq, published.list.seq);
        prop_assert!(decoded.list.entry(&wid).is_some());
        prop_assert!(decoded.list.tombstone(&wid).is_none());

        // Resuming from the verified published list keeps monotonic sequence numbers.
        let mut resumed = Registry::resume(key, &decoded).expect("resume succeeds");
        let delist_seq = resumed.delist(wid, "policy violation", BASE_NOW + 30).expect("delist succeeds");
        prop_assert!(delist_seq > inc_seq);
        let published2 = resumed.publish(BASE_NOW + 40).expect("second publish succeeds");
        prop_assert!(published2.list.entry(&wid).is_none());
        prop_assert!(published2.list.tombstone(&wid).is_some());
    }

    #[test]
    fn registry_policy_and_reason_length_bounds_are_enforced(
        reg_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        extra in 1usize..32usize,
    ) {
        let key = SigningKey::from_bytes(&reg_seed);
        let too_long_policy = "a".repeat(MAX_POLICY_CHARS + extra);
        prop_assert!(Registry::new(key.clone(), too_long_policy).is_err());

        let exact_policy = "a".repeat(MAX_POLICY_CHARS);
        let mut reg = Registry::new(key, exact_policy).expect("exact MAX_POLICY_CHARS accepted");
        let too_long_reason = "r".repeat(MAX_REASON_CHARS + extra);
        prop_assert!(reg.delist(world_seed, &too_long_reason, BASE_NOW).is_err());

        let exact_reason = "r".repeat(MAX_REASON_CHARS);
        prop_assert!(reg.delist(world_seed, &exact_reason, BASE_NOW).is_ok());
    }

    #[test]
    fn registry_rejects_unlisted_and_stale_announcements(
        reg_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        seq in 2u64..500u64,
    ) {
        let mut reg = Registry::new(SigningKey::from_bytes(&reg_seed), "strict policy").unwrap();
        let unlisted = make_world(world_seed, "Secret", seq, BASE_NOW, BASE_NOW + DAY, Visibility::Unlisted);
        prop_assert!(reg.include(unlisted, BASE_NOW + 1).is_err());

        let listed = make_world(world_seed, "Public", seq, BASE_NOW, BASE_NOW + DAY, Visibility::Listed);
        prop_assert!(reg.include(listed, BASE_NOW + 1).is_ok());

        // Older or equal seq cannot overwrite newer seq.
        let older = make_world(world_seed, "Public", seq - 1, BASE_NOW, BASE_NOW + DAY, Visibility::Listed);
        prop_assert!(reg.include(older, BASE_NOW + 2).is_err());

        // retire_quietly removes entry without leaving a tombstone.
        let wid = SigningKey::from_bytes(&world_seed).verifying_key().to_bytes();
        prop_assert!(reg.retire_quietly(&wid));
        prop_assert!(!reg.retire_quietly(&wid));
        let snap = reg.publish(BASE_NOW + 3).unwrap();
        prop_assert!(snap.list.entry(&wid).is_none());
        prop_assert!(snap.list.tombstone(&wid).is_none());
    }

    #[test]
    fn registry_signals_detects_relisting_continuity_and_contestation(
        reg_a_seed in any::<[u8; 32]>(),
        reg_b_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        seq1 in 1u64..100u64,
        delta in 1u64..50u64,
    ) {
        prop_assume!(reg_a_seed != reg_b_seed);
        let seq2 = seq1 + delta;
        let w1 = make_world(world_seed, "Harbor", seq1, BASE_NOW, BASE_NOW + 5 * DAY, Visibility::Listed);
        let w2 = make_world(world_seed, "Harbor", seq2, BASE_NOW + 100, BASE_NOW + 5 * DAY, Visibility::Listed);
        let wid = w1.announcement.world_id;

        // Registry A: listed -> delisted -> relisted.
        let mut reg_a = Registry::new(SigningKey::from_bytes(&reg_a_seed), "curator A").unwrap();
        reg_a.include(w1.clone(), BASE_NOW + 10).unwrap();
        let snap_a1 = reg_a.publish(BASE_NOW + 20).unwrap();

        reg_a.delist(wid, "temporary pause", BASE_NOW + 30).unwrap();
        let snap_a2 = reg_a.publish(BASE_NOW + 40).unwrap();

        reg_a.include(w2.clone(), BASE_NOW + 110).unwrap();
        let snap_a3 = reg_a.publish(BASE_NOW + 120).unwrap();

        // Registry B: delists the same world while A currently lists it -> contested = true.
        let mut reg_b = Registry::new(SigningKey::from_bytes(&reg_b_seed), "curator B").unwrap();
        reg_b.delist(wid, "spam", BASE_NOW + 50).unwrap();
        let snap_b1 = reg_b.publish(BASE_NOW + 60).unwrap();

        let lists = [snap_a1, snap_a2, snap_a3, snap_b1];
        let verified = SignalLists::verified(&lists).expect("all snapshots verify");
        let sig = verified.signals(&wid, BASE_NOW + 150);

        prop_assert_eq!(sig.world_id, wid);
        prop_assert_eq!(sig.curators.len(), 1);
        prop_assert_eq!(sig.curators[0].registry_key, reg_a.registry_key());
        prop_assert!(sig.contested);

        let hist_a = sig
            .history
            .iter()
            .find(|h| h.registry_key == reg_a.registry_key())
            .expect("registry A history present");
        prop_assert!(hist_a.relisted());
        prop_assert!(matches!(hist_a.current(), Some(HistoryState::Listed { .. })), "expected Listed");

        prop_assert_eq!(sig.continuity.links.len(), 2);
        prop_assert!(sig.continuity.regressions.is_empty());
        prop_assert!(sig.continuity.conflicting_seqs.is_empty());
        prop_assert_eq!(sig.continuity.span_seconds(), 100);
        prop_assert_eq!(sig.continuity.latest().map(|l| l.seq), Some(seq2));
    }
}
