//! Property-based tests for `id_store::identity` (run `013254`, Refs #160).
//!
//! Covers `IdentityEvent::from_event`, `resolve_subject` (Option A identity event
//! precedence, Option B earliest event fallback, cross-author filtering, and
//! arrival-order invariance), `pseudonym` determinism/formatting, `display_identity`,
//! and `age_lower_bound_ms` boundary arithmetic.

use id_core::waiting::AuthorKey;
use id_store::chain::{ChainExt, Event, sign};
use id_store::identity::{
    IDENTITY_KIND, IdentityEvent, SubjectSource, age_lower_bound_ms, display_identity,
    is_identity_kind, pseudonym, resolve_subject,
};
use p2panda_core::{Hash, SigningKey};
use proptest::prelude::*;

fn plain_ext(kind: &str) -> ChainExt {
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

fn build_chain(key: &SigningKey, kinds: &[&str]) -> Result<Vec<Event>, String> {
    let mut events = Vec::with_capacity(kinds.len());
    let mut prev: Option<Hash> = None;
    for (seq, kind) in kinds.iter().enumerate() {
        let event = sign(key, seq as u64, prev, None, plain_ext(kind))
            .map_err(|err| err.to_string())?;
        prev = Some(event.id);
        events.push(event);
    }
    Ok(events)
}

proptest! {
    #[test]
    fn identity_event_from_event_matches_identity_kind_only(
        key_bytes in any::<[u8; 32]>(),
        other_kind in "[a-z]{1,6}\\.[a-z]{1,8}",
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let author: AuthorKey = *key.verifying_key().as_bytes();

        let Ok(id_ev) = sign(&key, 0, None, None, plain_ext(IDENTITY_KIND)) else {
            return Err(TestCaseError::fail("expected sign for IDENTITY_KIND to succeed"));
        };
        prop_assert!(is_identity_kind(IDENTITY_KIND));
        prop_assert_eq!(
            IdentityEvent::from_event(&id_ev),
            Some(IdentityEvent { id: id_ev.id, author })
        );

        prop_assert!(!is_identity_kind(&other_kind));
        let Ok(other_ev) = sign(&key, 0, None, None, plain_ext(&other_kind)) else {
            return Err(TestCaseError::fail("expected sign for non-identity kind to succeed"));
        };
        prop_assert_eq!(IdentityEvent::from_event(&other_ev), None);
    }

    #[test]
    fn resolve_subject_option_a_option_b_and_order_invariance(
        alice_seed in any::<[u8; 32]>(),
        bob_seed in any::<[u8; 32]>(),
        is_id_flags in prop::collection::vec(any::<bool>(), 1..8),
        rotate_by in 0usize..16usize,
    ) {
        prop_assume!(alice_seed != bob_seed);
        let alice_key = SigningKey::from_bytes(&alice_seed);
        let bob_key = SigningKey::from_bytes(&bob_seed);
        let alice_author: AuthorKey = *alice_key.verifying_key().as_bytes();

        let kinds: Vec<&str> = is_id_flags
            .iter()
            .map(|flag| if *flag { IDENTITY_KIND } else { "custom.ping" })
            .collect();
        let Ok(alice_events) = build_chain(&alice_key, &kinds) else {
            return Err(TestCaseError::fail("failed to build alice chain"));
        };
        let Ok(bob_events) = build_chain(&bob_key, &[IDENTITY_KIND, "custom.ping"]) else {
            return Err(TestCaseError::fail("failed to build bob chain"));
        };

        // Combined log with both authors.
        let mut combined = Vec::with_capacity(alice_events.len() + bob_events.len());
        combined.extend(bob_events.iter().cloned());
        combined.extend(alice_events.iter().cloned());

        let expected = match is_id_flags.iter().position(|flag| *flag) {
            Some(idx) => Some((alice_events[idx].id, SubjectSource::IdentityEvent)),
            None => Some((alice_events[0].id, SubjectSource::EarliestEvent)),
        };

        let resolved = resolve_subject(combined.iter(), &alice_author);
        prop_assert_eq!(
            resolved.map(|u| (u.subject, u.source)),
            expected
        );

        // Reversed arrival order yields identical UserSubject.
        let mut reversed = combined.clone();
        reversed.reverse();
        prop_assert_eq!(resolve_subject(reversed.iter(), &alice_author), resolved);

        // Rotated arrival order yields identical UserSubject.
        let mut rotated = combined;
        let len = rotated.len();
        rotated.rotate_left(rotate_by % len);
        prop_assert_eq!(resolve_subject(rotated.iter(), &alice_author), resolved);

        // Log containing only bob's events returns None for alice.
        prop_assert_eq!(resolve_subject(bob_events.iter(), &alice_author), None);
    }

    #[test]
    fn pseudonym_format_determinism_and_prefix_injectivity(
        a in any::<AuthorKey>(),
        b in any::<AuthorKey>(),
    ) {
        let pa = pseudonym(&a);
        let pb = pseudonym(&b);
        prop_assert_eq!(pa.len(), 15);
        prop_assert!(pa.starts_with("user-"));
        prop_assert!(pa[5..].chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        prop_assert_eq!(pa == pb, a[..5] == b[..5]);
    }

    #[test]
    fn display_identity_prefers_non_empty_name_else_pseudonym(
        author in any::<AuthorKey>(),
        name in "[a-zA-Z0-9_-]{1,24}",
    ) {
        let fallback = pseudonym(&author);
        prop_assert_eq!(display_identity(&author, None), fallback.clone());
        prop_assert_eq!(display_identity(&author, Some("")), fallback);
        prop_assert_eq!(display_identity(&author, Some(&name)), name);
    }

    #[test]
    fn age_lower_bound_ms_handles_none_past_and_future_evidence(
        seen in any::<u64>(),
        now in any::<u64>(),
    ) {
        prop_assert_eq!(age_lower_bound_ms(None, now), None);
        if seen <= now {
            prop_assert_eq!(age_lower_bound_ms(Some(seen), now), Some(now - seen));
        } else {
            prop_assert_eq!(age_lower_bound_ms(Some(seen), now), None);
        }
    }
}
