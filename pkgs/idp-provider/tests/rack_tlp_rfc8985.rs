//! Unit tests for the RFC 8985 RACK-TLP model (code#25108).
//!
//! Named oracles: RFC 8985 §7.2 (the reordering window: base
//! `min_RTT / 4`, inflation on detected reordering, reset after
//! 16 recovery episodes without reordering) and §8 (the TLP probe
//! timer: `PTO = 2 * SRTT`, one probe in flight, `end_seq`
//! bookkeeping). Flights are scripted segment lists on a
//! microsecond clock, including reordered and tail-dropped cases.

use idp_provider::rack_tlp::{REO_WND_RESET_EPISODES, Rack, Segment, Tlp};

fn seg(seq: u64, xmit_time_us: u64, acked: bool) -> Segment {
    Segment {
        seq,
        end_seq: seq + 1000,
        xmit_time_us,
        acked,
    }
}

// ---- RACK.reo_wnd: base value --------------------------------------

#[test]
fn reo_wnd_starts_at_min_rtt_over_4() {
    let rack = Rack::new(40_000, 40_000);
    assert_eq!(rack.reo_wnd_us(), 10_000);
    let rack = Rack::new(100_000, 60_000);
    assert_eq!(rack.reo_wnd_us(), 15_000);
}

// ---- RACK loss detection -------------------------------------------

#[test]
fn segment_outstanding_beyond_reo_wnd_is_lost() {
    // min_rtt 40ms -> reo_wnd 10ms. Segment 0 sent at t=0 is still
    // unacknowledged when a segment sent at t=30ms gets ACKed:
    // 0 + 10ms < 30ms, so segment 0 is declared lost.
    let rack = Rack::new(40_000, 40_000);
    let flight = vec![seg(0, 0, false), seg(1000, 30_000, true)];
    assert_eq!(rack.detect_losses(&flight, 30_000), vec![0]);
}

#[test]
fn segment_within_reo_wnd_is_not_lost() {
    // Same window: a segment sent at t=25ms has only been
    // outstanding 5ms past the ACKed segment's send time — inside
    // the reordering window, so no loss declaration.
    let rack = Rack::new(40_000, 40_000);
    let flight = vec![seg(0, 25_000, false), seg(1000, 30_000, true)];
    assert!(rack.detect_losses(&flight, 30_000).is_empty());
}

#[test]
fn acked_segments_are_never_declared_lost() {
    let rack = Rack::new(40_000, 40_000);
    let flight = vec![seg(0, 0, true), seg(1000, 30_000, true)];
    assert!(rack.detect_losses(&flight, 30_000).is_empty());
}

#[test]
fn tail_of_flight_is_not_rack_detectable() {
    // The last segment is dropped and nothing is sent after it, so
    // no ACK of a later segment can ever condemn it: RACK sees no
    // loss. This blind spot is what TLP exists to cover.
    let rack = Rack::new(40_000, 40_000);
    let flight = vec![
        seg(0, 0, true),
        seg(1000, 1_000, true),
        seg(2000, 2_000, false), // tail, dropped
    ];
    // Latest ACKed transmit time is t=1ms (segment 1000).
    assert!(rack.detect_losses(&flight, 1_000).is_empty());
}

// ---- Adaptive reo_wnd: inflation and the 16-episode reset ----------

#[test]
fn reordering_inflates_reo_wnd_and_suppresses_spurious_loss() {
    let mut rack = Rack::new(40_000, 40_000);
    // Flight where segment 0 is merely reordered, not lost: it is
    // declared lost under the base window (see the loss test)...
    let flight = vec![seg(0, 0, false), seg(1000, 30_000, true)];
    assert_eq!(rack.detect_losses(&flight, 30_000), vec![0]);
    // ...then its ACK arrives, proving reordering. The window
    // inflates by one base step (10ms -> 20ms)...
    rack.note_reordering();
    assert_eq!(rack.reo_wnd_us(), 20_000);
    // ...and an identically-shaped flight no longer condemns the
    // early segment as aggressively: sent at t=15ms, it is inside
    // the inflated window relative to the t=30ms ACK.
    let flight = vec![seg(0, 15_000, false), seg(1000, 30_000, true)];
    assert!(rack.detect_losses(&flight, 30_000).is_empty());
}

#[test]
fn reo_wnd_inflation_is_capped_at_srtt() {
    let mut rack = Rack::new(40_000, 40_000);
    for _ in 0..20 {
        rack.note_reordering();
    }
    assert_eq!(rack.reo_wnd_us(), 40_000, "cap is SRTT");
}

#[test]
fn sixteen_clean_episodes_reset_reo_wnd() {
    let mut rack = Rack::new(40_000, 40_000);
    rack.note_reordering();
    rack.note_reordering();
    assert_eq!(rack.reo_wnd_us(), 30_000);
    // 15 clean episodes: still inflated.
    for _ in 0..(REO_WND_RESET_EPISODES - 1) {
        rack.note_recovery_episode();
    }
    assert_eq!(rack.reo_wnd_us(), 30_000);
    // The 16th consecutive clean episode resets to base.
    rack.note_recovery_episode();
    assert_eq!(rack.reo_wnd_us(), 10_000);
    assert_eq!(rack.episodes_without_reordering(), 0);
}

#[test]
fn reordering_restarts_the_episode_count() {
    let mut rack = Rack::new(40_000, 40_000);
    rack.note_reordering();
    for _ in 0..(REO_WND_RESET_EPISODES - 1) {
        rack.note_recovery_episode();
    }
    // One episode short of reset — but reordering shows up again,
    // so the count restarts and the window survives another 15.
    rack.note_reordering();
    assert_eq!(rack.episodes_without_reordering(), 0);
    for _ in 0..(REO_WND_RESET_EPISODES - 1) {
        rack.note_recovery_episode();
    }
    assert!(rack.reo_wnd_us() > Rack::base_reo_wnd(40_000));
    rack.note_recovery_episode();
    assert_eq!(rack.reo_wnd_us(), Rack::base_reo_wnd(40_000));
}

// ---- TLP: PTO and the single-probe invariant ------------------------

#[test]
fn pto_is_twice_srtt() {
    let tlp = Tlp::new(40_000);
    assert_eq!(tlp.pto_us(), 80_000);
    let mut tlp = Tlp::new(40_000);
    tlp.update_rtt(25_000);
    assert_eq!(tlp.pto_us(), 50_000);
}

#[test]
fn only_one_probe_in_flight() {
    let mut tlp = Tlp::new(40_000);
    let probe = tlp.on_pto_expired(4000).expect("first probe arms");
    assert_eq!(probe.end_seq, 4000);
    assert!(tlp.probe_in_flight());
    assert_eq!(tlp.end_seq(), 4000);
    // PTO expires again before the probe is ACKed: no second probe.
    assert_eq!(tlp.on_pto_expired(4000), None);
    assert!(tlp.probe_in_flight());
}

#[test]
fn ack_short_of_end_seq_leaves_probe_in_flight() {
    let mut tlp = Tlp::new(40_000);
    tlp.on_pto_expired(4000);
    // ACK covers only up to sequence 2000 — earlier data, not the
    // probe. The probe stays in flight and no new probe arms.
    tlp.on_ack(2000);
    assert!(tlp.probe_in_flight());
    assert_eq!(tlp.on_pto_expired(4000), None);
}

#[test]
fn ack_reaching_end_seq_clears_the_probe() {
    let mut tlp = Tlp::new(40_000);
    tlp.on_pto_expired(4000);
    tlp.on_ack(4000);
    assert!(!tlp.probe_in_flight());
    // With the probe cleared, a later PTO may arm a fresh probe
    // against the new flight end.
    let probe = tlp.on_pto_expired(6000).expect("new probe arms");
    assert_eq!(probe.end_seq, 6000);
}

#[test]
fn tail_drop_recovery_via_tlp_probe() {
    // End-to-end shape of the tail-loss case: three segments ACKed,
    // the tail dropped. RACK declares nothing (no later ACK can
    // exist); the PTO fires and the single probe retransmits the
    // tail; its ACK both clears the probe and completes the flight.
    let rack = Rack::new(40_000, 40_000);
    let mut tlp = Tlp::new(40_000);
    let mut flight = vec![
        seg(0, 0, true),
        seg(1000, 1_000, true),
        seg(2000, 2_000, true),
        seg(3000, 3_000, false), // tail, dropped
    ];
    assert!(rack.detect_losses(&flight, 2_000).is_empty());
    let probe = tlp.on_pto_expired(4000).expect("probe arms at PTO");
    assert_eq!(probe.end_seq, 4000);
    // The probe's retransmission of the tail is ACKed.
    flight[3].acked = true;
    tlp.on_ack(4000);
    assert!(!tlp.probe_in_flight());
    assert!(flight.iter().all(|s| s.acked));
}
