//! Deterministic packet-loss simulation tests for the RFC 6675
//! SACK scoreboard (issue #25087).
//!
//! Oracle: RFC 6675 §4 (`IsLost`, DupThresh = 3), §5.1 (`SetPipe`),
//! §5.2 (`NextSeg` Rules 1–4 incl. the RescueRxt tail-loss
//! rescue). Each test scripts an exact send / cumulative-ACK /
//! SACK sequence — no randomness, no timers — and pins the
//! scoreboard's decisions.

use idp_provider::sack_scoreboard::{DUP_THRESH, NextSeg, Scoreboard};

/// Send segments `1..=n` in order.
fn sent(n: u64) -> Scoreboard {
    let mut sb = Scoreboard::new();
    for seq in 1..=n {
        sb.on_send(seq);
    }
    sb
}

#[test]
fn is_lost_needs_dup_thresh_sacked_above() {
    assert_eq!(DUP_THRESH, 3);
    let mut sb = sent(6);
    sb.on_sack(5, 6);
    // Only 2 SACKed above segment 3: below DupThresh, not lost.
    assert!(!sb.is_lost(3));
    assert!(!sb.is_lost(4));
    sb.on_sack(4, 4);
    // Now 3 SACKed above both 2 and 3: both are lost.
    assert!(sb.is_lost(3));
    assert!(sb.is_lost(2));
    // A SACKed segment itself is not "lost" by this test (nothing
    // above it reaches the threshold here), and a cumulatively
    // ACKed segment is never lost.
    assert!(!sb.is_lost(6));
    sb.on_cumulative_ack(3);
    assert!(!sb.is_lost(3));
    assert!(!sb.is_lost(2));
}

#[test]
fn set_pipe_counts_unsacked_outstanding() {
    let mut sb = sent(8);
    sb.on_cumulative_ack(2);
    sb.on_sack(5, 6);
    // Outstanding window 3..=8, SACKed {5, 6}: pipe = 6 - 2 = 4.
    assert_eq!(sb.set_pipe(), 4);
    sb.on_cumulative_ack(4);
    // Window 5..=8, SACKed {5, 6}: pipe = {7, 8} = 2.
    assert_eq!(sb.set_pipe(), 2);
    assert_eq!(sb.pipe(), 2);
}

#[test]
fn next_seg_rule1_prefers_new_data_under_cwnd() {
    let mut sb = sent(4);
    sb.on_sack(2, 4);
    // Segment 1 is lost (3 SACKed above), but Rule 1 wins while
    // Pipe < cwnd and unsent data remains.
    assert!(sb.is_lost(1));
    sb.set_pipe();
    assert_eq!(sb.next_seg(10, true), NextSeg::NewData(5));
}

#[test]
fn next_seg_rule1_blocked_at_cwnd() {
    let mut sb = sent(5);
    // Nothing SACKed: pipe = 5, cwnd = 5, so no new data and
    // nothing is lost either.
    assert_eq!(sb.set_pipe(), 5);
    assert_eq!(sb.next_seg(5, true), NextSeg::None);
}

#[test]
fn next_seg_rule2_retransmits_oldest_lost_first() {
    let mut sb = sent(7);
    sb.on_sack(4, 7);
    // Segments 1, 2, 3 are all lost (4, 3, ... SACKed above);
    // Rule 2 walks them oldest first, skipping retransmitted ones.
    sb.set_pipe();
    assert_eq!(sb.next_seg(10, false), NextSeg::Retransmit(1));
    sb.on_transmit(NextSeg::Retransmit(1));
    assert_eq!(sb.next_seg(10, false), NextSeg::Retransmit(2));
    sb.on_transmit(NextSeg::Retransmit(2));
    assert_eq!(sb.next_seg(10, false), NextSeg::Retransmit(3));
    sb.on_transmit(NextSeg::Retransmit(3));
    assert_eq!(sb.next_seg(10, false), NextSeg::None);
    assert_eq!(sb.high_rxt(), 3);
    assert!(sb.is_rexmit(2));
}

#[test]
fn rescue_rxt_fires_once_for_tail_loss() {
    let mut sb = sent(4);
    sb.on_cumulative_ack(1);
    // Only the tail segment is SACKed: segment 2 has just 1 SACKed
    // above it and can never reach DupThresh — the tail-loss case.
    sb.on_sack(4, 4);
    assert!(!sb.is_lost(2));
    assert_eq!(sb.set_pipe(), 2);
    assert_eq!(sb.next_seg(10, false), NextSeg::Rescue(2));
    sb.on_transmit(NextSeg::Rescue(2));
    // The rescue retransmission is outstanding: pipe grows by one.
    assert_eq!(sb.set_pipe(), 3);
    // And the rescue does not fire twice for the same tail.
    assert_eq!(sb.next_seg(10, false), NextSeg::None);
    // SACKing the rescued segment discharges the rescue.
    sb.on_sack(2, 2);
    assert_eq!(sb.set_pipe(), 1);
}

#[test]
fn rescue_requires_tail_sacked() {
    let mut sb = sent(4);
    sb.on_cumulative_ack(1);
    // A middle segment SACKed, tail still in flight: no rescue.
    sb.on_sack(3, 3);
    sb.set_pipe();
    assert_eq!(sb.next_seg(10, false), NextSeg::None);
}

#[test]
fn rescue_blocked_when_oldest_unacked_is_sacked() {
    let mut sb = sent(4);
    sb.on_cumulative_ack(1);
    // Oldest unacknowledged (2) is already SACKed; segment 3 has
    // only the tail SACKed above it, so it is not lost either.
    sb.on_sack(2, 2);
    sb.on_sack(4, 4);
    sb.set_pipe();
    assert_eq!(sb.next_seg(10, false), NextSeg::None);
}

#[test]
fn rescue_discharged_by_cumulative_ack() {
    let mut sb = sent(4);
    sb.on_cumulative_ack(1);
    sb.on_sack(4, 4);
    sb.set_pipe();
    assert_eq!(sb.next_seg(10, false), NextSeg::Rescue(2));
    sb.on_transmit(NextSeg::Rescue(2));
    assert_eq!(sb.set_pipe(), 3);
    // The cumulative ACK passing the rescued segment discharges
    // the outstanding rescue: pipe back to the unsacked remainder.
    sb.on_cumulative_ack(2);
    assert_eq!(sb.set_pipe(), 1);
}
