//! Offline-replay verification tests for `id_worlds::creator_placement` (#16617).
//!
//! Covers adversarial wire injection (`#[serde(deny_unknown_fields)]`),
//! future-timestamp and epoch-boundary replay arithmetic, sub-day floor
//! thresholds, permutation/duplicate/`under_review` invariance, exact-match
//! transparency coverage, and full-field discrepancy reporting in
//! [`id_worlds::creator_placement::verify_served`].

use std::error::Error;

use id_worlds::creator_placement::{
    CONTINUITY_MAX_GAP_DAYS, CONTINUITY_WINDOW_DAYS, Continuity, DAY_MS, Discrepancy, ListingFacts,
    PlacementSignals, RECENCY_FRESH_DAYS, RECENCY_RECENT_DAYS, Recency, SignalKind,
    TransparencyCompleteness, UpdateRecency, compute_signals, publication_continuity,
    transparency_completeness, update_recency, verify_served,
};
use id_worlds::program_bundle::ProgramIdentity;

const BASE_NOW_MS: u64 = 1_795_000_000_000;

fn days(n: u64) -> u64 {
    n * DAY_MS
}

fn baseline_facts() -> ListingFacts {
    ListingFacts {
        identity: ProgramIdentity {
            author: "aa".repeat(32),
            name: "offline-replay-quiz".to_owned(),
            version: 9,
            content_hash: "bb".repeat(32),
        },
        first_listed_at_ms: BASE_NOW_MS - days(60),
        publication_times_ms: [60, 53, 46, 39, 32, 25, 18, 11, 4]
            .iter()
            .map(|&d| BASE_NOW_MS - days(d))
            .collect(),
        worlds: vec!["quiz-hall".to_owned(), "chat-den".to_owned()],
        transparency_worlds: vec!["quiz-hall".to_owned(), "chat-den".to_owned()],
        under_review: false,
    }
}

#[test]
fn offline_replay_rejects_unknown_fields_and_paid_placement_injection() -> Result<(), Box<dyn Error>>
{
    let facts = baseline_facts();
    let signals = compute_signals(&facts, BASE_NOW_MS);

    let mut facts_json = serde_json::to_value(&facts)?;
    if let Some(obj) = facts_json.as_object_mut() {
        obj.insert("paid_boost".to_owned(), serde_json::json!(100));
    }
    assert!(serde_json::from_value::<ListingFacts>(facts_json).is_err());

    let mut signals_json = serde_json::to_value(signals)?;
    if let Some(obj) = signals_json.as_object_mut() {
        obj.insert("rank_weight".to_owned(), serde_json::json!(99));
    }
    assert!(serde_json::from_value::<PlacementSignals>(signals_json).is_err());

    let mut cont_json = serde_json::to_value(signals.continuity)?;
    if let Some(obj) = cont_json.as_object_mut() {
        obj.insert("payment_tier".to_owned(), serde_json::json!("gold"));
    }
    assert!(serde_json::from_value::<Continuity>(cont_json).is_err());

    let mut rec_json = serde_json::to_value(signals.update_recency)?;
    if let Some(obj) = rec_json.as_object_mut() {
        obj.insert("sponsored".to_owned(), serde_json::json!(true));
    }
    assert!(serde_json::from_value::<UpdateRecency>(rec_json).is_err());

    let mut trans_json = serde_json::to_value(signals.transparency)?;
    if let Some(obj) = trans_json.as_object_mut() {
        obj.insert("override_complete".to_owned(), serde_json::json!(true));
    }
    assert!(serde_json::from_value::<TransparencyCompleteness>(trans_json).is_err());

    let mut tampered = signals;
    tampered.continuity.continuous = !tampered.continuity.continuous;
    let Err(discrepancy) = verify_served(&tampered, &facts, BASE_NOW_MS) else {
        return Err("expected discrepancy for tampered continuity".into());
    };
    let mut disc_json = serde_json::to_value(&discrepancy)?;
    if let Some(obj) = disc_json.as_object_mut() {
        obj.insert("operator_note".to_owned(), serde_json::json!("ignored"));
    }
    assert!(serde_json::from_value::<Discrepancy>(disc_json).is_err());

    Ok(())
}

#[test]
fn offline_replay_future_timestamps_cannot_bridge_continuity_gaps() {
    let mut facts = baseline_facts();
    // Silence from 25 days ago to 4 days ago (21-day gap), plus forged future timestamps.
    facts.publication_times_ms = vec![
        BASE_NOW_MS - days(60),
        BASE_NOW_MS - days(25),
        BASE_NOW_MS - days(4),
        BASE_NOW_MS + 1,
        BASE_NOW_MS + days(3),
        u64::MAX,
    ];

    let cont = publication_continuity(&facts, BASE_NOW_MS);
    assert!(cont.listed_before_window);
    assert_eq!(cont.longest_gap_days, 21);
    assert!(!cont.continuous);

    // Contrasting recency semantics: max() picks the future timestamp and saturates age to 0.
    let rec = update_recency(&facts, BASE_NOW_MS);
    assert_eq!(rec.age_days, Some(0));
    assert_eq!(rec.recency, Recency::Fresh);
}

#[test]
fn offline_replay_subday_floor_boundaries_and_epoch_underflow_safety() {
    let mut facts = baseline_facts();

    // Gap of 7 days + (DAY_MS - 1) ms floors to 7 days => still continuous.
    let subday_max = CONTINUITY_MAX_GAP_DAYS * DAY_MS + (DAY_MS - 1);
    facts.publication_times_ms = vec![
        BASE_NOW_MS - days(21),
        BASE_NOW_MS - days(14),
        BASE_NOW_MS - subday_max,
    ];
    let ok_cont = publication_continuity(&facts, BASE_NOW_MS);
    assert_eq!(ok_cont.longest_gap_days, CONTINUITY_MAX_GAP_DAYS);
    assert!(ok_cont.continuous);

    // Gap of exactly 8 days breaks continuity.
    facts.publication_times_ms = vec![
        BASE_NOW_MS - days(21),
        BASE_NOW_MS - days(14),
        BASE_NOW_MS - days(CONTINUITY_MAX_GAP_DAYS + 1),
    ];
    let broken_cont = publication_continuity(&facts, BASE_NOW_MS);
    assert_eq!(broken_cont.longest_gap_days, CONTINUITY_MAX_GAP_DAYS + 1);
    assert!(!broken_cont.continuous);

    // Sub-day floor boundaries for Fresh / Recent / Stale.
    facts.publication_times_ms = vec![BASE_NOW_MS - (RECENCY_FRESH_DAYS * DAY_MS + (DAY_MS - 1))];
    assert_eq!(update_recency(&facts, BASE_NOW_MS).recency, Recency::Fresh);

    facts.publication_times_ms = vec![BASE_NOW_MS - days(RECENCY_FRESH_DAYS + 1)];
    assert_eq!(update_recency(&facts, BASE_NOW_MS).recency, Recency::Recent);

    facts.publication_times_ms = vec![BASE_NOW_MS - (RECENCY_RECENT_DAYS * DAY_MS + (DAY_MS - 1))];
    assert_eq!(update_recency(&facts, BASE_NOW_MS).recency, Recency::Recent);

    facts.publication_times_ms = vec![BASE_NOW_MS - days(RECENCY_RECENT_DAYS + 1)];
    assert_eq!(update_recency(&facts, BASE_NOW_MS).recency, Recency::Stale);

    // Near Unix epoch: now_ms < CONTINUITY_WINDOW_DAYS * DAY_MS saturates window_start to 0.
    let early_now = days(5);
    facts.first_listed_at_ms = 0;
    facts.publication_times_ms = vec![days(2)];
    let epoch_ok = publication_continuity(&facts, early_now);
    assert_eq!(epoch_ok.window_days, CONTINUITY_WINDOW_DAYS);
    assert!(epoch_ok.listed_before_window);
    assert_eq!(epoch_ok.longest_gap_days, 3);
    assert!(epoch_ok.continuous);

    facts.first_listed_at_ms = 1;
    let epoch_late = publication_continuity(&facts, early_now);
    assert!(!epoch_late.listed_before_window);
    assert!(!epoch_late.continuous);
}

#[test]
fn offline_replay_permutation_duplicates_and_review_flag_invariance() -> Result<(), Box<dyn Error>>
{
    let base = baseline_facts();
    let expected = compute_signals(&base, BASE_NOW_MS);
    let expected_json = serde_json::to_string(&expected)?;

    let mut permuted = base.clone();
    permuted.publication_times_ms.reverse();
    permuted.publication_times_ms.push(BASE_NOW_MS - days(18));
    permuted.publication_times_ms.push(BASE_NOW_MS - days(4));
    permuted.under_review = true;

    let recomputed = compute_signals(&permuted, BASE_NOW_MS);
    assert_eq!(recomputed, expected);
    assert_eq!(serde_json::to_string(&recomputed)?, expected_json);
    assert_eq!(verify_served(&expected, &permuted, BASE_NOW_MS), Ok(()));

    Ok(())
}

#[test]
fn offline_replay_transparency_requires_exact_world_match_and_bounds_duplicates() {
    let mut facts = baseline_facts();
    facts.transparency_worlds = vec![
        "Quiz-Hall".to_owned(),
        " quiz-hall ".to_owned(),
        "chat-den".to_owned(),
        "chat-den".to_owned(),
        "unrelated-world".to_owned(),
    ];

    let tc = transparency_completeness(&facts);
    assert_eq!(tc.worlds, 2);
    assert_eq!(tc.logged_worlds, 1);
    assert!(!tc.complete);

    // Vacuous completeness when a listing names zero worlds.
    facts.worlds.clear();
    let empty_tc = transparency_completeness(&facts);
    assert_eq!(empty_tc.worlds, 0);
    assert_eq!(empty_tc.logged_worlds, 0);
    assert!(empty_tc.complete);
}

#[test]
fn offline_replay_verify_served_detects_sub_field_tampering_and_canonical_order()
-> Result<(), Box<dyn Error>> {
    let facts = baseline_facts();
    let exact = compute_signals(&facts, BASE_NOW_MS);
    assert_eq!(verify_served(&exact, &facts, BASE_NOW_MS), Ok(()));

    // Sub-field tampering while keeping top-level booleans and recency enum identical.
    let mut subtle_cont = exact;
    subtle_cont.continuity.longest_gap_days = 0;
    let Err(cont_err) = verify_served(&subtle_cont, &facts, BASE_NOW_MS) else {
        return Err("expected continuity discrepancy on longest_gap_days tamper".into());
    };
    assert_eq!(cont_err.mismatched, vec![SignalKind::Continuity]);

    let mut subtle_rec = exact;
    subtle_rec.update_recency.age_days = Some(0);
    let Err(rec_err) = verify_served(&subtle_rec, &facts, BASE_NOW_MS) else {
        return Err("expected recency discrepancy on age_days tamper".into());
    };
    assert_eq!(rec_err.mismatched, vec![SignalKind::UpdateRecency]);

    let mut subtle_trans = exact;
    subtle_trans.transparency.worlds = 3;
    subtle_trans.transparency.logged_worlds = 3;
    let Err(trans_err) = verify_served(&subtle_trans, &facts, BASE_NOW_MS) else {
        return Err("expected transparency discrepancy on world count tamper".into());
    };
    assert_eq!(trans_err.mismatched, vec![SignalKind::Transparency]);

    // All three tampered simultaneously => canonical definition order + JSON round-trip.
    let mut all_tampered = exact;
    all_tampered.continuity.window_days = 14;
    all_tampered.update_recency.recency = Recency::Stale;
    all_tampered.transparency.complete = false;

    let Err(all_err) = verify_served(&all_tampered, &facts, BASE_NOW_MS) else {
        return Err("expected discrepancy when all three signals are tampered".into());
    };
    assert_eq!(
        all_err.mismatched,
        vec![
            SignalKind::Continuity,
            SignalKind::UpdateRecency,
            SignalKind::Transparency,
        ]
    );
    assert_eq!(all_err.identity, facts.identity);
    assert_eq!(all_err.served, all_tampered);
    assert_eq!(all_err.recomputed, exact);

    let wire = serde_json::to_string(&all_err)?;
    let decoded: Discrepancy = serde_json::from_str(&wire)?;
    assert_eq!(decoded, all_err);

    Ok(())
}
