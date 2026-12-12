//! Contract tests for `fleet_agent::shortlist`.

use fleet_agent::shortlist::{
    DEFAULT_LOW_WATER, DEFAULT_TARGET, Entry, HANDED_TTL_SECS, LABEL_RANKS, RANK_UNRANKED,
    REFILL_FRESH_SECS, Shortlist, rank_of,
};

fn sample_entry(issue: u64, rank: u64) -> Entry {
    Entry {
        repo: "developing-today/code".to_string(),
        issue,
        title: format!("Issue #{issue}"),
        rank,
        why: "contract test".to_string(),
        labels: vec![],
        added_by: "tester".to_string(),
        added_at: 1_700_000_000,
    }
}

#[test]
fn constants_and_label_ranking() {
    assert_eq!(DEFAULT_LOW_WATER, 3);
    assert_eq!(DEFAULT_TARGET, 8);
    assert_eq!(REFILL_FRESH_SECS, 1800);
    assert_eq!(HANDED_TTL_SECS, 7200);
    assert_eq!(RANK_UNRANKED, 8);
    assert_eq!(LABEL_RANKS.len(), 10);

    assert_eq!(rank_of(&[]), RANK_UNRANKED);
    let (first_label, first_rank) = LABEL_RANKS[0];
    assert_eq!(rank_of(&[first_label.to_string()]), first_rank);
}

#[test]
fn shortlist_add_dedup_take_and_prune() {
    let mut sl = Shortlist::default();
    assert!(sl.is_low(DEFAULT_LOW_WATER));
    assert!(!sl.filled_recently(1_700_000_000));

    assert!(sl.add(sample_entry(101, 5)));
    assert!(
        !sl.add(sample_entry(101, 5)),
        "duplicate issue must be ignored"
    );
    assert!(sl.add(sample_entry(102, 2)));
    assert!(sl.has("developing-today/code", 101));
    assert!(sl.has("developing-today/code", 102));

    let taken = sl
        .take("agent-a", 1_700_000_100)
        .expect("should pop highest-priority entry");
    assert_eq!(taken.issue, 102);
    assert!(!sl.has("developing-today/code", 102));
    assert!(sl.recently_handed("developing-today/code", 102));

    sl.prune(1_700_000_100 + HANDED_TTL_SECS + 1);
    assert!(!sl.recently_handed("developing-today/code", 102));
}
