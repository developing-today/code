//! Integration property-based tests for [`id_sync::journal_gossip_net`].
//!
//! Audited source: `pkgs/id/crates/id-sync/src/journal_gossip_net.rs` (`Refs #27653`).
//! Run telemetry: model `Gemini` (generic runtime identifier),
//! UTC `2026-12-30T02:15:10Z`, local `2026-12-29T20:15:10-06:00`,
//! seed prefix `b41e96ff39c74a1a` (Rank #1 of 10 unlocked non-recent modules).

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id_core::graph::journal::JournalId;
use id_core::graph::journal_gossip::{GossipLimits, GossipLog, GossipRecord};
use id_core::graph::journal_reconcile::WriterKeyFence;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;
use id_sync::journal_gossip_net::{
    ExchangeTally, GossipState, JOURNAL_GOSSIP_ALPN, JournalGossipProtocol,
    MAX_MESSAGES_PER_TURN, MAX_TURNS, answer_exchange, open_exchange,
};
use proptest::prelude::*;

fn journal(tag: u8) -> JournalId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [tag; 32]))
}

fn fence_record(journal_id: JournalId, seq: u64) -> GossipRecord {
    GossipRecord::Fence(WriterKeyFence {
        journal_id,
        scope_digest: [9_u8; 32],
        fenced_writer_key: SigningKey::from_bytes(&[1_u8; 32])
            .verifying_key()
            .to_bytes(),
        fenced_after_seq: seq,
    })
}

fn build_state(
    records: &[(JournalId, u64)],
    followed: &[JournalId],
    accept: impl FnMut(&GossipRecord) -> bool + Send + 'static,
) -> Result<GossipState, String> {
    let mut log = GossipLog::new(GossipLimits::default());
    for &(j, seq) in records {
        log.publish(&fence_record(j, seq))
            .map_err(|e| format!("publish failed for seq {seq}: {e}"))?;
    }
    Ok(GossipState::new(log, followed, accept))
}

fn run_sync_turns(
    opener: &mut GossipState,
    answerer: &mut GossipState,
) -> Result<(ExchangeTally, ExchangeTally), String> {
    let mut t_open = ExchangeTally::default();
    let mut t_ans = ExchangeTally::default();

    let mut pending = opener
        .opening()
        .map_err(|e| format!("opening failed: {e}"))?;
    t_open.sent = t_open.sent.saturating_add(pending.len());

    let mut to_answerer = true;
    for _ in 0..(MAX_TURNS * 2) {
        if pending.is_empty() {
            return Ok((t_open, t_ans));
        }
        if to_answerer {
            t_ans.turns = t_ans.turns.saturating_add(1);
            let replies = answerer
                .answer(pending, &mut t_ans)
                .map_err(|e| format!("answerer.answer failed: {e}"))?;
            t_ans.sent = t_ans.sent.saturating_add(replies.len());
            pending = replies;
        } else {
            t_open.turns = t_open.turns.saturating_add(1);
            let replies = opener
                .answer(pending, &mut t_open)
                .map_err(|e| format!("opener.answer failed: {e}"))?;
            t_open.sent = t_open.sent.saturating_add(replies.len());
            pending = replies;
        }
        to_answerer = !to_answerer;
    }

    Err("sync turn exchange did not terminate within MAX_TURNS * 2".to_owned())
}

#[test]
fn constants_and_protocol_builder_invariants() {
    assert_eq!(JOURNAL_GOSSIP_ALPN, b"/id-journal-gossip/1");
    assert_eq!(MAX_TURNS, 8);
    assert_eq!(MAX_MESSAGES_PER_TURN, 4_096);

    let empty = ExchangeTally::default();
    assert_eq!(empty.turns, 0);
    assert_eq!(empty.sent, 0);
    assert_eq!(empty.received, 0);
    assert_eq!(empty.admitted, 0);
    assert_eq!(empty.refused, 0);
    assert_eq!(empty.rejected, 0);

    let j1 = journal(1);
    let state = GossipState::new(GossipLog::new(GossipLimits::default()), &[j1], |_| true);
    assert_eq!(state.journals(), vec![j1]);
    assert!(format!("{state:?}").contains("GossipState"));

    let proto = JournalGossipProtocol::new(Arc::new(Mutex::new(state)));
    let cloned = proto.clone();
    assert!(format!("{cloned:?}").contains("JournalGossipProtocol"));
    assert!(format!("{cloned:?}").contains("after: false"));

    let hooked = proto.with_after_exchange(|_, _| {});
    assert!(format!("{hooked:?}").contains("after: true"));
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    /// Two permissive peers converge to the exact union of their fence records
    /// with exact admission counts and zero refusals/rejections; a subsequent
    /// exchange is idempotent with zero new admissions.
    #[test]
    fn turn_exchange_converges_to_exact_union_and_is_idempotent(
        seqs_a in prop::collection::btree_set(1_u64..100, 0..16),
        seqs_b in prop::collection::btree_set(1_u64..100, 0..16),
    ) {
        let j = journal(1);
        let recs_a: Vec<(JournalId, u64)> = seqs_a.iter().map(|&s| (j, s)).collect();
        let recs_b: Vec<(JournalId, u64)> = seqs_b.iter().map(|&s| (j, s)).collect();

        let Ok(mut a) = build_state(&recs_a, &[j], |_| true) else {
            return Err(TestCaseError::fail("failed to build peer A state"));
        };
        let Ok(mut b) = build_state(&recs_b, &[j], |_| true) else {
            return Err(TestCaseError::fail("failed to build peer B state"));
        };

        let Ok((t_a, t_b)) = run_sync_turns(&mut a, &mut b) else {
            return Err(TestCaseError::fail("first turn exchange failed"));
        };

        let union: BTreeSet<u64> = seqs_a.union(&seqs_b).copied().collect();
        let expected_a_admitted = seqs_b.difference(&seqs_a).count();
        let expected_b_admitted = seqs_a.difference(&seqs_b).count();

        let sa = a.log().summary(&j);
        let sb = b.log().summary(&j);
        prop_assert_eq!(sa, sb);
        prop_assert_eq!(sa.count, union.len() as u64);
        prop_assert_eq!(t_a.admitted, expected_a_admitted);
        prop_assert_eq!(t_b.admitted, expected_b_admitted);
        prop_assert_eq!(t_a.refused, 0);
        prop_assert_eq!(t_b.refused, 0);
        prop_assert_eq!(t_a.rejected, 0);
        prop_assert_eq!(t_b.rejected, 0);

        let Ok((t_a2, t_b2)) = run_sync_turns(&mut a, &mut b) else {
            return Err(TestCaseError::fail("second turn exchange failed"));
        };
        prop_assert_eq!(t_a2.admitted, 0);
        prop_assert_eq!(t_b2.admitted, 0);
        prop_assert_eq!(t_a2.sent, 1);
        prop_assert_eq!(t_b2.sent, 0);
    }

    /// A selective acceptance policy admits only matching missing records and
    /// accounts for every non-matching missing record in `tally.refused`.
    #[test]
    fn selective_policy_admits_matching_and_counts_refusals(
        seqs_a in prop::collection::btree_set(1_u64..80, 0..16),
        seqs_b in prop::collection::btree_set(1_u64..80, 0..16),
    ) {
        let j = journal(2);
        let recs_a: Vec<(JournalId, u64)> = seqs_a.iter().map(|&s| (j, s)).collect();
        let recs_b: Vec<(JournalId, u64)> = seqs_b.iter().map(|&s| (j, s)).collect();

        let Ok(mut a) = build_state(&recs_a, &[j], |_| true) else {
            return Err(TestCaseError::fail("failed to build peer A"));
        };
        let Ok(mut b) = build_state(&recs_b, &[j], |rec| {
            matches!(rec, GossipRecord::Fence(f) if f.fenced_after_seq.is_multiple_of(2))
        }) else {
            return Err(TestCaseError::fail("failed to build peer B"));
        };

        let Ok((_t_a, t_b)) = run_sync_turns(&mut a, &mut b) else {
            return Err(TestCaseError::fail("selective policy exchange failed"));
        };

        let missing_for_b_even = seqs_a
            .difference(&seqs_b)
            .filter(|s| s.is_multiple_of(2))
            .count();
        let missing_for_b_odd = seqs_a
            .difference(&seqs_b)
            .filter(|s| !s.is_multiple_of(2))
            .count();

        prop_assert_eq!(t_b.admitted, missing_for_b_even);
        prop_assert_eq!(t_b.refused, missing_for_b_odd);
        prop_assert_eq!(t_b.rejected, 0);
        prop_assert_eq!(b.log().summary(&j).count, (seqs_b.len() + missing_for_b_even) as u64);
    }

    /// A peer only receives records for journals it follows; unfollowed journals
    /// remain completely isolated and empty.
    #[test]
    fn unfollowed_journals_remain_isolated(
        seqs_j1 in prop::collection::btree_set(1_u64..50, 1..10),
        seqs_j2 in prop::collection::btree_set(1_u64..50, 1..10),
    ) {
        let j1 = journal(10);
        let j2 = journal(20);
        let mut recs_a: Vec<(JournalId, u64)> = seqs_j1.iter().map(|&s| (j1, s)).collect();
        recs_a.extend(seqs_j2.iter().map(|&s| (j2, s)));

        let Ok(mut a) = build_state(&recs_a, &[j1, j2], |_| true) else {
            return Err(TestCaseError::fail("failed to build peer A"));
        };
        let Ok(mut b) = build_state(&[], &[j1], |_| true) else {
            return Err(TestCaseError::fail("failed to build peer B"));
        };

        let Ok((_t_a, t_b)) = run_sync_turns(&mut a, &mut b) else {
            return Err(TestCaseError::fail("multi-journal exchange failed"));
        };

        prop_assert_eq!(b.log().summary(&j1), a.log().summary(&j1));
        prop_assert_eq!(b.log().summary(&j1).count, seqs_j1.len() as u64);
        prop_assert_eq!(b.log().summary(&j2).count, 0_u64);
        prop_assert_eq!(t_b.admitted, seqs_j1.len());
    }

    /// Malformed wire bytes passed to `GossipState::answer` return an error
    /// without mutating the peer's log or admitting any records.
    #[test]
    fn malformed_turn_bytes_error_without_mutating_log(
        existing in prop::collection::btree_set(1_u64..50, 0..8),
        tail in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let j = journal(3);
        let recs: Vec<(JournalId, u64)> = existing.iter().map(|&s| (j, s)).collect();
        let Ok(mut state) = build_state(&recs, &[j], |_| true) else {
            return Err(TestCaseError::fail("failed to build state"));
        };
        let before = state.log().summary(&j);

        let mut bad_frame = vec![0xFF_u8, 0xFF_u8];
        bad_frame.extend_from_slice(&tail);

        let mut tally = ExchangeTally::default();
        let outcome = state.answer(vec![bad_frame], &mut tally);
        prop_assert!(outcome.is_err());
        prop_assert_eq!(tally.admitted, 0);
        prop_assert_eq!(state.log().summary(&j), before);
    }

    /// Full async `open_exchange` + `answer_exchange` over `tokio::io::duplex`
    /// converges to identical summaries within `MAX_TURNS` per side.
    #[test]
    fn duplex_stream_exchange_converges_within_turn_budget(
        seqs_a in prop::collection::btree_set(1_u64..60, 0..10),
        seqs_b in prop::collection::btree_set(1_u64..60, 0..10),
    ) {
        let j = journal(4);
        let recs_a: Vec<(JournalId, u64)> = seqs_a.iter().map(|&s| (j, s)).collect();
        let recs_b: Vec<(JournalId, u64)> = seqs_b.iter().map(|&s| (j, s)).collect();

        let Ok(state_a) = build_state(&recs_a, &[j], |_| true) else {
            return Err(TestCaseError::fail("failed to build state_a"));
        };
        let Ok(state_b) = build_state(&recs_b, &[j], |_| true) else {
            return Err(TestCaseError::fail("failed to build state_b"));
        };
        let a = Mutex::new(state_a);
        let b = Mutex::new(state_b);

        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return Err(TestCaseError::fail("failed to build tokio runtime"));
        };

        let (opened_res, answered_res) = rt.block_on(async {
            let (left, right) = tokio::io::duplex(1 << 16);
            let (mut left_recv, mut left_send) = tokio::io::split(left);
            let (mut right_recv, mut right_send) = tokio::io::split(right);
            tokio::join!(
                open_exchange(&a, &mut left_recv, &mut left_send),
                answer_exchange(&b, &mut right_recv, &mut right_send),
            )
        });

        let Ok(opened) = opened_res else {
            return Err(TestCaseError::fail("open_exchange returned Err"));
        };
        let Ok(answered) = answered_res else {
            return Err(TestCaseError::fail("answer_exchange returned Err"));
        };

        prop_assert!(opened.turns <= MAX_TURNS);
        prop_assert!(answered.turns <= MAX_TURNS);
        prop_assert_eq!(opened.admitted, seqs_b.difference(&seqs_a).count() as u64);
        prop_assert_eq!(answered.admitted, seqs_a.difference(&seqs_b).count() as u64);

        let Ok(guard_a) = a.lock() else {
            return Err(TestCaseError::fail("mutex A poisoned"));
        };
        let Ok(guard_b) = b.lock() else {
            return Err(TestCaseError::fail("mutex B poisoned"));
        };
        prop_assert_eq!(guard_a.log().summary(&j), guard_b.log().summary(&j));
        prop_assert_eq!(
            guard_a.log().summary(&j).count,
            seqs_a.union(&seqs_b).count() as u64
        );
    }
}
