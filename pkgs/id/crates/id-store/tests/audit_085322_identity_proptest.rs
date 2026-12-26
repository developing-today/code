//! Property-based tests for `id_store::identity` (audit run 2026-12-25T08:53:22Z).
//!
//! Covers `IDENTITY_KIND` / `is_identity_kind`, `IdentityEvent::from_event`,
//! `resolve_subject` (Option A vs Option B fallback, author isolation, permutation
//! invariance), `pseudonym`, `display_identity`, and `age_lower_bound_ms`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::waiting::AuthorKey;
use id_store::chain::{ChainExt, Event, sign};
use id_store::identity::{
    IDENTITY_KIND, IdentityEvent, SubjectSource, age_lower_bound_ms, display_identity,
    is_identity_kind, pseudonym, resolve_subject,
};
use p2panda_core::{Hash, SigningKey};
use proptest::prelude::*;

fn ext(kind: &str) -> ChainExt {
    ChainExt {
        kind: kind.to_owned(),
        group: None,
        after: Vec::new(),
        tag: None,
        document: None,
        removes: None,
        note: None,
        link: None,
        checkpoint: None,
        rotation: None,
        chat: None,
        anchor: None,
        thread: None,
    }
}

fn make_event(key: &SigningKey, seq: u32, backlink: Option<Hash>, kind: &str) -> Event {
    sign(key, seq, backlink, None, ext(kind)).expect("sign test event")
}

#[test]
fn identity_kind_constant_matches_predicate() {
    assert_eq!(IDENTITY_KIND, "identity");
    assert!(is_identity_kind(IDENTITY_KIND));
    assert!(!is_identity_kind("message"));
    assert!(!is_identity_kind(""));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_pseudonym_and_display_identity_format_invariants(
        author in any::<AuthorKey>(),
        name in proptest::option::of("[a-zA-Z0-9 _-]{0,32}"),
    ) {
        let p = pseudonym(&author);
        prop_assert_eq!(p.len(), 15);
        prop_assert!(p.starts_with("user-"));
        prop_assert!(p[5..].bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(pseudonym(&author), p.clone());

        let shown = display_identity(&author, name.as_deref());
        match name.as_deref() {
            Some(n) if !n.is_empty() => prop_assert_eq!(shown, n),
            _ => prop_assert_eq!(shown, p),
        }
    }

    #[test]
    fn prop_age_lower_bound_ms_checked_subtraction_invariants(
        first_seen in proptest::option::of(any::<u64>()),
        now_ms in any::<u64>(),
    ) {
        let res = age_lower_bound_ms(first_seen, now_ms);
        match first_seen {
            None => prop_assert_eq!(res, None),
            Some(seen) if seen > now_ms => prop_assert_eq!(res, None),
            Some(seen) => prop_assert_eq!(res, Some(now_ms - seen)),
        }
    }

    #[test]
    fn prop_resolve_subject_option_a_vs_b_and_permutation_invariance(
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        kinds in proptest::collection::vec(
            prop_oneof![Just(IDENTITY_KIND), Just("message"), Just("tag")],
            1..=8,
        ),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let other = SigningKey::from_bytes(&other_seed);
        let author: AuthorKey = *key.verifying_key().as_bytes();
        let other_author: AuthorKey = *other.verifying_key().as_bytes();
        prop_assume!(author != other_author);

        let mut events = Vec::new();
        let mut backlink = None;
        let mut first_id_ev: Option<Hash> = None;
        let mut earliest_ev: Option<Hash> = None;

        for (idx, kind) in kinds.iter().enumerate() {
            let seq = u32::try_from(idx).expect("idx fits u32");
            let ev = make_event(&key, seq, backlink, kind);
            if earliest_ev.is_none() {
                earliest_ev = Some(ev.id);
            }
            if is_identity_kind(kind) {
                let extracted = IdentityEvent::from_event(&ev).expect("identity event extracts");
                prop_assert_eq!(extracted.id, ev.id);
                prop_assert_eq!(extracted.author, author);
                if first_id_ev.is_none() {
                    first_id_ev = Some(ev.id);
                }
            } else {
                prop_assert_eq!(IdentityEvent::from_event(&ev), None);
            }
            backlink = Some(ev.id);
            events.push(ev);
        }

        // Mix in a foreign author's identity event at seq 0; it must never leak into `author`.
        events.push(make_event(&other, 0, None, IDENTITY_KIND));

        let forward = resolve_subject(events.iter(), &author).expect("non-empty author log resolves");
        let mut reversed = events.clone();
        reversed.reverse();
        let backward = resolve_subject(reversed.iter(), &author).expect("reversed log resolves");

        prop_assert_eq!(forward, backward);
        if let Some(id_hash) = first_id_ev {
            prop_assert_eq!(forward.subject, id_hash);
            prop_assert_eq!(forward.source, SubjectSource::IdentityEvent);
        } else {
            prop_assert_eq!(forward.subject, earliest_ev.expect("earliest exists"));
            prop_assert_eq!(forward.source, SubjectSource::EarliestEvent);
        }
    }
}
