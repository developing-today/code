#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_events::event_store::range::{
    DEFAULT_FRAME_BUDGET, DEFAULT_K, DEFAULT_SESSION_BUDGET, DEFAULT_T, ENTRY_CHARGE, FRAME_CAP,
    Params, Party, all_skip, check_bounds, decode_frame, frame_entry_count, frames, simulate,
};


/// Build a 72-byte range key whose bytes are all `b` (the production
/// key length grew from 40 to 72 bytes; ordering is unchanged).
fn key(b: u8) -> [u8; 72] {
    [b; 72]
}

#[test]
fn range_params_constants_and_budget_validation() {
    assert_eq!(DEFAULT_K, 16);
    assert_eq!(DEFAULT_T, 16);
    assert!(DEFAULT_FRAME_BUDGET <= FRAME_CAP);
    assert!(DEFAULT_SESSION_BUDGET >= DEFAULT_FRAME_BUDGET);
    assert!(ENTRY_CHARGE > 0);

    let params = Params::new(DEFAULT_K, DEFAULT_T)
        .unwrap()
        .with_frame_budget(DEFAULT_FRAME_BUDGET)
        .unwrap()
        .with_session_budget(DEFAULT_SESSION_BUDGET)
        .unwrap();
    assert_eq!(params.k(), DEFAULT_K);
    assert_eq!(params.t(), DEFAULT_T);
    assert_eq!(params.frame_budget(), DEFAULT_FRAME_BUDGET);
    assert_eq!(params.session_budget(), DEFAULT_SESSION_BUDGET);

    assert!(Params::new(0, DEFAULT_T).is_err());
    assert!(Params::new(1, DEFAULT_T).is_err());
}

#[test]
fn simulate_reconciles_disjoint_and_overlapping_parties() {
    let p_a = Party::new(vec![
        (key(1), [1u8; 32]),
        (key(2), [2u8; 32]),
    ])
    .unwrap();
    let p_b = Party::new(vec![
        (key(2), [2u8; 32]),
        (key(3), [3u8; 32]),
    ])
    .unwrap();
    assert_eq!(p_a.len(), 2);
    assert!(!p_a.is_empty());

    let params = Params::new(DEFAULT_K, DEFAULT_T).unwrap();
    let sim = simulate(&p_a, params, &p_b, params, 16).unwrap();
    assert!(sim.flights >= 1);
    // Current semantics (range.rs property tests): both sides learn the
    // exact symmetric difference of the two parties' entries. The
    // learned vecs are in discovery order, so compare as sets.
    let mut learned_a = sim.learned_a.clone();
    let mut learned_b = sim.learned_b.clone();
    learned_a.sort_unstable();
    learned_b.sort_unstable();
    assert_eq!(learned_a, vec![[1u8; 32], [3u8; 32]]);
    assert_eq!(learned_b, vec![[1u8; 32], [3u8; 32]]);
}

#[test]
fn frames_and_decode_frame_roundtrip_and_check_bounds() {
    let party = Party::new(vec![(key(7), [7u8; 32])]).unwrap();
    let msg = vec![party.full_range()];
    check_bounds(&msg).unwrap();
    assert!(!all_skip(&msg));

    let encoded = frames(&msg, DEFAULT_FRAME_BUDGET).unwrap();
    assert_eq!(encoded.len(), 1);
    assert_eq!(frame_entry_count(&encoded[0]).unwrap(), 1);
    // decode_frame returns the frame's `more` flag: a single frame is the
    // last one, so `more` is false.
    let (more, decoded) = decode_frame(&encoded[0]).unwrap();
    assert!(!more);
    assert_eq!(decoded.len(), 1);
}
