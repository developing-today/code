//! Defensive offline-replay verification tests for `id_core::graph::moderation_mute_list`.
//!
//! Covers same-`cts` retraction tie-breaking regardless of snapshot order,
//! expiry boundaries and clock-skew replay behavior, `MuteList::merge`
//! idempotency/commutativity/owner-mismatch refusal, and `validate()` ceiling
//! enforcement (`MAX_MUTE_ENTRIES`, `MAX_MUTE_TARGET_BYTES`,
//! `MAX_MUTE_REASON_BYTES`, and `exp > cts`).
//!
//! Refs #21550.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::moderation_mute_list::{
    MAX_MUTE_ENTRIES, MAX_MUTE_REASON_BYTES, MAX_MUTE_TARGET_BYTES, MuteEntry, MuteList,
    MuteListError,
};

fn entry(target: &str, reason: &str, cts: u64, exp: Option<u64>, retract: bool) -> MuteEntry {
    MuteEntry {
        target: target.to_owned(),
        reason: reason.to_owned(),
        cts,
        exp,
        retract,
    }
}

#[test]
fn retraction_wins_same_cts_tie_regardless_of_entry_order() {
    let target = "id://acct/alice";
    let mute = entry(target, "spam", 1_000, None, false);
    let retract = entry(target, "spam", 1_000, None, true);

    let forward = MuteList {
        owner: "pub-key-1".to_owned(),
        entries: vec![mute.clone(), retract.clone()],
    };
    let reversed = MuteList {
        owner: "pub-key-1".to_owned(),
        entries: vec![retract.clone(), mute],
    };

    assert!(forward.validate().is_ok());
    assert!(reversed.validate().is_ok());
    assert_eq!(forward.resolve(target, 1_500), None);
    assert_eq!(reversed.resolve(target, 1_500), None);
    assert!(!forward.is_muted(target, 1_500));
    assert!(!reversed.is_muted(target, 1_500));

    let mut remuted = forward;
    remuted.entries.push(entry(target, "abuse", 1_001, None, false));
    assert!(remuted.is_muted(target, 1_500));
    assert_eq!(
        remuted.resolve(target, 1_500).map(|e| e.cts),
        Some(1_001)
    );
}

#[test]
fn expiry_boundary_and_clock_skew_replay_semantics() {
    let target = "id://acct/bob";
    let list = MuteList {
        owner: "pub-key-1".to_owned(),
        entries: vec![
            entry(target, "old-permanent", 100, None, false),
            entry(target, "newer-temp", 200, Some(500), false),
        ],
    };
    assert!(list.validate().is_ok());

    // Just before expiry, the newer temporary entry governs.
    assert_eq!(
        list.resolve(target, 499).map(|e| e.reason.as_str()),
        Some("newer-temp")
    );
    // At exact expiry (exp <= now), the temporary entry is dead and the earlier live entry governs.
    assert_eq!(
        list.resolve(target, 500).map(|e| e.reason.as_str()),
        Some("old-permanent")
    );

    let temp_only = MuteList {
        owner: "pub-key-1".to_owned(),
        entries: vec![entry(target, "temp", 200, Some(500), false)],
    };
    assert!(temp_only.is_muted(target, 499));
    assert!(!temp_only.is_muted(target, 500));
    assert!(!temp_only.is_muted(target, u64::MAX));
}

#[test]
fn merge_is_idempotent_and_commutative_on_distinct_keys() {
    let snap_a = MuteList {
        owner: "pub-key-1".to_owned(),
        entries: vec![
            entry("id://acct/b", "spam", 200, None, false),
            entry("id://acct/a", "harassment", 100, Some(900), false),
        ],
    };
    let snap_b = MuteList {
        owner: "pub-key-1".to_owned(),
        entries: vec![
            entry("id://acct/a", "harassment", 100, Some(900), false),
            entry("id://acct/a", "harassment", 100, None, true),
            entry("id://acct/c", "offtopic", 300, None, false),
        ],
    };

    let ab = snap_a.merge(&snap_b).expect("same owner merge succeeds");
    let ba = snap_b.merge(&snap_a).expect("reversed merge succeeds");
    assert_eq!(ab, ba);

    let ab_again = ab.merge(&ab).expect("idempotent self-merge succeeds");
    assert_eq!(ab, ab_again);
    assert_eq!(ab.entries.len(), 4);
    assert!(!ab.is_muted("id://acct/a", 500));
    assert!(ab.is_muted("id://acct/b", 500));
    assert!(ab.is_muted("id://acct/c", 500));
}

#[test]
fn merge_refuses_cross_publisher_lists() {
    let a = MuteList {
        owner: "pub-key-1".to_owned(),
        entries: vec![entry("id://acct/x", "spam", 10, None, false)],
    };
    let b = MuteList {
        owner: "pub-key-2".to_owned(),
        entries: vec![entry("id://acct/y", "spam", 20, None, false)],
    };

    assert_eq!(a.merge(&b), Err(MuteListError::OwnerMismatch));
    assert_eq!(b.merge(&a), Err(MuteListError::OwnerMismatch));
}

#[test]
fn validate_rejects_empty_owner_bad_lengths_and_non_increasing_expiry() {
    let empty_owner = MuteList {
        owner: String::new(),
        entries: Vec::new(),
    };
    assert_eq!(
        empty_owner.validate(),
        Err(MuteListError::Malformed("empty owner"))
    );

    let bad_target = MuteList {
        owner: "pub-1".to_owned(),
        entries: vec![entry(
            &"a".repeat(MAX_MUTE_TARGET_BYTES + 1),
            "spam",
            10,
            None,
            false,
        )],
    };
    assert_eq!(
        bad_target.validate(),
        Err(MuteListError::Malformed("bad target length"))
    );

    let empty_target = MuteList {
        owner: "pub-1".to_owned(),
        entries: vec![entry("", "spam", 10, None, false)],
    };
    assert_eq!(
        empty_target.validate(),
        Err(MuteListError::Malformed("bad target length"))
    );

    let bad_reason = MuteList {
        owner: "pub-1".to_owned(),
        entries: vec![entry(
            "id://acct/x",
            &"r".repeat(MAX_MUTE_REASON_BYTES + 1),
            10,
            None,
            false,
        )],
    };
    assert_eq!(
        bad_reason.validate(),
        Err(MuteListError::Malformed("bad reason length"))
    );

    let exp_eq_cts = MuteList {
        owner: "pub-1".to_owned(),
        entries: vec![entry("id://acct/x", "spam", 100, Some(100), false)],
    };
    assert_eq!(
        exp_eq_cts.validate(),
        Err(MuteListError::Malformed("expiry not after creation"))
    );

    let exp_lt_cts = MuteList {
        owner: "pub-1".to_owned(),
        entries: vec![entry("id://acct/x", "spam", 100, Some(99), false)],
    };
    assert_eq!(
        exp_lt_cts.validate(),
        Err(MuteListError::Malformed("expiry not after creation"))
    );
}

#[test]
fn validate_enforces_max_mute_entries_ceiling() {
    let exact = MuteList {
        owner: "pub-1".to_owned(),
        entries: (0..MAX_MUTE_ENTRIES)
            .map(|i| entry(&format!("id://acct/{i}"), "spam", i as u64, None, false))
            .collect(),
    };
    assert!(exact.validate().is_ok());

    let mut over = exact;
    over.entries
        .push(entry("id://acct/overflow", "spam", 99_999, None, false));
    assert_eq!(
        over.validate(),
        Err(MuteListError::Malformed("too many entries"))
    );
}
