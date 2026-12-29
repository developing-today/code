//! Property-based tests for `journal_gossip_net` turn-framed stream
//! exchanges, message conservation, selective policy accounting,
//! journal isolation, and stream/frame error handling.
//!
//! Refs #32298, #27653, #4406.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ed25519_dalek::SigningKey;
use id_core::frames::write_frame_to;
use id_core::graph::journal::JournalId;
use id_core::graph::journal_gossip::{GossipLimits, GossipLog, GossipRecord};
use id_core::graph::journal_reconcile::WriterKeyFence;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;
use id_sync::journal_gossip_exchange::{ExchangeError, GossipMessage};
use id_sync::journal_gossip_net::{
    ExchangeTally, GossipState, JOURNAL_GOSSIP_ALPN, JournalGossipProtocol, MAX_MESSAGES_PER_TURN,
    MAX_TURNS, answer_exchange, open_exchange,
};
use proptest::prelude::*;
use tokio::io::AsyncWriteExt;

const fn journal_id_from(digest: [u8; 32]) -> JournalId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, digest))
}

fn fence_record(journal_digest: [u8; 32], writer_seed: u8, seq: u64) -> GossipRecord {
    GossipRecord::Fence(WriterKeyFence {
        journal_id: journal_id_from(journal_digest),
        scope_digest: [0x6c; 32],
        fenced_writer_key: SigningKey::from_bytes(&[writer_seed; 32])
            .verifying_key()
            .to_bytes(),
        fenced_after_seq: seq,
    })
}

fn build_rt() -> Result<tokio::runtime::Runtime, TestCaseError> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))
}

async fn run_duplex_exchange(
    state_a: &Mutex<GossipState>,
    state_b: &Mutex<GossipState>,
) -> Result<(ExchangeTally, ExchangeTally), String> {
    let (left, right) = tokio::io::duplex(1 << 16);
    let (mut left_recv, mut left_send) = tokio::io::split(left);
    let (mut right_recv, mut right_send) = tokio::io::split(right);
    let (opened, answered) = tokio::join!(
        open_exchange(state_a, &mut left_recv, &mut left_send),
        answer_exchange(state_b, &mut right_recv, &mut right_send),
    );
    let opened = opened.map_err(|err| format!("open_exchange failed: {err}"))?;
    let answered = answered.map_err(|err| format!("answer_exchange failed: {err}"))?;
    Ok((opened, answered))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_duplex_stream_exchange_converges_and_conserves_messages(
        seqs_a1 in prop::collection::btree_set(1_u64..18, 0..=6),
        seqs_b1 in prop::collection::btree_set(1_u64..18, 0..=6),
        seqs_a2 in prop::collection::btree_set(1_u64..18, 0..=6),
        seqs_b2 in prop::collection::btree_set(1_u64..18, 0..=6),
    ) {
        let rt = build_rt()?;
        let d1 = [0x11; 32];
        let d2 = [0x22; 32];
        let j1 = journal_id_from(d1);
        let j2 = journal_id_from(d2);

        let mut log_a = GossipLog::new(GossipLimits::default());
        let mut log_b = GossipLog::new(GossipLimits::default());
        for &s in &seqs_a1 {
            if let Err(err) = log_a.publish(&fence_record(d1, 1, s)) {
                return Err(TestCaseError::fail(format!("publish a1 failed: {err}")));
            }
        }
        for &s in &seqs_b1 {
            if let Err(err) = log_b.publish(&fence_record(d1, 1, s)) {
                return Err(TestCaseError::fail(format!("publish b1 failed: {err}")));
            }
        }
        for &s in &seqs_a2 {
            if let Err(err) = log_a.publish(&fence_record(d2, 2, s)) {
                return Err(TestCaseError::fail(format!("publish a2 failed: {err}")));
            }
        }
        for &s in &seqs_b2 {
            if let Err(err) = log_b.publish(&fence_record(d2, 2, s)) {
                return Err(TestCaseError::fail(format!("publish b2 failed: {err}")));
            }
        }

        let state_a = Mutex::new(GossipState::new(log_a, &[j1, j2], |_| true));
        let state_b = Mutex::new(GossipState::new(log_b, &[j1, j2], |_| true));

        let Ok((opened, answered)) = rt.block_on(run_duplex_exchange(&state_a, &state_b)) else {
            return Err(TestCaseError::fail("first duplex exchange failed"));
        };

        let union1: BTreeSet<u64> = seqs_a1.union(&seqs_b1).copied().collect();
        let union2: BTreeSet<u64> = seqs_a2.union(&seqs_b2).copied().collect();
        let expected_a_admitted = (union1.len() - seqs_a1.len()) + (union2.len() - seqs_a2.len());
        let expected_b_admitted = (union1.len() - seqs_b1.len()) + (union2.len() - seqs_b2.len());

        prop_assert_eq!(opened.sent, answered.received);
        prop_assert_eq!(answered.sent, opened.received);
        prop_assert_eq!(opened.admitted, expected_a_admitted);
        prop_assert_eq!(answered.admitted, expected_b_admitted);
        prop_assert_eq!(opened.refused, 0);
        prop_assert_eq!(answered.refused, 0);
        prop_assert_eq!(opened.rejected, 0);
        prop_assert_eq!(answered.rejected, 0);
        prop_assert!(opened.turns <= MAX_TURNS);
        prop_assert!(answered.turns <= MAX_TURNS);

        {
            let Ok(ga) = state_a.lock() else {
                return Err(TestCaseError::fail("state_a lock poisoned"));
            };
            let Ok(gb) = state_b.lock() else {
                return Err(TestCaseError::fail("state_b lock poisoned"));
            };
            prop_assert_eq!(ga.log().summary(&j1), gb.log().summary(&j1));
            prop_assert_eq!(ga.log().summary(&j2), gb.log().summary(&j2));
            prop_assert_eq!(
                ga.log().summary(&j1).count,
                u64::try_from(union1.len()).unwrap_or(0)
            );
            prop_assert_eq!(
                ga.log().summary(&j2).count,
                u64::try_from(union2.len()).unwrap_or(0)
            );
        }

        let Ok((opened2, answered2)) = rt.block_on(run_duplex_exchange(&state_a, &state_b)) else {
            return Err(TestCaseError::fail("second duplex exchange failed"));
        };
        prop_assert_eq!(opened2.sent, 1);
        prop_assert_eq!(answered2.sent, 0);
        prop_assert_eq!(opened2.admitted, 0);
        prop_assert_eq!(answered2.admitted, 0);
    }

    #[test]
    fn prop_selective_policy_admits_only_matching_records_over_stream(
        seqs in prop::collection::btree_set(1_u64..25, 1..=10),
        parity in 0_u64..=1,
    ) {
        let rt = build_rt()?;
        let d = [0x33; 32];
        let j = journal_id_from(d);

        let mut log_a = GossipLog::new(GossipLimits::default());
        for &s in &seqs {
            if let Err(err) = log_a.publish(&fence_record(d, 3, s)) {
                return Err(TestCaseError::fail(format!("publish failed: {err}")));
            }
        }
        let log_b = GossipLog::new(GossipLimits::default());

        let state_a = Mutex::new(GossipState::new(log_a, &[j], |_| true));
        let state_b = Mutex::new(GossipState::new(log_b, &[j], move |rec| match rec {
            GossipRecord::Fence(fence) => fence.fenced_after_seq % 2 == parity,
            _ => false,
        }));

        let Ok((_opened, answered)) = rt.block_on(run_duplex_exchange(&state_a, &state_b)) else {
            return Err(TestCaseError::fail("selective policy exchange failed"));
        };

        let expected_admitted = seqs.iter().filter(|&&s| s % 2 == parity).count();
        let expected_refused = seqs.len() - expected_admitted;
        prop_assert_eq!(answered.admitted, expected_admitted);
        prop_assert_eq!(answered.refused, expected_refused);
        prop_assert_eq!(answered.rejected, 0);

        let Ok(gb) = state_b.lock() else {
            return Err(TestCaseError::fail("state_b lock poisoned"));
        };
        prop_assert_eq!(
            gb.log().summary(&j).count,
            u64::try_from(expected_admitted).unwrap_or(0)
        );
    }

    #[test]
    fn prop_unfollowed_journals_stay_isolated_over_stream(
        seqs_shared in prop::collection::btree_set(1_u64..15, 0..=5),
        seqs_private in prop::collection::btree_set(1_u64..15, 1..=5),
    ) {
        let rt = build_rt()?;
        let d_shared = [0x41; 32];
        let d_private = [0x42; 32];
        let j_shared = journal_id_from(d_shared);
        let j_private = journal_id_from(d_private);

        let mut log_a = GossipLog::new(GossipLimits::default());
        for &s in &seqs_shared {
            if let Err(err) = log_a.publish(&fence_record(d_shared, 4, s)) {
                return Err(TestCaseError::fail(format!("publish shared failed: {err}")));
            }
        }
        for &s in &seqs_private {
            if let Err(err) = log_a.publish(&fence_record(d_private, 5, s)) {
                return Err(TestCaseError::fail(format!("publish private failed: {err}")));
            }
        }
        let log_b = GossipLog::new(GossipLimits::default());

        let state_a = Mutex::new(GossipState::new(log_a, &[j_shared, j_private], |_| true));
        let state_b = Mutex::new(GossipState::new(log_b, &[j_shared], |_| true));

        let Ok((_opened, answered)) = rt.block_on(run_duplex_exchange(&state_a, &state_b)) else {
            return Err(TestCaseError::fail("isolated stream exchange failed"));
        };
        prop_assert_eq!(answered.admitted, seqs_shared.len());

        let Ok(ga) = state_a.lock() else {
            return Err(TestCaseError::fail("state_a lock poisoned"));
        };
        let Ok(gb) = state_b.lock() else {
            return Err(TestCaseError::fail("state_b lock poisoned"));
        };
        prop_assert_eq!(ga.log().summary(&j_shared), gb.log().summary(&j_shared));
        prop_assert_eq!(gb.log().summary(&j_private).count, 0);
    }

    #[test]
    fn prop_gossip_state_answer_rejects_malformed_and_counts_bad_records(
        seq_other in 1_u64..500,
        garbage in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        let d1 = [0x51; 32];
        let d2 = [0x52; 32];
        let j1 = journal_id_from(d1);

        let mut state = GossipState::new(GossipLog::new(GossipLimits::default()), &[j1], |_| true);
        let Ok(opening) = state.opening() else {
            return Err(TestCaseError::fail("state.opening failed"));
        };
        prop_assert_eq!(opening.len(), 1);

        let Ok(misfiled_wire) = fence_record(d2, 6, seq_other).encode() else {
            return Err(TestCaseError::fail("misfiled encode failed"));
        };
        let Ok(records_frame) = (GossipMessage::Records {
            journal: d1,
            records: vec![misfiled_wire, vec![0xff, 0xff]],
        })
        .encode() else {
            return Err(TestCaseError::fail("records frame encode failed"));
        };

        let mut tally = ExchangeTally::default();
        let Ok(replies) = state.answer(vec![records_frame], &mut tally) else {
            return Err(TestCaseError::fail("state.answer failed on bad records"));
        };
        prop_assert!(replies.is_empty());
        prop_assert_eq!(tally.received, 1);
        prop_assert_eq!(tally.admitted, 0);
        prop_assert_eq!(tally.rejected, 2);

        let mut bad_frame = vec![0xff_u8];
        bad_frame.extend_from_slice(&garbage);
        prop_assert_eq!(
            state.answer(vec![bad_frame], &mut tally),
            Err(ExchangeError::Malformed)
        );
    }

    #[test]
    fn prop_stream_rejects_truncated_turn_and_malformed_frame(
        payload in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        let rt = build_rt()?;
        let j = journal_id_from([0x61; 32]);
        let state = Mutex::new(GossipState::new(
            GossipLog::new(GossipLimits::default()),
            &[j],
            |_| true,
        ));

        // A split sender's Drop does not close the duplex stream while its
        // receive half is still alive; explicitly shut down the writer so the
        // responder can observe EOF after the truncated frame.
        let truncated = rt.block_on(async {
            let (left, right) = tokio::io::duplex(1 << 16);
            let (_left_recv, mut left_send) = tokio::io::split(left);
            let (mut right_recv, mut right_send) = tokio::io::split(right);
            let _ = write_frame_to(&mut left_send, &payload).await;
            let _ = left_send.shutdown().await;
            tokio::time::timeout(
                Duration::from_secs(1),
                answer_exchange(&state, &mut right_recv, &mut right_send),
            )
            .await
        });
        prop_assert!(
            matches!(truncated, Ok(Err(_))),
            "truncated turn should promptly return a protocol error, not time out"
        );

        // 2. A malformed message frame followed by an empty terminator is
        // rejected, and the exchange must finish within the same bound.
        let malformed = rt.block_on(async {
            let (left, right) = tokio::io::duplex(1 << 16);
            let (_left_recv, mut left_send) = tokio::io::split(left);
            let (mut right_recv, mut right_send) = tokio::io::split(right);
            let mut bad = vec![0xff_u8];
            bad.extend_from_slice(&payload);
            let _ = write_frame_to(&mut left_send, &bad).await;
            let _ = write_frame_to(&mut left_send, &[]).await;
            tokio::time::timeout(
                Duration::from_secs(1),
                answer_exchange(&state, &mut right_recv, &mut right_send),
            )
            .await
        });
        prop_assert!(
            matches!(malformed, Ok(Err(_))),
            "malformed frame should promptly return a protocol error, not time out"
        );
    }
}

#[test]
fn protocol_constants_and_empty_stream_eof_invariants() {
    assert_eq!(JOURNAL_GOSSIP_ALPN, b"/id-journal-gossip/1");
    assert!(MAX_TURNS > 0);
    assert!(MAX_MESSAGES_PER_TURN > 0);

    let j = journal_id_from([0x71; 32]);
    let state = Arc::new(Mutex::new(GossipState::new(
        GossipLog::new(GossipLimits::default()),
        &[j],
        |_| true,
    )));
    let proto = JournalGossipProtocol::new(Arc::clone(&state));
    assert!(!format!("{proto:?}").is_empty());

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    assert!(rt.is_ok());
    if let Ok(rt) = rt {
        let outcome = rt.block_on(async {
            let (left, right) = tokio::io::duplex(1 << 12);
            drop(left);
            let (mut right_recv, mut right_send) = tokio::io::split(right);
            answer_exchange(&state, &mut right_recv, &mut right_send).await
        });
        assert!(outcome.is_ok());
        if let Ok(tally) = outcome {
            assert_eq!(tally, ExchangeTally::default());
        }
    }
}
