//! Pass-4 property-based audit tests for `id_store::identity`.
//!
//! Refs #160.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::chain::{ChainExt, sign};
use id_store::identity::{
    IDENTITY_KIND, IdentityEvent, SubjectSource, age_lower_bound_ms, display_identity,
    is_identity_kind, pseudonym, resolve_subject,
};
use p2panda_core::SigningKey;
use proptest::prelude::*;

fn empty_ext(kind: &str) -> ChainExt {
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

#[test]
fn identity_kind_predicate_is_exact() {
    assert!(is_identity_kind(IDENTITY_KIND));
    assert!(!is_identity_kind(""));
    assert!(!is_identity_kind("identity.v2"));
    assert!(!is_identity_kind("IDENTITY"));
}

proptest! {
    #[test]
    fn pseudonym_and_display_identity_format_invariants(
        author in any::<[u8; 32]>(),
        non_empty_name in "[a-zA-Z0-9 _-]{1,32}",
    ) {
        let p = pseudonym(&author);
        prop_assert_eq!(p.len(), 15);
        prop_assert!(p.starts_with("user-"));
        prop_assert!(p[5..].chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));

        // Empty or None name falls back to pseudonym; non-empty name wins verbatim.
        prop_assert_eq!(display_identity(&author, None), p.clone());
        prop_assert_eq!(display_identity(&author, Some("")), p);
        prop_assert_eq!(display_identity(&author, Some(&non_empty_name)), non_empty_name);
    }

    #[test]
    fn age_lower_bound_ms_matches_checked_sub(
        first_seen in prop::option::of(any::<u64>()),
        now_ms in any::<u64>(),
    ) {
        let expected = first_seen.and_then(|s| now_ms.checked_sub(s));
        prop_assert_eq!(age_lower_bound_ms(first_seen, now_ms), expected);
    }

    #[test]
    fn resolve_subject_prefers_first_identity_event_else_earliest_and_is_order_invariant(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        has_identity in any::<bool>(),
        seqs in proptest::collection::btree_set(0u32..100u32, 2..=6),
    ) {
        prop_assume!(seed_a != seed_b);
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let author_a = *key_a.verifying_key().as_bytes();

        let seq_vec: Vec<u32> = seqs.into_iter().collect();
        let mut events = Vec::new();
        // Add an unrelated author's identity event at seq 0 to verify author isolation.
        events.push(sign(&key_b, 0, None, None, empty_ext(IDENTITY_KIND)).unwrap());

        let mut prev_id = events[0].id;
        for (idx, &seq) in seq_vec.iter().enumerate() {
            let kind = if has_identity && idx >= 1 {
                IDENTITY_KIND
            } else {
                "note.put"
            };
            // Production `sign` requires a backlink for every seq > 0
            // (chain.rs: MissingBacklink); chain to the previous event.
            let backlink = (seq > 0).then_some(prev_id);
            let ev = sign(&key_a, seq, backlink, None, empty_ext(kind)).unwrap();
            prev_id = ev.id;
            if kind == IDENTITY_KIND {
                let extracted = IdentityEvent::from_event(&ev).unwrap();
                prop_assert_eq!(extracted.id, ev.id);
                prop_assert_eq!(extracted.author, author_a);
            } else {
                prop_assert!(IdentityEvent::from_event(&ev).is_none());
            }
            events.push(ev);
        }

        let fwd = resolve_subject(events.iter(), &author_a).unwrap();
        let rev = resolve_subject(events.iter().rev(), &author_a).unwrap();
        prop_assert_eq!(fwd, rev);

        if has_identity {
            prop_assert_eq!(fwd.source, SubjectSource::IdentityEvent);
            // First identity event is at index 2 in `events` (index 1 of seq_vec).
            prop_assert_eq!(fwd.subject, events[2].id);
        } else {
            prop_assert_eq!(fwd.source, SubjectSource::EarliestEvent);
            // Earliest event by author_a is at index 1 in `events` (index 0 of seq_vec).
            prop_assert_eq!(fwd.subject, events[1].id);
        }

        // Empty slice returns None.
        let empty_events: Vec<id_store::chain::Event> = Vec::new();
        prop_assert!(resolve_subject(empty_events.iter(), &author_a).is_none());
    }
}
