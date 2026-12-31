//! Pass-5 property-based audit tests for `id_store::identity`
//! (Refs #160, Refs #4405).
//!
//! Covers:
//! - Option A (`SubjectSource::IdentityEvent`) precedence over earlier
//!   non-identity events and later identity events, invariant under arbitrary
//!   event-slice rotations and interleaved foreign authors.
//! - Option B (`SubjectSource::EarliestEvent`) fallback when the target author
//!   has no identity event (even when foreign authors do), plus `None` for
//!   unseen authors.
//! - `pseudonym` 5-byte prefix dependence and 15-byte lowercase hex grammar,
//!   `display_identity` non-empty precedence, and `age_lower_bound_ms`
//!   overflow/underflow safety across `0..=u64::MAX`.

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
        let seq = u32::try_from(idx)
            .map_err(|_| TestCaseError::fail("chain length exceeds u32"))?;
        let ev = sign(key, seq, backlink, None, make_ext(kind))
            .map_err(|err| TestCaseError::fail(format!("sign failed: {err:?}")))?;
        backlink = Some(ev.id);
        events.push(ev);
    }
    Ok(events)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Option A: when an author publishes one or more identity events (even
    /// after earlier non-identity events), `resolve_subject` always selects
    /// the identity event with the lowest `seq_num`, invariant to input slice
    /// rotation and foreign-author interference.
    #[test]
    fn prop_resolve_subject_option_a_precedence_and_permutation_invariance(
        target_seed in any::<[u8; 32]>(),
        foreign_seed in any::<[u8; 32]>(),
        prefix_len in 0usize..=3usize,
        gap_len in 0usize..=2usize,
        rotate_by in 0usize..=16usize,
    ) {
        prop_assume!(target_seed != foreign_seed);
        let target_key = SigningKey::from_bytes(&target_seed);
        let foreign_key = SigningKey::from_bytes(&foreign_seed);
        let target_author = *target_key.verifying_key().as_bytes();

        let mut target_kinds: Vec<&str> = vec!["note"; prefix_len];
        let first_id_idx = target_kinds.len();
        target_kinds.push(IDENTITY_KIND);
        target_kinds.extend(std::iter::repeat_n("tag", gap_len));
        target_kinds.push(IDENTITY_KIND);

        let target_events = build_chain(&target_key, &target_kinds)?;
        let foreign_events = build_chain(&foreign_key, &[IDENTITY_KIND, "note"])?;
        let expected_id = target_events[first_id_idx].id;

        let extracted = IdentityEvent::from_event(&target_events[first_id_idx])
            .ok_or_else(|| TestCaseError::fail("expected IdentityEvent for identity kind"))?;
        prop_assert_eq!(extracted.id, expected_id);
        prop_assert_eq!(extracted.author, target_author);

        let mut combined: Vec<Event> = Vec::new();
        combined.extend(foreign_events);
        combined.extend(target_events);
        let len = combined.len();
        combined.rotate_left(rotate_by % len);

        let resolved = resolve_subject(&combined, &target_author);
        prop_assert_eq!(
            resolved,
            Some(UserSubject {
                subject: expected_id,
                source: SubjectSource::IdentityEvent,
            })
        );
    }

    /// Option B: when an author has no identity event (even if foreign authors
    /// have identity events in the same log), `resolve_subject` falls back to
    /// the author's lowest `seq_num` event, and returns `None` for an unseen
    /// author key.
    #[test]
    fn prop_resolve_subject_option_b_fallback_and_unseen_author(
        target_seed in any::<[u8; 32]>(),
        foreign_seed in any::<[u8; 32]>(),
        unseen_seed in any::<[u8; 32]>(),
        count in 1usize..=4usize,
    ) {
        prop_assume!(target_seed != foreign_seed);
        prop_assume!(unseen_seed != target_seed && unseen_seed != foreign_seed);

        let target_key = SigningKey::from_bytes(&target_seed);
        let foreign_key = SigningKey::from_bytes(&foreign_seed);
        let unseen_key = SigningKey::from_bytes(&unseen_seed);

        let target_author = *target_key.verifying_key().as_bytes();
        let unseen_author = *unseen_key.verifying_key().as_bytes();

        let target_kinds: Vec<&str> = vec!["note"; count];
        let target_events = build_chain(&target_key, &target_kinds)?;
        let foreign_events = build_chain(&foreign_key, &[IDENTITY_KIND])?;
        let earliest_id = target_events[0].id;

        for ev in &target_events {
            prop_assert!(IdentityEvent::from_event(ev).is_none());
        }

        let mut combined: Vec<Event> = Vec::new();
        combined.extend(target_events.into_iter().rev());
        combined.extend(foreign_events);

        prop_assert_eq!(
            resolve_subject(&combined, &target_author),
            Some(UserSubject {
                subject: earliest_id,
                source: SubjectSource::EarliestEvent,
            })
        );
        prop_assert_eq!(resolve_subject(&combined, &unseen_author), None);
    }

    /// `pseudonym` depends strictly on the first 5 key bytes and produces a
    /// 15-character `user-<10-lower-hex>` token; `display_identity` prefers
    /// non-empty names; `age_lower_bound_ms` is exact and overflow-free.
    #[test]
    fn prop_pseudonym_prefix_display_identity_and_age_bounds(
        key_a in any::<[u8; 32]>(),
        tail_b in any::<[u8; 27]>(),
        name_opt in prop::option::of("[a-zA-Z0-9 _-]{0,24}"),
        first_seen in prop::option::of(any::<u64>()),
        now_ms in any::<u64>(),
    ) {
        let mut key_b = key_a;
        key_b[5..32].copy_from_slice(&tail_b);

        let p_a = pseudonym(&key_a);
        let p_b = pseudonym(&key_b);
        prop_assert_eq!(&p_a, &p_b);
        prop_assert_eq!(p_a.len(), 15);
        prop_assert!(p_a.starts_with("user-"));
        prop_assert!(
            p_a[5..]
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        );
        prop_assert!(is_identity_kind(IDENTITY_KIND));
        prop_assert!(!is_identity_kind(&p_a));

        let shown = display_identity(&key_a, name_opt.as_deref());
        match name_opt.as_deref() {
            Some(name) if !name.is_empty() => prop_assert_eq!(shown, name),
            _ => prop_assert_eq!(shown, p_a),
        }

        let age = age_lower_bound_ms(first_seen, now_ms);
        match first_seen {
            Some(seen) if now_ms >= seen => prop_assert_eq!(age, Some(now_ms - seen)),
            _ => prop_assert_eq!(age, None),
        }
    }
}
