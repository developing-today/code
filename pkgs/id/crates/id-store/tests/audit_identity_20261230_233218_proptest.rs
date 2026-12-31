//! Property-based audit tests for [`id_store::identity`] (`Refs #160`, `Refs #4405`).
//!
//! Strictly additive integration tests covering `IDENTITY_KIND` matching,
//! `IdentityEvent::from_event` extraction, `resolve_subject` Option A / Option B
//! permutation invariance and foreign-author isolation, `pseudonym` formatting
//! and 5-byte prefix invariants, `display_identity` fallback, and
//! `age_lower_bound_ms` overflow-free bounds.

use id_store::chain::{ChainExt, Event, sign};
use id_store::identity::{
    IDENTITY_KIND, IdentityEvent, SubjectSource, UserSubject, age_lower_bound_ms, display_identity,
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

fn build_chain(key: &SigningKey, kinds: &[&str]) -> Result<Vec<Event>, TestCaseError> {
    let mut events = Vec::with_capacity(kinds.len());
    let mut backlink: Option<Hash> = None;
    for (idx, kind) in kinds.iter().enumerate() {
        let Ok(seq) = u32::try_from(idx) else {
            return Err(TestCaseError::fail("chain length exceeds u32"));
        };
        let Ok(ev) = sign(key, seq, backlink, None, make_ext(kind)) else {
            return Err(TestCaseError::fail("failed to sign test chain event"));
        };
        backlink = Some(ev.id);
        events.push(ev);
    }
    Ok(events)
}

#[test]
fn identity_kind_constant_and_boundary_ages() {
    assert_eq!(IDENTITY_KIND, "identity");
    assert!(is_identity_kind(IDENTITY_KIND));
    assert!(!is_identity_kind("Identity"));
    assert!(!is_identity_kind("IDENTITY"));
    assert!(!is_identity_kind("identity "));
    assert!(!is_identity_kind(""));

    assert_eq!(age_lower_bound_ms(Some(0), u64::MAX), Some(u64::MAX));
    assert_eq!(age_lower_bound_ms(Some(u64::MAX), u64::MAX), Some(0));
    assert_eq!(age_lower_bound_ms(Some(u64::MAX), 0), None);
    assert_eq!(age_lower_bound_ms(None, 0), None);
}

proptest! {
    #[test]
    fn is_identity_kind_matches_only_exact_token(s in ".*") {
        prop_assert_eq!(is_identity_kind(&s), s == IDENTITY_KIND);
    }

    #[test]
    fn identity_event_extracts_iff_kind_is_identity(
        key_bytes in any::<[u8; 32]>(),
        kind in prop_oneof![
            Just(String::from("identity")),
            "[a-z]{1,12}",
        ],
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let author = *key.verifying_key().as_bytes();
        let Ok(ev) = sign(&key, 0, None, None, make_ext(&kind)) else {
            return Err(TestCaseError::fail("failed to sign event"));
        };

        let extracted = IdentityEvent::from_event(&ev);
        if kind == IDENTITY_KIND {
            prop_assert_eq!(
                extracted,
                Some(IdentityEvent {
                    id: ev.id,
                    author,
                })
            );
        } else {
            prop_assert_eq!(extracted, None);
        }
    }

    #[test]
    fn resolve_subject_option_a_prefers_first_identity_across_orders(
        target_bytes in any::<[u8; 32]>(),
        foreign_bytes in any::<[u8; 32]>(),
        is_id_flags in prop::collection::vec(any::<bool>(), 1..=8),
        foreign_len in 0usize..=4,
        rotate_by in 0usize..=12,
    ) {
        prop_assume!(target_bytes != foreign_bytes);
        prop_assume!(is_id_flags.iter().any(|&flag| flag));

        let target_key = SigningKey::from_bytes(&target_bytes);
        let foreign_key = SigningKey::from_bytes(&foreign_bytes);
        let target_author = *target_key.verifying_key().as_bytes();

        let target_kinds: Vec<&str> = is_id_flags
            .iter()
            .map(|&flag| if flag { IDENTITY_KIND } else { "message" })
            .collect();
        let foreign_kinds = vec![IDENTITY_KIND; foreign_len];

        let target_chain = build_chain(&target_key, &target_kinds)?;
        let foreign_chain = build_chain(&foreign_key, &foreign_kinds)?;

        let Some(first_id_idx) = is_id_flags.iter().position(|&flag| flag) else {
            return Err(TestCaseError::fail("expected at least one identity event"));
        };
        let Some(expected_event) = target_chain.get(first_id_idx) else {
            return Err(TestCaseError::fail("identity index out of bounds"));
        };
        let expected = Some(UserSubject {
            subject: expected_event.id,
            source: SubjectSource::IdentityEvent,
        });

        let mut combined = target_chain;
        combined.extend(foreign_chain);

        prop_assert_eq!(resolve_subject(&combined, &target_author), expected);

        let mut reversed = combined.clone();
        reversed.reverse();
        prop_assert_eq!(resolve_subject(&reversed, &target_author), expected);

        if !combined.is_empty() {
            let rot = rotate_by % combined.len();
            combined.rotate_left(rot);
            prop_assert_eq!(resolve_subject(&combined, &target_author), expected);
        }
    }

    #[test]
    fn resolve_subject_option_b_falls_back_to_earliest_event_across_orders(
        target_bytes in any::<[u8; 32]>(),
        foreign_bytes in any::<[u8; 32]>(),
        target_len in 1usize..=8,
        foreign_len in 0usize..=4,
        rotate_by in 0usize..=12,
    ) {
        prop_assume!(target_bytes != foreign_bytes);

        let target_key = SigningKey::from_bytes(&target_bytes);
        let foreign_key = SigningKey::from_bytes(&foreign_bytes);
        let target_author = *target_key.verifying_key().as_bytes();

        let target_kinds = vec!["message"; target_len];
        let foreign_kinds = vec![IDENTITY_KIND; foreign_len];

        let target_chain = build_chain(&target_key, &target_kinds)?;
        let foreign_chain = build_chain(&foreign_key, &foreign_kinds)?;

        let Some(first_event) = target_chain.first() else {
            return Err(TestCaseError::fail("expected non-empty target chain"));
        };
        let expected = Some(UserSubject {
            subject: first_event.id,
            source: SubjectSource::EarliestEvent,
        });

        let mut combined = target_chain;
        combined.extend(foreign_chain);

        prop_assert_eq!(resolve_subject(&combined, &target_author), expected);

        let mut reversed = combined.clone();
        reversed.reverse();
        prop_assert_eq!(resolve_subject(&reversed, &target_author), expected);

        if !combined.is_empty() {
            let rot = rotate_by % combined.len();
            combined.rotate_left(rot);
            prop_assert_eq!(resolve_subject(&combined, &target_author), expected);
        }
    }

    #[test]
    fn resolve_subject_is_none_when_only_foreign_events_exist(
        target_bytes in any::<[u8; 32]>(),
        foreign_bytes in any::<[u8; 32]>(),
        foreign_len in 0usize..=5,
    ) {
        prop_assume!(target_bytes != foreign_bytes);

        let target_key = SigningKey::from_bytes(&target_bytes);
        let foreign_key = SigningKey::from_bytes(&foreign_bytes);
        let target_author = *target_key.verifying_key().as_bytes();

        let foreign_kinds = vec![IDENTITY_KIND; foreign_len];
        let foreign_chain = build_chain(&foreign_key, &foreign_kinds)?;
        prop_assert_eq!(resolve_subject(&foreign_chain, &target_author), None);
    }

    #[test]
    fn pseudonym_format_and_five_byte_prefix_invariants(
        author in any::<[u8; 32]>(),
        prefix_idx in 0usize..5,
        tail_idx in 5usize..32,
        xor_mask in 1u8..=255u8,
    ) {
        let name = pseudonym(&author);
        prop_assert_eq!(name.len(), 15);
        let Some(hex_part) = name.strip_prefix("user-") else {
            return Err(TestCaseError::fail("pseudonym must start with user-"));
        };
        prop_assert_eq!(hex_part.len(), 10);
        prop_assert!(
            hex_part
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        );

        let (Some(&b0), Some(&b1), Some(&b2), Some(&b3), Some(&b4)) = (
            author.first(),
            author.get(1),
            author.get(2),
            author.get(3),
            author.get(4),
        ) else {
            return Err(TestCaseError::fail("author key must have 32 bytes"));
        };
        let expected = format!("user-{b0:02x}{b1:02x}{b2:02x}{b3:02x}{b4:02x}");
        prop_assert_eq!(&name, &expected);

        // Mutating any byte in 0..5 must change the pseudonym.
        let mut flipped_prefix = author;
        if let Some(slot) = flipped_prefix.get_mut(prefix_idx) {
            *slot ^= xor_mask;
        }
        prop_assert_ne!(&name, &pseudonym(&flipped_prefix));

        // Mutating any byte in 5..32 must preserve the pseudonym.
        let mut flipped_tail = author;
        if let Some(slot) = flipped_tail.get_mut(tail_idx) {
            *slot ^= xor_mask;
        }
        prop_assert_eq!(&name, &pseudonym(&flipped_tail));
    }

    #[test]
    fn display_identity_prefers_non_empty_name_else_pseudonym(
        author in any::<[u8; 32]>(),
        name in prop::option::of("[a-zA-Z0-9 _-]{0,24}"),
    ) {
        let actual = display_identity(&author, name.as_deref());
        match name.as_deref() {
            Some(text) if !text.is_empty() => prop_assert_eq!(actual, text),
            _ => prop_assert_eq!(actual, pseudonym(&author)),
        }
    }

    #[test]
    fn age_lower_bound_ms_checked_subtraction(
        first_seen in prop::option::of(any::<u64>()),
        now_ms in any::<u64>(),
    ) {
        let actual = age_lower_bound_ms(first_seen, now_ms);
        match first_seen {
            None => prop_assert_eq!(actual, None),
            Some(seen) if seen > now_ms => prop_assert_eq!(actual, None),
            Some(seen) => {
                let Some(age) = actual else {
                    return Err(TestCaseError::fail("expected Some(age) when seen <= now_ms"));
                };
                prop_assert_eq!(seen.checked_add(age), Some(now_ms));
                prop_assert!(age <= now_ms);
            }
        }
    }
}
