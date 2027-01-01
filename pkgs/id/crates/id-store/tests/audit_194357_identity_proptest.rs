//! Property-based tests for `id_store::identity` (audit batch 194357).
//!
//! Covers `is_identity_kind`, `IdentityEvent::from_event`, `resolve_subject`
//! Option A (first identity event) vs Option B (earliest event) and order
//! invariance across distinct sequence numbers, `pseudonym` determinism and
//! formatting, `display_identity` fallback, and `age_lower_bound_ms` arithmetic.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::waiting::AuthorKey;
use id_store::chain::{ChainExt, Event, sign};
use id_store::identity::{
    IDENTITY_KIND, IdentityEvent, SubjectSource, age_lower_bound_ms, display_identity,
    is_identity_kind, pseudonym, resolve_subject,
};
use p2panda_core::{Hash, SigningKey};
use proptest::prelude::*;

fn make_ext(kind: &str) -> ChainExt {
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
    sign(key, seq, backlink, None, make_ext(kind)).expect("sign chain event")
}

proptest! {
    #[test]
    fn pseudonym_has_fixed_user_hex_format(author in prop::array::uniform32(any::<u8>())) {
        let name = pseudonym(&author);
        prop_assert_eq!(name.len(), 15);
        prop_assert!(name.starts_with("user-"));
        let expected_hex = hex::encode(&author[..5]);
        prop_assert_eq!(&name[5..], expected_hex.as_str());
    }

    #[test]
    fn display_identity_prefers_nonempty_name_else_pseudonym(
        author in prop::array::uniform32(any::<u8>()),
        name in "[a-zA-Z0-9_-]{1,32}",
    ) {
        prop_assert_eq!(display_identity(&author, Some(&name)), name);
        prop_assert_eq!(display_identity(&author, Some("")), pseudonym(&author));
        prop_assert_eq!(display_identity(&author, None), pseudonym(&author));
    }

    #[test]
    fn age_lower_bound_ms_matches_checked_sub(
        first_seen in proptest::option::of(any::<u64>()),
        now in any::<u64>(),
    ) {
        let expected = first_seen.and_then(|seen| now.checked_sub(seen));
        prop_assert_eq!(age_lower_bound_ms(first_seen, now), expected);
    }

    #[test]
    fn is_identity_kind_matches_exact_constant(other in "[a-z0-9._-]{0,24}") {
        prop_assert!(is_identity_kind(IDENTITY_KIND));
        prop_assert_eq!(is_identity_kind(&other), other == IDENTITY_KIND);
    }

    #[test]
    fn resolve_subject_option_a_and_b_are_order_invariant(
        key_a_bytes in prop::array::uniform32(any::<u8>()),
        key_b_bytes in prop::array::uniform32(any::<u8>()),
        has_identity in any::<bool>(),
        identity_pos in 0usize..5,
        extra_count in 1usize..5,
    ) {
        prop_assume!(key_a_bytes != key_b_bytes);
        let key_a = SigningKey::from_bytes(&key_a_bytes);
        let key_b = SigningKey::from_bytes(&key_b_bytes);
        let author_a: AuthorKey = *key_a.verifying_key().as_bytes();

        let total = extra_count + usize::from(has_identity);
        let id_idx = identity_pos % total;

        let mut events = Vec::new();
        let mut prev_a: Option<Hash> = None;
        let mut expected_earliest: Option<Hash> = None;
        let mut expected_identity: Option<Hash> = None;

        for i in 0..total {
            let kind = if has_identity && i == id_idx {
                IDENTITY_KIND
            } else {
                "message"
            };
            let ev = make_event(&key_a, u32::try_from(i).expect("u32"), prev_a, kind);
            if i == 0 {
                expected_earliest = Some(ev.id);
            }
            if kind == IDENTITY_KIND && expected_identity.is_none() {
                expected_identity = Some(ev.id);
                let extracted = IdentityEvent::from_event(&ev).expect("extract identity");
                prop_assert_eq!(extracted.id, ev.id);
                prop_assert_eq!(extracted.author, author_a);
            } else if kind != IDENTITY_KIND {
                prop_assert!(IdentityEvent::from_event(&ev).is_none());
            }
            prev_a = Some(ev.id);
            events.push(ev);
        }

        // Interleave an unrelated author's identity event (must be ignored for author_a).
        events.push(make_event(&key_b, 0, None, IDENTITY_KIND));

        let fwd = resolve_subject(events.iter(), &author_a).expect("subject must resolve");
        let rev = resolve_subject(events.iter().rev(), &author_a).expect("rev subject");
        prop_assert_eq!(fwd, rev);

        if let Some(id_hash) = expected_identity {
            prop_assert_eq!(fwd.subject, id_hash);
            prop_assert_eq!(fwd.source, SubjectSource::IdentityEvent);
        } else {
            prop_assert_eq!(fwd.subject, expected_earliest.expect("earliest"));
            prop_assert_eq!(fwd.source, SubjectSource::EarliestEvent);
        }
    }

    #[test]
    fn resolve_subject_returns_none_when_author_absent(
        key_a_bytes in prop::array::uniform32(any::<u8>()),
        missing_author in prop::array::uniform32(any::<u8>()),
    ) {
        let key_a = SigningKey::from_bytes(&key_a_bytes);
        let author_a: AuthorKey = *key_a.verifying_key().as_bytes();
        prop_assume!(author_a != missing_author);

        let ev = make_event(&key_a, 0, None, IDENTITY_KIND);
        prop_assert_eq!(resolve_subject([&ev], &missing_author), None);
    }
}
