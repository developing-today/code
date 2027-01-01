//! Pass 6 property-based audit tests for `id_store::identity` (#160, #4405).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_store::chain::{ChainExt, Event, sign};
use id_store::identity::{
    IDENTITY_KIND, IdentityEvent, SubjectSource, age_lower_bound_ms, display_identity,
    is_identity_kind, pseudonym, resolve_subject,
};
use p2panda_core::{Hash, SigningKey};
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

fn sign_event(key: &SigningKey, seq: u32, backlink: Option<Hash>, kind: &str) -> Event {
    sign(key, seq, backlink, None, empty_ext(kind)).unwrap()
}

fn make_key(seed_byte: u8) -> SigningKey {
    let bytes: [u8; 32] = std::array::from_fn(|i| seed_byte.wrapping_add(u8::try_from(i).unwrap()));
    SigningKey::from_bytes(&bytes)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn pseudonym_format_determinism_and_prefix_dependence(
        author in prop::array::uniform32(any::<u8>()),
        flip_prefix_idx in 0usize..5,
        flip_suffix_idx in 5usize..32,
        xor_mask in 1u8..=255,
    ) {
        let p1 = pseudonym(&author);
        let p2 = pseudonym(&author);
        prop_assert_eq!(&p1, &p2);
        prop_assert_eq!(p1.len(), 15);
        prop_assert!(p1.starts_with("user-"));
        let hex_part = &p1[5..];
        prop_assert!(hex_part.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        let expected_hex = format!(
            "{:02x}{:02x}{:02x}{:02x}{:02x}",
            author[0], author[1], author[2], author[3], author[4]
        );
        prop_assert_eq!(hex_part, expected_hex);

        let mut mutated_suffix = author;
        mutated_suffix[flip_suffix_idx] ^= xor_mask;
        prop_assert_eq!(pseudonym(&mutated_suffix), p1.clone());

        let mut mutated_prefix = author;
        mutated_prefix[flip_prefix_idx] ^= xor_mask;
        prop_assert_ne!(pseudonym(&mutated_prefix), p1);
    }

    #[test]
    fn display_identity_prefers_non_empty_name_else_pseudonym(
        author in prop::array::uniform32(any::<u8>()),
        name in prop::option::of(".{0,32}"),
    ) {
        let rendered = display_identity(&author, name.as_deref());
        match name {
            Some(ref s) if !s.is_empty() => prop_assert_eq!(rendered, s.as_str()),
            _ => prop_assert_eq!(rendered, pseudonym(&author)),
        }
    }

    #[test]
    fn age_lower_bound_ms_checked_subtraction_invariants(
        first_seen in prop::option::of(any::<u64>()),
        now_ms in any::<u64>(),
    ) {
        let bound = age_lower_bound_ms(first_seen, now_ms);
        match first_seen {
            None => prop_assert_eq!(bound, None),
            Some(seen) if seen <= now_ms => {
                let age = bound.unwrap();
                prop_assert_eq!(age, now_ms - seen);
                prop_assert!(age <= now_ms);
                prop_assert_eq!(seen.checked_add(age), Some(now_ms));
            }
            Some(_) => prop_assert_eq!(bound, None),
        }
    }

    #[test]
    fn is_identity_kind_and_from_event_exact_match(
        seed_byte in any::<u8>(),
        seq in 0u32..16,
        is_id in any::<bool>(),
    ) {
        let key = make_key(seed_byte);
        let kind = if is_id { IDENTITY_KIND } else { "message" };
        prop_assert_eq!(is_identity_kind(kind), is_id);
        // chain::sign requires a backlink for seq > 0 (MissingBacklink).
        let backlink = (seq > 0).then_some(Hash::from_bytes([0xB1; 32]));
        let ev = sign_event(&key, seq, backlink, kind);
        let extracted = IdentityEvent::from_event(&ev);
        if is_id {
            let id_ev = extracted.unwrap();
            prop_assert_eq!(id_ev.id, ev.id);
            prop_assert_eq!(id_ev.author, *key.verifying_key().as_bytes());
        } else {
            prop_assert_eq!(extracted, None);
        }
    }

    #[test]
    fn resolve_subject_permutation_invariance_and_option_a_over_b(
        target_seed in 0u8..120,
        foreign_offset in 1u8..120,
        flags in prop::collection::vec(any::<bool>(), 1..=8),
        rotate_by in 0usize..16,
    ) {
        let target_key = make_key(target_seed);
        let foreign_key = make_key(target_seed.wrapping_add(foreign_offset));
        let target_author = *target_key.verifying_key().as_bytes();

        let mut events: Vec<Event> = Vec::new();
        // Always include a foreign identity event at seq 0 to prove author isolation.
        events.push(sign_event(&foreign_key, 0, None, IDENTITY_KIND));

        let mut backlink: Option<Hash> = None;
        let mut expected_earliest: Option<Hash> = None;
        let mut expected_first_id: Option<Hash> = None;

        for (idx, is_id) in flags.iter().copied().enumerate() {
            let seq = u32::try_from(idx).unwrap();
            let kind = if is_id { IDENTITY_KIND } else { "message" };
            let ev = sign_event(&target_key, seq, backlink, kind);
            if expected_earliest.is_none() {
                expected_earliest = Some(ev.id);
            }
            if is_id && expected_first_id.is_none() {
                expected_first_id = Some(ev.id);
            }
            backlink = Some(ev.id);
            events.push(ev);
        }

        let baseline = resolve_subject(&events, &target_author).unwrap();
        if let Some(id_hash) = expected_first_id {
            prop_assert_eq!(baseline.source, SubjectSource::IdentityEvent);
            prop_assert_eq!(baseline.subject, id_hash);
        } else {
            prop_assert_eq!(baseline.source, SubjectSource::EarliestEvent);
            prop_assert_eq!(baseline.subject, expected_earliest.unwrap());
        }

        let mut rotated = events.clone();
        let shift = rotate_by % rotated.len();
        rotated.rotate_left(shift);
        prop_assert_eq!(resolve_subject(&rotated, &target_author), Some(baseline));

        let mut reversed = events;
        reversed.reverse();
        prop_assert_eq!(resolve_subject(&reversed, &target_author), Some(baseline));
    }
}

#[test]
fn resolve_subject_returns_none_when_author_absent() {
    let target_key = make_key(1);
    let foreign_key = make_key(99);
    let target_author = *target_key.verifying_key().as_bytes();
    let foreign_ev = sign_event(&foreign_key, 0, None, IDENTITY_KIND);
    assert_eq!(resolve_subject(&[], &target_author), None);
    assert_eq!(resolve_subject(&[foreign_ev], &target_author), None);
}
