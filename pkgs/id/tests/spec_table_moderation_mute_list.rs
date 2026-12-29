//! Spec-derived table-driven integration tests for `id_core::graph::moderation_mute_list`.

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
fn mute_list_validation_bounds_table() {
    let valid = MuteList {
        owner: "id://user/alice".to_owned(),
        entries: vec![entry("id://user/spammer", "spam", 100, Some(200), false)],
    };
    assert_eq!(valid.validate(), Ok(()));

    let bad_lists = vec![
        MuteList {
            owner: String::new(),
            entries: Vec::new(),
        },
        MuteList {
            owner: "id://user/alice".to_owned(),
            entries: vec![entry("", "spam", 100, None, false)],
        },
        MuteList {
            owner: "id://user/alice".to_owned(),
            entries: vec![entry(
                &"x".repeat(MAX_MUTE_TARGET_BYTES + 1),
                "spam",
                100,
                None,
                false,
            )],
        },
        MuteList {
            owner: "id://user/alice".to_owned(),
            entries: vec![entry("id://u/1", "", 100, None, false)],
        },
        MuteList {
            owner: "id://user/alice".to_owned(),
            entries: vec![entry(
                "id://u/1",
                &"r".repeat(MAX_MUTE_REASON_BYTES + 1),
                100,
                None,
                false,
            )],
        },
        MuteList {
            owner: "id://user/alice".to_owned(),
            entries: vec![entry("id://u/1", "spam", 100, Some(100), false)],
        },
        MuteList {
            owner: "id://user/alice".to_owned(),
            entries: (0..=MAX_MUTE_ENTRIES)
                .map(|i| entry(&format!("id://u/{i}"), "spam", 100, None, false))
                .collect(),
        },
    ];

    for list in bad_lists {
        assert!(matches!(list.validate(), Err(MuteListError::Malformed(_))));
    }
}

#[test]
fn mute_list_resolve_expiry_and_retraction_precedence_table() {
    let target = "id://user/noisy";
    let list = MuteList {
        owner: "id://user/mod".to_owned(),
        entries: vec![
            entry(target, "spam", 100, Some(150), false),
            entry(target, "spam", 200, None, false),
            entry(target, "spam", 200, None, true), // retraction wins same-cts tie
            entry(target, "abuse", 300, Some(400), false),
        ],
    };
    list.validate().unwrap();

    // At now=350, the cts=300 mute is live and wins.
    let at_350 = list.resolve(target, 350).unwrap();
    assert_eq!(at_350.cts, 300);
    assert_eq!(at_350.reason, "abuse");
    assert!(list.is_muted(target, 350));

    // At now=400, cts=300 mute has expired (exp <= now), falling back to cts=200 retraction -> not muted.
    assert!(list.resolve(target, 400).is_none());
    assert!(!list.is_muted(target, 400));

    // Unlisted target is never muted.
    assert!(!list.is_muted("id://user/other", 350));
}

#[test]
fn mute_list_merge_owner_check_and_commutativity() {
    let a = MuteList {
        owner: "id://user/mod".to_owned(),
        entries: vec![
            entry("id://u/2", "spam", 200, None, false),
            entry("id://u/1", "spam", 100, None, false),
        ],
    };
    let b = MuteList {
        owner: "id://user/mod".to_owned(),
        entries: vec![
            entry("id://u/1", "spam", 100, None, false), // duplicate
            entry("id://u/1", "spam", 100, None, true),  // retraction at same cts
        ],
    };
    let other_owner = MuteList {
        owner: "id://user/someone-else".to_owned(),
        entries: Vec::new(),
    };

    assert_eq!(a.merge(&other_owner), Err(MuteListError::OwnerMismatch));

    let ab = a.merge(&b).unwrap();
    let ba = b.merge(&a).unwrap();
    assert_eq!(ab, ba);
    assert_eq!(ab.entries.len(), 3);
    assert!(!ab.is_muted("id://u/1", 150));
    assert!(ab.is_muted("id://u/2", 150));
}
