//! Offline-replay verification tests for `id_core::rejection::Reason`.
//!
//! Covers canonical wire-label stability, equality/hash deduplication,
//! immutability across repeated replay passes, `Debug` formatting, and
//! conservative refusal-reason mapping without panicking paths.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use id_core::rejection::Reason;

const ALL_REASONS: [Reason; 3] = [Reason::Voided, Reason::Waiting, Reason::Frozen];

fn reason_wire_label(reason: Reason) -> &'static str {
    match reason {
        Reason::Voided => "voided",
        Reason::Waiting => "waiting",
        Reason::Frozen => "frozen",
    }
}

fn parse_reason_strict(label: &str) -> Option<Reason> {
    match label {
        "voided" => Some(Reason::Voided),
        "waiting" => Some(Reason::Waiting),
        "frozen" => Some(Reason::Frozen),
        _ => None,
    }
}

#[test]
fn test_display_matches_canonical_lowercase_wire_labels() {
    for reason in ALL_REASONS {
        assert_eq!(reason.to_string(), reason_wire_label(reason));
    }
}

#[test]
fn test_wire_labels_are_strictly_distinct_and_round_trip() {
    let mut seen_labels = HashSet::new();
    for reason in ALL_REASONS {
        let label = reason.to_string();
        assert!(seen_labels.insert(label.clone()), "duplicate wire label");
        assert_eq!(parse_reason_strict(&label), Some(reason));
    }
    assert_eq!(seen_labels.len(), ALL_REASONS.len());
}

#[test]
fn test_strict_parser_rejects_case_whitespace_and_unknown_variants() {
    let rejected_inputs = [
        "",
        " ",
        "Voided",
        "WAITING",
        "Frozen",
        " voided",
        "waiting ",
        "frozen\n",
        "rejected",
        "dropped",
        "voided\0",
        "unknown",
    ];
    for raw in rejected_inputs {
        assert_eq!(parse_reason_strict(raw), None);
    }
}

#[test]
fn test_hash_set_deduplicates_replayed_refusal_reasons() {
    let mut set = HashSet::new();
    let replay_batch = [
        Reason::Waiting,
        Reason::Voided,
        Reason::Waiting,
        Reason::Frozen,
        Reason::Voided,
        Reason::Frozen,
    ];
    for reason in replay_batch {
        let _inserted = set.insert(reason);
    }
    assert_eq!(set.len(), 3);
    for reason in ALL_REASONS {
        assert!(set.contains(&reason));
    }
}

#[test]
fn test_reason_counts_remain_deterministic_across_replay_passes() {
    let events = [
        ("ev-1", Reason::Waiting),
        ("ev-2", Reason::Voided),
        ("ev-3", Reason::Waiting),
        ("ev-4", Reason::Frozen),
        ("ev-2", Reason::Voided),
        ("ev-1", Reason::Waiting),
    ];

    let mut pass_one: HashMap<Reason, usize> = HashMap::new();
    for (_, reason) in events {
        *pass_one.entry(reason).or_insert(0) += 1;
    }

    let mut pass_two: HashMap<Reason, usize> = HashMap::new();
    for (_, reason) in events.into_iter().rev() {
        *pass_two.entry(reason).or_insert(0) += 1;
    }

    assert_eq!(pass_one, pass_two);
    assert_eq!(pass_one.get(&Reason::Voided).copied(), Some(2));
    assert_eq!(pass_one.get(&Reason::Waiting).copied(), Some(3));
    assert_eq!(pass_one.get(&Reason::Frozen).copied(), Some(1));
}

#[test]
fn test_copy_and_clone_preserve_identity_and_debug_format() {
    for reason in ALL_REASONS {
        let copied = reason;
        let cloned = reason.clone();
        assert_eq!(copied, reason);
        assert_eq!(cloned, reason);

        let mut dbg_a = String::new();
        let mut dbg_b = String::new();
        assert!(write!(&mut dbg_a, "{reason:?}").is_ok());
        assert!(write!(&mut dbg_b, "{copied:?}").is_ok());
        assert_eq!(dbg_a, dbg_b);
        assert!(!dbg_a.is_empty());
    }
}

#[test]
fn test_display_and_debug_have_no_control_characters() {
    for reason in ALL_REASONS {
        let display = reason.to_string();
        assert!(!display.is_empty());
        assert!(display.bytes().all(|b| b.is_ascii_lowercase()));

        let mut debug = String::new();
        assert!(write!(&mut debug, "{reason:?}").is_ok());
        assert!(debug.chars().all(|c| !c.is_control()));
    }
}
