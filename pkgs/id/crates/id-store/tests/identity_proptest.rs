//! Property-based tests for `id_store::identity`.
//!
//! Validates `resolve_subject` permutation invariance and Option A / Option B
//! precedence across multi-author logs, `IdentityEvent::from_event` filtering,
//! `pseudonym` / `display_identity` formatting invariants, and
//! `age_lower_bound_ms` monotonicity and clock-regression handling.
//!
//! Refs #160, #4405, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_store::chain::{ChainExt, Event, sign};
use id_store::identity::{
    IDENTITY_KIND, IdentityEvent, SubjectSource, age_lower_bound_ms, display_identity,
    is_identity_kind, pseudonym, resolve_subject,
};
use p2panda_core::SigningKey;
use proptest::prelude::*;

fn blank_ext(kind: &str) -> ChainExt {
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

fn build_chain(key: &SigningKey, kinds: &[&str]) -> Vec<Event> {
    let mut out = Vec::with_capacity(kinds.len());
    let mut prev = None;
    for (idx, kind) in kinds.iter().enumerate() {
        let seq = u32::try_from(idx).unwrap();
        let ev = sign(key, seq, prev, None, blank_ext(kind)).unwrap();
        prev = Some(ev.id);
        out.push(ev);
    }
    out
}

proptest! {
    #[test]
    fn pseudonym_and_display_identity_invariants(
        author in prop::array::uniform32(any::<u8>()),
        name in prop::option::of(".*"),
    ) {
        let p = pseudonym(&author);
        prop_assert!(p.starts_with("user-"));
        prop_assert_eq!(p.len(), 15);
        prop_assert!(p[5..].chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')));
        // Deterministic and matches first 5 bytes in lowercase hex.
        let expected_hex = format!(
            "user-{:02x}{:02x}{:02x}{:02x}{:02x}",
            author[0], author[1], author[2], author[3], author[4]
        );
        prop_assert_eq!(&p, &expected_hex);

        let disp = display_identity(&author, name.as_deref());
        match name.as_deref() {
            Some(n) if !n.is_empty() => prop_assert_eq!(disp, n),
            _ => prop_assert_eq!(disp, p),
        }
    }

    #[test]
    fn age_lower_bound_ms_matches_checked_sub(
        first_seen in prop::option::of(any::<u64>()),
        now_ms in any::<u64>(),
    ) {
        let got = age_lower_bound_ms(first_seen, now_ms);
        let want = first_seen.and_then(|s| now_ms.checked_sub(s));
        prop_assert_eq!(got, want);
    }

    #[test]
    fn resolve_subject_is_permutation_invariant_and_honors_option_a_then_b(
        key_bytes in prop::array::uniform32(any::<u8>()),
        author_is_identity in prop::collection::vec(any::<bool>(), 0..=8),
        foreign_count in 0usize..=4usize,
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let mut foreign_bytes = key_bytes;
        foreign_bytes[0] ^= 0xFF;
        let foreign_key = SigningKey::from_bytes(&foreign_bytes);

        let kinds: Vec<&str> = author_is_identity
            .iter()
            .map(|&is_id| if is_id { IDENTITY_KIND } else { "message" })
            .collect();
        let author_events = build_chain(&key, &kinds);
        let foreign_kinds = vec![IDENTITY_KIND; foreign_count];
        let foreign_events = build_chain(&foreign_key, &foreign_kinds);

        // IdentityEvent::from_event matches is_identity_kind exactly.
        for ev in &author_events {
            let extracted = IdentityEvent::from_event(ev);
            prop_assert_eq!(
                extracted.is_some(),
                is_identity_kind(&ev.header.extensions.kind)
            );
        }

        let mut combined: Vec<Event> = author_events.clone();
        combined.extend(foreign_events);
        let mut reversed = combined.clone();
        reversed.reverse();

        let author = *key.verifying_key().as_bytes();
        let res_fwd = resolve_subject(&combined, &author);
        let res_rev = resolve_subject(&reversed, &author);
        prop_assert_eq!(res_fwd, res_rev);

        if author_events.is_empty() {
            prop_assert!(res_fwd.is_none());
        } else {
            let resolved = res_fwd.unwrap();
            if let Some(first_id) = author_events
                .iter()
                .find(|e| is_identity_kind(&e.header.extensions.kind))
            {
                prop_assert_eq!(resolved.source, SubjectSource::IdentityEvent);
                prop_assert_eq!(resolved.subject, first_id.id);
            } else {
                prop_assert_eq!(resolved.source, SubjectSource::EarliestEvent);
                prop_assert_eq!(resolved.subject, author_events[0].id);
            }
        }
    }
}
