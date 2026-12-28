//! Property-based tests for `id_sync::journal_gossip_net` (`GossipState`,
//! `open_exchange`, `answer_exchange`, and `ExchangeTally` convergence,
//! idempotency, refusal accounting, and multi-journal reconciliation).

use std::collections::BTreeSet;
use std::sync::Mutex;

use ed25519_dalek::SigningKey;
use id_core::graph::journal::JournalId;
use id_core::graph::journal_gossip::{GossipLimits, GossipLog, GossipRecord};
use id_core::graph::journal_reconcile::WriterKeyFence;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;
use id_sync::journal_gossip_net::{
    ExchangeTally, GossipState, MAX_TURNS, answer_exchange, open_exchange,
};
use proptest::prelude::*;

fn journal_id(tag: u8) -> JournalId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [tag; 32]))
}

fn build_state(
    journals: &[JournalId],
    entries: &[(JournalId, u64)],
    accept: bool,
) -> Result<Mutex<GossipState>, String> {
    let mut log = GossipLog::new(GossipLimits::default());
    let writer_key = SigningKey::from_bytes(&[7_u8; 32])
        .verifying_key()
        .to_bytes();
    for &(jid, seq) in entries {
        log.publish(&GossipRecord::Fence(WriterKeyFence {
            journal_id: jid,
            scope_digest: [9_u8; 32],
            fenced_writer_key: writer_key,
            fenced_after_seq: seq,
        }))
        .map_err(|err| format!("publish failed: {err:?}"))?;
    }
    Ok(Mutex::new(GossipState::new(log, journals, move |_| accept)))
}

fn run_duplex_exchange(
    a: &Mutex<GossipState>,
    b: &Mutex<GossipState>,
) -> Result<(ExchangeTally, ExchangeTally), String> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| format!("runtime build failed: {err}"))?;
    rt.block_on(async {
        let (left, right) = tokio::io::duplex(1 << 16);
        let (mut left_recv, mut left_send) = tokio::io::split(left);
        let (mut right_recv, mut right_send) = tokio::io::split(right);
        let (opened, answered) = tokio::join!(
            open_exchange(a, &mut left_recv, &mut left_send),
            answer_exchange(b, &mut right_recv, &mut right_send),
        );
        let o = opened.map_err(|err| format!("open_exchange failed: {err}"))?;
        let ans = answered.map_err(|err| format!("answer_exchange failed: {err}"))?;
        Ok((o, ans))
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn two_peers_converge_to_union_and_repeat_exchange_is_idempotent(
        seqs_a in prop::collection::btree_set(1_u64..=64_u64, 0..=8),
        seqs_b in prop::collection::btree_set(1_u64..=64_u64, 0..=8),
    ) {
        let j = journal_id(1);
        let entries_a: Vec<(JournalId, u64)> = seqs_a.iter().map(|&s| (j, s)).collect();
        let entries_b: Vec<(JournalId, u64)> = seqs_b.iter().map(|&s| (j, s)).collect();

        let state_a = match build_state(&[j], &entries_a, true) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "{err}");
                unreachable!()
            }
        };
        let state_b = match build_state(&[j], &entries_b, true) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "{err}");
                unreachable!()
            }
        };

        let union: BTreeSet<u64> = seqs_a.union(&seqs_b).copied().collect();
        let expected_a_admit = union.len().saturating_sub(seqs_a.len());
        let expected_b_admit = union.len().saturating_sub(seqs_b.len());

        let (opened, answered) = match run_duplex_exchange(&state_a, &state_b) {
            Ok(pair) => pair,
            Err(err) => {
                prop_assert!(false, "{err}");
                unreachable!()
            }
        };

        prop_assert_eq!(opened.admitted, expected_a_admit);
        prop_assert_eq!(answered.admitted, expected_b_admit);
        prop_assert_eq!(opened.refused, 0);
        prop_assert_eq!(answered.refused, 0);
        prop_assert_eq!(opened.rejected, 0);
        prop_assert_eq!(answered.rejected, 0);
        prop_assert!(opened.turns + answered.turns <= MAX_TURNS);

        if let (Ok(ga), Ok(gb)) = (state_a.lock(), state_b.lock()) {
            prop_assert_eq!(ga.log().summary(&j), gb.log().summary(&j));
        } else {
            prop_assert!(false, "mutex poisoned");
        }

        // Second exchange after convergence admits zero new records.
        let (opened2, answered2) = match run_duplex_exchange(&state_a, &state_b) {
            Ok(pair) => pair,
            Err(err) => {
                prop_assert!(false, "{err}");
                unreachable!()
            }
        };
        prop_assert_eq!(opened2.admitted, 0);
        prop_assert_eq!(answered2.admitted, 0);
        prop_assert_eq!(opened2.refused, 0);
        prop_assert_eq!(answered2.refused, 0);
        prop_assert_eq!(opened2.rejected, 0);
        prop_assert_eq!(answered2.rejected, 0);
    }

    #[test]
    fn refusing_policy_admits_zero_records_and_tallies_refusals(
        seqs_a in prop::collection::btree_set(1_u64..=32_u64, 0..=4),
        seqs_b in prop::collection::btree_set(33_u64..=64_u64, 1..=6),
    ) {
        let j = journal_id(2);
        let entries_a: Vec<(JournalId, u64)> = seqs_a.iter().map(|&s| (j, s)).collect();
        let entries_b: Vec<(JournalId, u64)> = seqs_b.iter().map(|&s| (j, s)).collect();

        let state_a = match build_state(&[j], &entries_a, false) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "{err}");
                unreachable!()
            }
        };
        let state_b = match build_state(&[j], &entries_b, true) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "{err}");
                unreachable!()
            }
        };

        let summary_a_before = match state_a.lock() {
            Ok(g) => g.log().summary(&j),
            Err(_) => {
                prop_assert!(false, "mutex poisoned");
                unreachable!()
            }
        };

        let (opened, answered) = match run_duplex_exchange(&state_a, &state_b) {
            Ok(pair) => pair,
            Err(err) => {
                prop_assert!(false, "{err}");
                unreachable!()
            }
        };

        prop_assert_eq!(opened.admitted, 0);
        prop_assert_eq!(opened.refused, seqs_b.len());
        prop_assert_eq!(opened.rejected, 0);
        prop_assert_eq!(answered.admitted, seqs_a.len());
        prop_assert_eq!(answered.refused, 0);

        if let Ok(ga) = state_a.lock() {
            prop_assert_eq!(ga.log().summary(&j), summary_a_before);
        } else {
            prop_assert!(false, "mutex poisoned");
        }
    }

    #[test]
    fn multi_journal_exchange_reconciles_each_journal_independently(
        j1_a in prop::collection::btree_set(1_u64..=32_u64, 0..=5),
        j1_b in prop::collection::btree_set(1_u64..=32_u64, 0..=5),
        j2_a in prop::collection::btree_set(1_u64..=32_u64, 0..=5),
        j2_b in prop::collection::btree_set(1_u64..=32_u64, 0..=5),
    ) {
        let j1 = journal_id(10);
        let j2 = journal_id(20);

        let mut entries_a: Vec<(JournalId, u64)> = j1_a.iter().map(|&s| (j1, s)).collect();
        entries_a.extend(j2_a.iter().map(|&s| (j2, s)));
        let mut entries_b: Vec<(JournalId, u64)> = j1_b.iter().map(|&s| (j1, s)).collect();
        entries_b.extend(j2_b.iter().map(|&s| (j2, s)));

        let state_a = match build_state(&[j1, j2], &entries_a, true) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "{err}");
                unreachable!()
            }
        };
        let state_b = match build_state(&[j1, j2], &entries_b, true) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "{err}");
                unreachable!()
            }
        };

        let u1: BTreeSet<u64> = j1_a.union(&j1_b).copied().collect();
        let u2: BTreeSet<u64> = j2_a.union(&j2_b).copied().collect();
        let expected_a_admit = u1.len().saturating_sub(j1_a.len())
            + u2.len().saturating_sub(j2_a.len());
        let expected_b_admit = u1.len().saturating_sub(j1_b.len())
            + u2.len().saturating_sub(j2_b.len());

        let (opened, answered) = match run_duplex_exchange(&state_a, &state_b) {
            Ok(pair) => pair,
            Err(err) => {
                prop_assert!(false, "{err}");
                unreachable!()
            }
        };

        prop_assert_eq!(opened.admitted, expected_a_admit);
        prop_assert_eq!(answered.admitted, expected_b_admit);
        prop_assert!(opened.turns + answered.turns <= MAX_TURNS);

        if let (Ok(ga), Ok(gb)) = (state_a.lock(), state_b.lock()) {
            prop_assert_eq!(ga.log().summary(&j1), gb.log().summary(&j1));
            prop_assert_eq!(ga.log().summary(&j2), gb.log().summary(&j2));
        } else {
            prop_assert!(false, "mutex poisoned");
        }
    }
}
