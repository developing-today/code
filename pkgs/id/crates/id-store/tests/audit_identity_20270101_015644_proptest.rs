//! Property-based audit tests for `id_store::identity` (#160).
//!
//! Producer batch `id-store-audit-identity-20270101-015644-v1`.
//! Verifies `is_identity_kind`, `IdentityEvent::from_event`, `resolve_subject`
//! (Option A identity-event preference, Option B earliest-event fallback,
//! foreign-author isolation, and order invariance on distinct sequence numbers),
//! `pseudonym` hex encoding, `display_identity` fallback, and
//! `age_lower_bound_ms` overflow-free subtraction.

use id_core::waiting::AuthorKey;
use id_store::chain::{ChainExt, Event, sign};
use id_store::identity::{
    IDENTITY_KIND, IdentityEvent, SubjectSource, age_lower_bound_ms, display_identity,
    is_identity_kind, pseudonym, resolve_subject,
};
use p2panda_core::SigningKey;
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

fn make_ext(kind: String) -> ChainExt {
    ChainExt {
        kind,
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

fn sign_event(key: &SigningKey, seq: u32, kind: String) -> Result<Event, TestCaseError> {
    // chain::sign requires a backlink for every sequence after 0.
    let backlink = (seq > 0).then(|| p2panda_core::Hash::digest(b"audit-backlink"));
    sign(key, seq, backlink, None, make_ext(kind))
        .map_err(|err| TestCaseError::fail(format!("chain::sign failed: {err}")))
}

fn author_of(key: &SigningKey) -> AuthorKey {
    *key.verifying_key().as_bytes()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn prop_is_identity_kind_matches_exact_constant(
        kind in prop_oneof![
            Just(String::from(IDENTITY_KIND)),
            Just(String::from("IDENTITY")),
            Just(String::from("identity ")),
            Just(String::from(" identity")),
            "[a-zA-Z0-9_-]{0,20}",
        ],
    ) {
        prop_assert_eq!(is_identity_kind(&kind), kind == IDENTITY_KIND);
    }

    #[test]
    fn prop_identity_event_from_event_extracts_iff_identity_kind(
        seed in any::<[u8; 32]>(),
        seq in 0u32..1_000,
        kind in prop_oneof![
            Just(String::from(IDENTITY_KIND)),
            Just(String::from("message")),
            Just(String::from("note")),
            "[a-z]{1,12}",
        ],
    ) {
        let key = SigningKey::from_bytes(&seed);
        let ev = sign_event(&key, seq, kind.clone())?;
        let extracted = IdentityEvent::from_event(&ev);
        if kind == IDENTITY_KIND {
            prop_assert_eq!(
                extracted,
                Some(IdentityEvent {
                    id: ev.id,
                    author: author_of(&key),
                })
            );
        } else {
            prop_assert_eq!(extracted, None);
        }
    }

    #[test]
    fn prop_resolve_subject_matches_spec_and_is_order_invariant_for_distinct_seqs(
        target_seed in any::<[u8; 32]>(),
        foreign_seed in any::<[u8; 32]>(),
        target_specs in prop::collection::btree_map(0u32..500, any::<bool>(), 0..20),
        foreign_specs in prop::collection::btree_map(0u32..500, any::<bool>(), 0..10),
        rotate_by in 0usize..=64,
    ) {
        prop_assume!(target_seed != foreign_seed);
        let target_key = SigningKey::from_bytes(&target_seed);
        let foreign_key = SigningKey::from_bytes(&foreign_seed);
        let target_author = author_of(&target_key);

        let mut events: Vec<Event> = Vec::new();
        let mut expected_earliest: Option<(u32, p2panda_core::Hash)> = None;
        let mut expected_identity: Option<(u32, p2panda_core::Hash)> = None;

        for (&seq, &is_id) in &target_specs {
            let kind = if is_id {
                String::from(IDENTITY_KIND)
            } else {
                String::from("message")
            };
            let ev = sign_event(&target_key, seq, kind)?;
            if expected_earliest.is_none_or(|(best_seq, _)| seq < best_seq) {
                expected_earliest = Some((seq, ev.id));
            }
            if is_id && expected_identity.is_none_or(|(best_seq, _)| seq < best_seq) {
                expected_identity = Some((seq, ev.id));
            }
            events.push(ev);
        }

        for (&seq, &is_id) in &foreign_specs {
            let kind = if is_id {
                String::from(IDENTITY_KIND)
            } else {
                String::from("message")
            };
            events.push(sign_event(&foreign_key, seq, kind)?);
        }

        let resolved = resolve_subject(&events, &target_author);
        match (expected_identity, expected_earliest) {
            (Some((_, id_hash)), _) => {
                let got = resolved.ok_or_else(|| {
                    TestCaseError::fail(String::from("expected IdentityEvent subject"))
                })?;
                prop_assert_eq!(got.subject, id_hash);
                prop_assert_eq!(got.source, SubjectSource::IdentityEvent);
            }
            (None, Some((_, earliest_hash))) => {
                let got = resolved.ok_or_else(|| {
                    TestCaseError::fail(String::from("expected EarliestEvent subject"))
                })?;
                prop_assert_eq!(got.subject, earliest_hash);
                prop_assert_eq!(got.source, SubjectSource::EarliestEvent);
            }
            (None, None) => {
                prop_assert_eq!(resolved, None);
            }
        }

        // Order invariance under reversal and rotation when seq_nums are distinct.
        let mut reversed = events.clone();
        reversed.reverse();
        prop_assert_eq!(resolve_subject(&reversed, &target_author), resolved);

        if !events.is_empty() {
            let mut rotated = events;
            let shift = rotate_by % rotated.len();
            rotated.rotate_left(shift);
            prop_assert_eq!(resolve_subject(&rotated, &target_author), resolved);
        }
    }

    #[test]
    fn prop_pseudonym_format_and_five_byte_prefix_dependence(
        author in any::<AuthorKey>(),
        tail_flip in prop::collection::vec(5usize..32, 1..8),
    ) {
        let pseudo = pseudonym(&author);
        prop_assert!(pseudo.starts_with("user-"));
        prop_assert_eq!(pseudo.len(), 15);
        prop_assert!(
            pseudo[5..]
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        );

        let expected_hex = format!(
            "user-{:02x}{:02x}{:02x}{:02x}{:02x}",
            author[0], author[1], author[2], author[3], author[4]
        );
        prop_assert_eq!(&pseudo, &expected_hex);

        // Mutating bytes 5..32 must not change the pseudonym.
        let mut same_prefix = author;
        for idx in tail_flip {
            same_prefix[idx] ^= 0xA5;
        }
        prop_assert_eq!(pseudonym(&same_prefix), pseudo);
    }

    #[test]
    fn prop_pseudonym_distinguishes_distinct_five_byte_prefixes(
        a in any::<AuthorKey>(),
        b in any::<AuthorKey>(),
    ) {
        prop_assert_eq!(pseudonym(&a) == pseudonym(&b), a[..5] == b[..5]);
    }

    #[test]
    fn prop_display_identity_prefers_non_empty_name_else_pseudonym(
        author in any::<AuthorKey>(),
        name in prop::option::of("[a-zA-Z0-9 _.-]{0,24}"),
    ) {
        let got = display_identity(&author, name.as_deref());
        match name.as_deref() {
            Some(s) if !s.is_empty() => prop_assert_eq!(got, s),
            _ => prop_assert_eq!(got, pseudonym(&author)),
        }
    }

    #[test]
    fn prop_age_lower_bound_ms_matches_checked_sub(
        first_seen in prop::option::of(any::<u64>()),
        now_ms in any::<u64>(),
    ) {
        let got = age_lower_bound_ms(first_seen, now_ms);
        match first_seen {
            None => prop_assert_eq!(got, None),
            Some(seen) if seen > now_ms => prop_assert_eq!(got, None),
            Some(seen) => {
                let age = got.ok_or_else(|| {
                    TestCaseError::fail(String::from("expected Some(age) when seen <= now_ms"))
                })?;
                prop_assert_eq!(seen.checked_add(age), Some(now_ms));
                prop_assert!(age <= now_ms);
            }
        }
    }
}
