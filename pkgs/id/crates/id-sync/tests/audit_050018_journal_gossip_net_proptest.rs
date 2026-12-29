//! Property-based audit suite for `id_sync::journal_gossip_net` (Refs #27653).
//!
//! Covers multi-journal stream-level set-union convergence and idempotence over
//! `open_exchange` / `answer_exchange`, asymmetric refusing-policy isolation,
//! deterministic `GossipState::opening` and journal deduplication, and
//! fail-closed malformed-frame and empty-turn termination boundaries.

use std::collections::BTreeSet;
use std::sync::Mutex;

use ed25519_dalek::SigningKey;
use id_core::frames::write_frame_to;
use id_core::graph::journal::JournalId;
use id_core::graph::journal_gossip::{GossipLimits, GossipLog, GossipRecord};
use id_core::graph::journal_reconcile::WriterKeyFence;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;
use id_sync::journal_gossip_net::{
    ExchangeTally, GossipState, JOURNAL_GOSSIP_ALPN, MAX_MESSAGES_PER_TURN, MAX_TURNS,
    answer_exchange, open_exchange,
};
use proptest::prelude::*;

fn journal(n: u8) -> JournalId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [n; 32]))
}

fn build_state(
    entries: &[(u8, Vec<u64>)],
    accept: bool,
) -> Result<Mutex<GossipState>, String> {
    let mut log = GossipLog::new(GossipLimits::default());
    let writer = SigningKey::from_bytes(&[7; 32]).verifying_key().to_bytes();
    let mut journals = Vec::with_capacity(entries.len());
    for (j_id, seqs) in entries {
        let j = journal(*j_id);
        journals.push(j);
        for &seq in seqs {
            log.publish(&GossipRecord::Fence(WriterKeyFence {
                journal_id: j,
                scope_digest: [*j_id; 32],
                fenced_writer_key: writer,
                fenced_after_seq: seq,
            }))
            .map_err(|e| format!("publish fence failed: {e:?}"))?;
        }
    }
    Ok(Mutex::new(GossipState::new(log, &journals, move |_| accept)))
}

fn run_async<F: std::future::Future>(fut: F) -> Result<F::Output, String> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("build runtime failed: {e}"))?;
    Ok(rt.block_on(fut))
}

async fn run_pair(
    a: &Mutex<GossipState>,
    b: &Mutex<GossipState>,
) -> Result<(ExchangeTally, ExchangeTally), String> {
    let (left, right) = tokio::io::duplex(1 << 16);
    let (mut left_recv, mut left_send) = tokio::io::split(left);
    let (mut right_recv, mut right_send) = tokio::io::split(right);
    let (opened, answered) = tokio::join!(
        open_exchange(a, &mut left_recv, &mut left_send),
        answer_exchange(b, &mut right_recv, &mut right_send),
    );
    let o = opened.map_err(|e| format!("open_exchange failed: {e}"))?;
    let ans = answered.map_err(|e| format!("answer_exchange failed: {e}"))?;
    Ok((o, ans))
}

fn summary_count(state: &Mutex<GossipState>, j_id: u8) -> Result<u64, String> {
    let guard = state
        .lock()
        .map_err(|e| format!("mutex poisoned: {e}"))?;
    Ok(guard.log().summary(&journal(j_id)).count)
}

proptest! {
    #[test]
    fn multi_journal_stream_exchange_converges_to_per_journal_union(
        a1_raw in prop::collection::vec(1_u64..=24_u64, 0..=8),
        b1_raw in prop::collection::vec(1_u64..=24_u64, 0..=8),
        a2_raw in prop::collection::vec(1_u64..=24_u64, 0..=8),
        b2_raw in prop::collection::vec(1_u64..=24_u64, 0..=8),
    ) {
        let a1: BTreeSet<u64> = a1_raw.into_iter().collect();
        let b1: BTreeSet<u64> = b1_raw.into_iter().collect();
        let a2: BTreeSet<u64> = a2_raw.into_iter().collect();
        let b2: BTreeSet<u64> = b2_raw.into_iter().collect();

        let u1_len = u64::try_from(a1.union(&b1).count()).unwrap_or(0);
        let u2_len = u64::try_from(a2.union(&b2).count()).unwrap_or(0);
        let missing_on_a = b1.difference(&a1).count().saturating_add(b2.difference(&a2).count());
        let missing_on_b = a1.difference(&b1).count().saturating_add(a2.difference(&b2).count());

        let a_entries = vec![
            (1_u8, a1.iter().copied().collect()),
            (2_u8, a2.iter().copied().collect()),
        ];
        let b_entries = vec![
            (1_u8, b1.iter().copied().collect()),
            (2_u8, b2.iter().copied().collect()),
        ];

        let outcome = run_async(async {
            let a = build_state(&a_entries, true)?;
            let b = build_state(&b_entries, true)?;
            let (first_open, first_ans) = run_pair(&a, &b).await?;
            let ca1 = summary_count(&a, 1)?;
            let cb1 = summary_count(&b, 1)?;
            let ca2 = summary_count(&a, 2)?;
            let cb2 = summary_count(&b, 2)?;
            let (second_open, second_ans) = run_pair(&a, &b).await?;
            Ok::<_, String>((first_open, first_ans, second_open, second_ans, ca1, cb1, ca2, cb2))
        });

        prop_assert!(outcome.is_ok());
        if let Ok(Ok((first_open, first_ans, second_open, second_ans, ca1, cb1, ca2, cb2))) = outcome {
            prop_assert_eq!(ca1, u1_len);
            prop_assert_eq!(cb1, u1_len);
            prop_assert_eq!(ca2, u2_len);
            prop_assert_eq!(cb2, u2_len);
            prop_assert_eq!(first_open.admitted, missing_on_a);
            prop_assert_eq!(first_ans.admitted, missing_on_b);
            prop_assert_eq!(first_open.refused, 0);
            prop_assert_eq!(first_ans.refused, 0);
            prop_assert_eq!(first_open.rejected, 0);
            prop_assert_eq!(first_ans.rejected, 0);
            prop_assert!(first_open.turns.saturating_add(first_ans.turns) <= MAX_TURNS);

            // Second exchange over converged state is idempotent.
            prop_assert_eq!(second_open.admitted, 0);
            prop_assert_eq!(second_ans.admitted, 0);
            prop_assert_eq!(second_open.refused, 0);
            prop_assert_eq!(second_ans.refused, 0);
            prop_assert_eq!(second_open.rejected, 0);
            prop_assert_eq!(second_ans.rejected, 0);
        } else {
            prop_assert!(false, "multi-journal exchange returned error");
        }
    }

    #[test]
    fn refusing_policy_preserves_receiver_state_and_tallies_refused(
        a_raw in prop::collection::vec(1_u64..=20_u64, 1..=10),
        b_raw in prop::collection::vec(1_u64..=20_u64, 0..=8),
    ) {
        let a_set: BTreeSet<u64> = a_raw.into_iter().collect();
        let b_set: BTreeSet<u64> = b_raw.into_iter().collect();
        let missing_on_b = a_set.difference(&b_set).count();
        let b_expected = u64::try_from(b_set.len()).unwrap_or(0);

        let a_entries = vec![(3_u8, a_set.iter().copied().collect())];
        let b_entries = vec![(3_u8, b_set.iter().copied().collect())];

        let outcome = run_async(async {
            let a = build_state(&a_entries, true)?;
            let b = build_state(&b_entries, false)?;
            let (_opened, answered) = run_pair(&a, &b).await?;
            let b_after = summary_count(&b, 3)?;
            Ok::<_, String>((answered, b_after))
        });

        prop_assert!(outcome.is_ok());
        if let Ok(Ok((answered, b_after))) = outcome {
            prop_assert_eq!(answered.admitted, 0);
            prop_assert_eq!(answered.refused, missing_on_b);
            prop_assert_eq!(b_after, b_expected);
        } else {
            prop_assert!(false, "refusing policy exchange returned error");
        }
    }

    #[test]
    fn opening_determinism_deduplicates_journals_and_checks_constants(
        j_ids in prop::collection::vec(1_u8..=8_u8, 0..=12),
    ) {
        let journals: Vec<JournalId> = j_ids.iter().copied().map(journal).collect();
        let unique: BTreeSet<u8> = j_ids.into_iter().collect();
        let state = GossipState::new(GossipLog::new(GossipLimits::default()), &journals, |_| true);

        prop_assert_eq!(JOURNAL_GOSSIP_ALPN, b"/id-journal-gossip/1");
        prop_assert!(MAX_TURNS >= 2);
        prop_assert!(MAX_MESSAGES_PER_TURN >= 1);
        prop_assert_eq!(state.journals().len(), unique.len());

        let first = state.opening();
        let second = state.opening();
        prop_assert!(first.is_ok());
        prop_assert!(second.is_ok());
        if let (Ok(a), Ok(b)) = (first, second) {
            prop_assert_eq!(a.len(), 1);
            prop_assert!(!a[0].is_empty());
            prop_assert_eq!(a, b);
        }
    }

    #[test]
    fn malformed_frame_and_empty_turn_boundary_handling(
        tail in prop::collection::vec(any::<u8>(), 0..=24),
        send_empty_turn in any::<bool>(),
    ) {
        let mut garbage = vec![0xFF_u8, 0xFF_u8];
        garbage.extend_from_slice(&tail);

        let malformed_res = run_async(async {
            let b = build_state(&[(4_u8, Vec::new())], true)?;
            let (left, right) = tokio::io::duplex(1 << 16);
            let (_left_recv, mut left_send) = tokio::io::split(left);
            let (mut right_recv, mut right_send) = tokio::io::split(right);
            write_frame_to(&mut left_send, &garbage)
                .await
                .map_err(|e| format!("write garbage: {e}"))?;
            write_frame_to(&mut left_send, &[])
                .await
                .map_err(|e| format!("write terminator: {e}"))?;
            let err_flag = answer_exchange(&b, &mut right_recv, &mut right_send).await.is_err();
            let count_after = summary_count(&b, 4)?;
            Ok::<_, String>((err_flag, count_after))
        });

        prop_assert!(malformed_res.is_ok());
        if let Ok(Ok((err_flag, count_after))) = malformed_res {
            prop_assert!(err_flag);
            prop_assert_eq!(count_after, 0);
        } else {
            prop_assert!(false, "malformed frame harness failed");
        }

        let eof_res = run_async(async {
            let b = build_state(&[(4_u8, vec![1_u64])], true)?;
            let (mut left, right) = tokio::io::duplex(1 << 16);
            let (mut right_recv, mut right_send) = tokio::io::split(right);
            if send_empty_turn {
                write_frame_to(&mut left, &[])
                    .await
                    .map_err(|e| format!("write empty turn: {e}"))?;
            }
            drop(left);
            let tally = answer_exchange(&b, &mut right_recv, &mut right_send)
                .await
                .map_err(|e| format!("answer_exchange on empty/EOF: {e}"))?;
            Ok::<_, String>(tally)
        });

        prop_assert!(eof_res.is_ok());
        if let Ok(Ok(tally)) = eof_res {
            prop_assert_eq!(tally.admitted, 0);
            prop_assert_eq!(tally.refused, 0);
            prop_assert_eq!(tally.rejected, 0);
            prop_assert_eq!(tally.sent, 0);
            prop_assert_eq!(tally.turns, usize::from(send_empty_turn));
        } else {
            prop_assert!(false, "empty-turn/EOF harness failed");
        }
    }
}
