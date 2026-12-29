//! Property-based tests for `id_sync::registry_signals` (Crate Audit 1A).
//!
//! Covers verified curator inclusion, section 5 text-independence of signals,
//! tombstone/relist history and contested status, and continuity span &
//! regression detection. Refs #18466, #10712.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::Registry;
use id_sync::registry_signals::{HistoryState, SignalLists};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;

fn signed_world(
    seed: u8,
    seq: u64,
    issued_at: u64,
    description: &str,
    tag: &str,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&[seed; 32]);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: "Harbor".to_owned(),
            description: description.to_owned(),
            subject: Subject::Endpoint {
                node_id: [seed; 32],
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: vec![tag.to_owned()],
            visibility: Visibility::Listed,
            issued_at,
            expires_at: issued_at.saturating_add(7_200),
            seq,
            facts_hash: None,
        },
    )
    .unwrap()
}

fn world_id(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn reg_key(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

proptest! {
    #[test]
    fn signals_are_independent_of_announcement_text_and_tags(
        seq in 1u64..=100,
        desc_a in "[a-z ]{1,24}",
        desc_b in "[a-z ]{1,24}",
        tag_a in "[a-z]{1,12}",
        tag_b in "[a-z]{1,12}",
    ) {
        let mut reg_a = Registry::new(SigningKey::from_bytes(&[10; 32]), "policy-a").unwrap();
        reg_a
            .include(signed_world(7, seq, BASE_NOW - 60, &desc_a, &tag_a), BASE_NOW - 30)
            .unwrap();
        let list_a = vec![reg_a.publish(BASE_NOW - 10).unwrap()];

        let mut reg_b = Registry::new(SigningKey::from_bytes(&[10; 32]), "policy-a").unwrap();
        reg_b
            .include(signed_world(7, seq, BASE_NOW - 60, &desc_b, &tag_b), BASE_NOW - 30)
            .unwrap();
        let list_b = vec![reg_b.publish(BASE_NOW - 10).unwrap()];

        let wid = world_id(7);
        let sig_a = SignalLists::verified(&list_a).unwrap().signals(&wid, BASE_NOW);
        let sig_b = SignalLists::verified(&list_b).unwrap().signals(&wid, BASE_NOW);

        prop_assert_eq!(sig_a.curators, sig_b.curators);
        prop_assert_eq!(sig_a.history, sig_b.history);
        prop_assert_eq!(sig_a.continuity, sig_b.continuity);
        prop_assert_eq!(sig_a.contested, sig_b.contested);
    }

    #[test]
    fn tombstone_relist_and_contested_signals_are_accurate(
        reason in "[a-z ]{1,16}",
    ) {
        let wid = world_id(9);

        // Registry 1: include -> delist -> relist
        let mut reg1 = Registry::new(SigningKey::from_bytes(&[21; 32]), "strict").unwrap();
        reg1.include(signed_world(9, 1, BASE_NOW - 300, "v1", "a"), BASE_NOW - 280).unwrap();
        let s1 = reg1.publish(BASE_NOW - 270).unwrap();
        reg1.delist(wid, &reason, BASE_NOW - 200).unwrap();
        let s2 = reg1.publish(BASE_NOW - 190).unwrap();
        reg1.include(signed_world(9, 2, BASE_NOW - 100, "v2", "a"), BASE_NOW - 80).unwrap();
        let s3 = reg1.publish(BASE_NOW - 10).unwrap();

        // Registry 2: include -> delist (remains delisted)
        let mut reg2 = Registry::new(SigningKey::from_bytes(&[22; 32]), "other").unwrap();
        reg2.include(signed_world(9, 1, BASE_NOW - 300, "v1", "a"), BASE_NOW - 250).unwrap();
        let r2_s1 = reg2.publish(BASE_NOW - 240).unwrap();
        reg2.delist(wid, &reason, BASE_NOW - 50).unwrap();
        let r2_s2 = reg2.publish(BASE_NOW - 10).unwrap();

        let all = vec![s1, s2, s3, r2_s1, r2_s2];
        let verified = SignalLists::verified(&all).unwrap();
        let sig = verified.signals(&wid, BASE_NOW);

        prop_assert_eq!(sig.curators.len(), 1);
        prop_assert_eq!(sig.curators[0].registry_key, reg_key(21));
        prop_assert!(sig.contested);

        let h1 = sig.history.iter().find(|h| h.registry_key == reg_key(21)).unwrap();
        prop_assert!(h1.relisted());
        prop_assert!(matches!(h1.current(), Some(HistoryState::Listed { .. })), "expected Listed history state");

        let h2 = sig.history.iter().find(|h| h.registry_key == reg_key(22)).unwrap();
        prop_assert!(!h2.relisted());
        prop_assert!(matches!(h2.current(), Some(HistoryState::Delisted { .. })), "expected Delisted history state");
    }

    #[test]
    fn continuity_tracks_monotonic_span_and_detects_regressions(
        seq1 in 1u64..=50,
        seq_gap in 1u64..=50,
        span in 0u64..=1_000,
        regress in any::<bool>(),
    ) {
        let seq2 = seq1 + seq_gap;
        let wid = world_id(15);
        let issued1 = BASE_NOW - 2_000;
        let issued2 = if regress {
            issued1.saturating_sub(span.max(1))
        } else {
            issued1.saturating_add(span)
        };

        let mut reg = Registry::new(SigningKey::from_bytes(&[31; 32]), "open").unwrap();
        reg.include(signed_world(15, seq1, issued1, "one", "t"), BASE_NOW - 100).unwrap();
        let p1 = reg.publish(BASE_NOW - 90).unwrap();
        reg.include(signed_world(15, seq2, issued2, "two", "t"), BASE_NOW - 50).unwrap();
        let p2 = reg.publish(BASE_NOW - 10).unwrap();

        let lists = vec![p1, p2];
        let verified = SignalLists::verified(&lists).unwrap();
        let cont = verified.continuity(&wid);

        prop_assert_eq!(cont.links.len(), 2);
        prop_assert!(cont.conflicting_seqs.is_empty());
        prop_assert_eq!(cont.latest().unwrap().seq, seq2);

        if regress {
            prop_assert_eq!(cont.regressions, vec![seq2]);
        } else {
            prop_assert!(cont.regressions.is_empty());
            prop_assert_eq!(cont.span_seconds(), span);
        }
    }
}
