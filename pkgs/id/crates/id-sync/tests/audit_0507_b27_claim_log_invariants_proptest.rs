//! Property-based invariant audit suite for
//! `id_sync::federation::slices::b27_claim_log` (#4406, #25105).
//!
//! Focuses on invariants not duplicated by earlier suites:
//! - Canonical length-prefix framing injectivity across field boundaries.
//! - `Reader` resilience against invalid UTF-8 in `author`/`subject` and
//!   overflowing or overlong `u64` length prefixes.
//! - Multi-hop reply-to-reply correction chains and direct `replies_to`
//!   partitioning across subjects.
//! - Deterministic replay equivalence of two independent `ClaimLog` instances
//!   fed identical mixed streams of valid and invalid wire frames.
//! - Validation precedence (structural checks before B05 identity binding
//!   before Ed25519 verification) and `ClaimError` `Display`/`Error::source`
//!   contracts.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::error::Error;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, key_fingerprint,
};
use id_sync::federation::slices::b27_claim_log::{
    CLAIM_DOMAIN, ClaimError, ClaimLog, ClaimLogSummary, EventBody, EventId, EventKind, Evidence,
    MAX_STATEMENT_BYTES, SignedEvent, sign_event,
};
use proptest::prelude::*;

fn signing_key(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn arb_ascii_chunk() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,12}"
}

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{1,18}"
}

fn make_body(
    event_id: EventId,
    kind: EventKind,
    author: String,
    key: &SigningKey,
    subject: String,
    in_reply_to: Option<EventId>,
    statement: Vec<u8>,
    issued_at: u64,
    policy_digest: [u8; 32],
    expires_at: u64,
) -> EventBody {
    EventBody {
        event_id,
        kind,
        author,
        author_key: key.verifying_key().to_bytes(),
        subject,
        in_reply_to,
        statement,
        issued_at,
        policy_digest,
        expires_at,
    }
}

/// Byte offset of the 8-byte `author` length prefix in a canonical wire frame.
const fn author_len_offset(kind: EventKind) -> usize {
    let base = CLAIM_DOMAIN.len() + 32 + 1;
    match kind {
        EventKind::Claim => base,
        EventKind::Reply => base + 32,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn canonical_bytes_length_prefix_injectivity(
        seed in any::<[u8; 32]>(),
        event_id in any::<EventId>(),
        part_a in arb_ascii_chunk(),
        part_b in arb_ascii_chunk(),
        part_c in arb_ascii_chunk(),
        issued_at in any::<u64>(),
        policy_digest in any::<[u8; 32]>(),
        expires_at in any::<u64>(),
    ) {
        prop_assert_eq!(EventKind::ALL, [EventKind::Claim, EventKind::Reply]);
        prop_assert_eq!(EventKind::Claim.as_str(), "claim");
        prop_assert_eq!(EventKind::Reply.as_str(), "reply");
        prop_assert!(EventKind::Claim < EventKind::Reply);

        let key = signing_key(seed);

        let mut author_ab = String::with_capacity(part_a.len() + part_b.len());
        author_ab.push_str(&part_a);
        author_ab.push_str(&part_b);

        let mut subject_bc = String::with_capacity(part_b.len() + part_c.len());
        subject_bc.push_str(&part_b);
        subject_bc.push_str(&part_c);

        // Moving `part_b` across the author/subject boundary must yield
        // distinct canonical bytes and distinct wire encodings.
        let body_left = make_body(
            event_id,
            EventKind::Claim,
            author_ab,
            &key,
            part_c.clone(),
            None,
            part_a.as_bytes().to_vec(),
            issued_at,
            policy_digest,
            expires_at,
        );
        let body_right = make_body(
            event_id,
            EventKind::Claim,
            part_a,
            &key,
            subject_bc,
            None,
            body_left.statement.clone(),
            issued_at,
            policy_digest,
            expires_at,
        );

        prop_assert_ne!(body_left.canonical_bytes(), body_right.canonical_bytes());

        let signed_left = sign_event(&body_left, &key);
        let signed_right = sign_event(&body_right, &key);
        let wire_left = signed_left.encode();
        let wire_right = signed_right.encode();

        prop_assert_ne!(&wire_left, &wire_right);
        prop_assert_eq!(SignedEvent::decode(&wire_left), Ok(signed_left));
        prop_assert_eq!(SignedEvent::decode(&wire_right), Ok(signed_right));
    }

    #[test]
    fn reader_rejects_invalid_utf8_and_overflowing_length_prefixes(
        seed in any::<[u8; 32]>(),
        event_id in any::<EventId>(),
        reply_target in any::<EventId>(),
        is_reply in any::<bool>(),
        author in arb_ident(),
        subject in arb_ident(),
        statement in prop::collection::vec(any::<u8>(), 1..=64),
        issued_at in any::<u64>(),
        policy_digest in any::<[u8; 32]>(),
        expires_at in any::<u64>(),
        bogus_len in prop_oneof![
            Just(u64::MAX),
            Just(u64::MAX - 1),
            Just(1_u64 << 62),
            10_000_u64..=1_000_000_u64,
        ],
    ) {
        let key = signing_key(seed);
        let kind = if is_reply { EventKind::Reply } else { EventKind::Claim };
        let body = make_body(
            event_id,
            kind,
            author.clone(),
            &key,
            subject.clone(),
            if is_reply { Some(reply_target) } else { None },
            statement,
            issued_at,
            policy_digest,
            expires_at,
        );
        let wire = sign_event(&body, &key).encode();

        let author_len_pos = author_len_offset(kind);
        let author_bytes_pos = author_len_pos + 8;
        let subject_len_pos = author_bytes_pos + author.len() + 32;
        let subject_bytes_pos = subject_len_pos + 8;
        let stmt_len_pos = subject_bytes_pos + subject.len();

        // 1. Invalid UTF-8 byte in `author` -> Malformed.
        let mut bad_author_utf8 = wire.clone();
        bad_author_utf8[author_bytes_pos] = 0xff;
        prop_assert_eq!(SignedEvent::decode(&bad_author_utf8), Err(ClaimError::Malformed));

        // 2. Invalid UTF-8 byte in `subject` -> Malformed.
        let mut bad_subject_utf8 = wire.clone();
        bad_subject_utf8[subject_bytes_pos] = 0xfe;
        prop_assert_eq!(SignedEvent::decode(&bad_subject_utf8), Err(ClaimError::Malformed));

        // 3. Overflowing / overlong u64 length prefixes on author, subject, or statement -> Malformed.
        for pos in [author_len_pos, subject_len_pos, stmt_len_pos] {
            let mut bad_len = wire.clone();
            bad_len[pos..pos + 8].copy_from_slice(&bogus_len.to_be_bytes());
            prop_assert_eq!(SignedEvent::decode(&bad_len), Err(ClaimError::Malformed));
        }
    }

    #[test]
    fn multihop_reply_correction_chain_and_replies_to_partitioning(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        seed_c in any::<[u8; 32]>(),
        chain_len in 1_u8..=6_u8,
        target_prev_flags in prop::collection::vec(any::<bool>(), 6),
        base_id_prefix in any::<[u8; 31]>(),
        subject_raw in arb_ident(),
        policy_digest in any::<[u8; 32]>(),
    ) {
        let key_a = signing_key(seed_a);
        let key_b = signing_key(seed_b);
        let key_c = signing_key(seed_c);
        prop_assume!(key_a.verifying_key().to_bytes() != key_b.verifying_key().to_bytes());
        prop_assume!(key_a.verifying_key().to_bytes() != key_c.verifying_key().to_bytes());
        prop_assume!(key_b.verifying_key().to_bytes() != key_c.verifying_key().to_bytes());

        let mut registry = BindingRegistry::new();
        registry.bind("author-a", key_a.verifying_key().to_bytes()).unwrap();
        registry.bind("author-b", key_b.verifying_key().to_bytes()).unwrap();
        registry.bind("author-c", key_c.verifying_key().to_bytes()).unwrap();

        let subject = format!("subj-{subject_raw}");
        let other_subject = format!("other-{subject_raw}");

        let make_id = |tag: u8| -> EventId {
            let mut id = [0_u8; 32];
            id[..31].copy_from_slice(&base_id_prefix);
            id[31] = tag;
            id
        };

        let mut log = ClaimLog::new();

        // Append unrelated claim for `other_subject`.
        let other_id = make_id(200);
        let other_claim = sign_event(
            &make_body(
                other_id,
                EventKind::Claim,
                String::from("author-c"),
                &key_c,
                other_subject.clone(),
                None,
                b"unrelated-claim".to_vec(),
                10,
                policy_digest,
                1000,
            ),
            &key_c,
        );
        prop_assert_eq!(log.append(&registry, &other_claim.encode()), Ok(other_id));

        // Append root claim for `subject`.
        let root_id = make_id(0);
        let root_claim = sign_event(
            &make_body(
                root_id,
                EventKind::Claim,
                String::from("author-a"),
                &key_a,
                subject.clone(),
                None,
                b"root-allegation".to_vec(),
                20,
                policy_digest,
                1000,
            ),
            &key_a,
        );
        prop_assert_eq!(log.append(&registry, &root_claim.encode()), Ok(root_id));

        // Track expected direct children per target id.
        let mut expected_children: std::collections::BTreeMap<EventId, Vec<EventId>> =
            std::collections::BTreeMap::new();
        let mut prev_id = root_id;
        let mut distinct_authors = BTreeSet::new();
        distinct_authors.insert("author-c");
        distinct_authors.insert("author-a");

        for step in 0_u8..chain_len {
            let reply_id = make_id(step + 1);
            let target = if target_prev_flags[usize::from(step)] { prev_id } else { root_id };
            let (author_name, author_key) = if step % 2 == 0 {
                ("author-b", &key_b)
            } else {
                ("author-a", &key_a)
            };
            distinct_authors.insert(author_name);

            let reply = sign_event(
                &make_body(
                    reply_id,
                    EventKind::Reply,
                    String::from(author_name),
                    author_key,
                    subject.clone(),
                    Some(target),
                    format!("reply-hop-{step}").into_bytes(),
                    30 + u64::from(step),
                    policy_digest,
                    1000,
                ),
                author_key,
            );
            prop_assert_eq!(log.append(&registry, &reply.encode()), Ok(reply_id));
            expected_children.entry(target).or_default().push(reply_id);
            prev_id = reply_id;
        }

        // Cross-subject reply targeting the latest hop must fail without mutating the log.
        let len_before = log.len();
        let summary_before = log.summary();
        let bad_reply = sign_event(
            &make_body(
                make_id(250),
                EventKind::Reply,
                String::from("author-b"),
                &key_b,
                other_subject.clone(),
                Some(prev_id),
                b"cross-subject-reply".to_vec(),
                99,
                policy_digest,
                1000,
            ),
            &key_b,
        );
        prop_assert_eq!(
            log.append(&registry, &bad_reply.encode()),
            Err(ClaimError::SubjectMismatch {
                target_subject: subject.clone(),
                reply_subject: other_subject.clone(),
            })
        );
        prop_assert_eq!(log.len(), len_before);
        prop_assert_eq!(log.summary(), summary_before);

        // Verify direct `replies_to` partitioning and ordering for every node.
        prop_assert!(log.replies_to(&other_id).is_empty());
        for (target, expected_ids) in &expected_children {
            let actual_ids: Vec<EventId> = log
                .replies_to(target)
                .into_iter()
                .map(|ev| ev.body.event_id)
                .collect();
            prop_assert_eq!(&actual_ids, expected_ids);
        }

        // Verify counts, summary accounting, and S1.98 reputation-neutral evidence.
        let chain_len_usize = usize::from(chain_len);
        prop_assert_eq!(log.count_for_subject(&subject), 1 + chain_len_usize);
        prop_assert_eq!(log.count_for_subject(&other_subject), 1);
        let expected_summary = ClaimLogSummary {
            total_events: 2 + chain_len_usize,
            claims: 2,
            replies: chain_len_usize,
            distinct_authors: distinct_authors.len(),
            distinct_subjects: 2,
        };
        prop_assert_eq!(log.summary(), expected_summary);

        let evidence: Vec<Evidence> = log.evidence().collect();
        prop_assert_eq!(evidence.len(), log.len());
        for ev in &evidence {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
            prop_assert!(log.contains(&ev.event_id));
            prop_assert!(log.get(&ev.event_id).is_some());
        }
    }

    #[test]
    fn deterministic_replay_equivalence_across_mixed_valid_and_invalid_frames(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        seed_unbound in any::<[u8; 32]>(),
        id_prefix in any::<[u8; 31]>(),
        subject in arb_ident(),
        policy_digest in any::<[u8; 32]>(),
    ) {
        let key_a = signing_key(seed_a);
        let key_b = signing_key(seed_b);
        let key_unbound = signing_key(seed_unbound);
        prop_assume!(key_a.verifying_key().to_bytes() != key_b.verifying_key().to_bytes());
        prop_assume!(key_a.verifying_key().to_bytes() != key_unbound.verifying_key().to_bytes());
        prop_assume!(key_b.verifying_key().to_bytes() != key_unbound.verifying_key().to_bytes());

        let mut registry = BindingRegistry::new();
        registry.bind("peer-a", key_a.verifying_key().to_bytes()).unwrap();
        registry.bind("peer-b", key_b.verifying_key().to_bytes()).unwrap();

        let make_id = |tag: u8| -> EventId {
            let mut id = [0_u8; 32];
            id[..31].copy_from_slice(&id_prefix);
            id[31] = tag;
            id
        };

        let claim_1 = sign_event(
            &make_body(
                make_id(1),
                EventKind::Claim,
                String::from("peer-a"),
                &key_a,
                subject.clone(),
                None,
                b"first-claim".to_vec(),
                100,
                policy_digest,
                500,
            ),
            &key_a,
        );
        let wire_claim_1 = claim_1.encode();

        let mut tampered_sig = wire_claim_1.clone();
        let last_idx = tampered_sig.len() - 1;
        tampered_sig[last_idx] ^= 0x01;

        let reply_to_missing = sign_event(
            &make_body(
                make_id(2),
                EventKind::Reply,
                String::from("peer-b"),
                &key_b,
                subject.clone(),
                Some(make_id(99)),
                b"orphan-reply".to_vec(),
                101,
                policy_digest,
                500,
            ),
            &key_b,
        )
        .encode();

        let unbound_frame = sign_event(
            &make_body(
                make_id(3),
                EventKind::Claim,
                String::from("peer-ghost"),
                &key_unbound,
                subject.clone(),
                None,
                b"unbound-claim".to_vec(),
                102,
                policy_digest,
                500,
            ),
            &key_unbound,
        )
        .encode();

        let valid_reply = sign_event(
            &make_body(
                make_id(4),
                EventKind::Reply,
                String::from("peer-b"),
                &key_b,
                subject,
                Some(make_id(1)),
                b"valid-reply".to_vec(),
                103,
                policy_digest,
                500,
            ),
            &key_b,
        )
        .encode();

        let truncated = wire_claim_1[..CLAIM_DOMAIN.len() + 10].to_vec();

        let frames = [
            reply_to_missing,
            tampered_sig,
            wire_claim_1.clone(),
            wire_claim_1, // duplicate
            unbound_frame,
            truncated,
            valid_reply,
        ];

        let mut log_one = ClaimLog::new();
        let mut log_two = ClaimLog::new();

        for frame in &frames {
            let r1 = log_one.append(&registry, frame);
            let r2 = log_two.append(&registry, frame);
            prop_assert_eq!(r1, r2);
        }

        prop_assert_eq!(&log_one, &log_two);
        prop_assert_eq!(log_one.summary(), log_two.summary());
        prop_assert_eq!(log_one.len(), 2);
        prop_assert_eq!(
            log_one.iter().cloned().collect::<Vec<_>>(),
            log_two.iter().cloned().collect::<Vec<_>>()
        );
        prop_assert_eq!(
            log_one.evidence().collect::<Vec<_>>(),
            log_two.evidence().collect::<Vec<_>>()
        );
    }

    #[test]
    fn validation_precedence_structural_before_b05_binding_and_error_contracts(
        seed_bound in any::<[u8; 32]>(),
        seed_unbound in any::<[u8; 32]>(),
        event_id in any::<EventId>(),
        missing_target in any::<EventId>(),
        policy_digest in any::<[u8; 32]>(),
    ) {
        let key_bound = signing_key(seed_bound);
        let key_unbound = signing_key(seed_unbound);
        prop_assume!(key_bound.verifying_key().to_bytes() != key_unbound.verifying_key().to_bytes());
        prop_assume!(event_id != missing_target);

        let mut registry = BindingRegistry::new();
        registry.bind("bound-peer", key_bound.verifying_key().to_bytes()).unwrap();

        let mut log = ClaimLog::new();
        let root = sign_event(
            &make_body(
                event_id,
                EventKind::Claim,
                String::from("bound-peer"),
                &key_bound,
                String::from("target-subject"),
                None,
                b"valid".to_vec(),
                1,
                policy_digest,
                10,
            ),
            &key_bound,
        );
        prop_assert_eq!(log.append(&registry, &root.encode()), Ok(event_id));

        // Helper: build an unbound, forged-signature frame to verify structural
        // validation fires strictly before B05 identity/signature checks.
        let forged_unbound = |kind: EventKind,
                              author: &str,
                              subject: &str,
                              in_reply_to: Option<EventId>,
                              statement: Vec<u8>|
         -> Vec<u8> {
            let body = make_body(
                missing_target,
                kind,
                String::from(author),
                &key_unbound,
                String::from(subject),
                in_reply_to,
                statement,
                2,
                policy_digest,
                10,
            );
            SignedEvent {
                body,
                signature: [0_u8; 64],
            }
            .encode()
        };

        let err_empty_author = log
            .append(&registry, &forged_unbound(EventKind::Claim, "", "s", None, b"x".to_vec()))
            .unwrap_err();
        prop_assert_eq!(&err_empty_author, &ClaimError::EmptyAuthor);

        let err_empty_subject = log
            .append(&registry, &forged_unbound(EventKind::Claim, "ghost", "", None, b"x".to_vec()))
            .unwrap_err();
        prop_assert_eq!(&err_empty_subject, &ClaimError::EmptySubject);

        let err_empty_stmt = log
            .append(&registry, &forged_unbound(EventKind::Claim, "ghost", "s", None, Vec::new()))
            .unwrap_err();
        prop_assert_eq!(&err_empty_stmt, &ClaimError::EmptyStatement);

        let oversize = vec![b'z'; MAX_STATEMENT_BYTES + 1];
        let err_oversize = log
            .append(&registry, &forged_unbound(EventKind::Claim, "ghost", "s", None, oversize))
            .unwrap_err();
        prop_assert_eq!(
            &err_oversize,
            &ClaimError::StatementTooLarge {
                len: MAX_STATEMENT_BYTES + 1,
                max: MAX_STATEMENT_BYTES,
            }
        );

        let err_unknown_target = log
            .append(
                &registry,
                &forged_unbound(EventKind::Reply, "ghost", "s", Some(missing_target), b"x".to_vec()),
            )
            .unwrap_err();
        prop_assert_eq!(&err_unknown_target, &ClaimError::UnknownTarget(missing_target));

        let err_subject_mismatch = log
            .append(
                &registry,
                &forged_unbound(EventKind::Reply, "ghost", "wrong-subject", Some(event_id), b"x".to_vec()),
            )
            .unwrap_err();
        prop_assert_eq!(
            &err_subject_mismatch,
            &ClaimError::SubjectMismatch {
                target_subject: String::from("target-subject"),
                reply_subject: String::from("wrong-subject"),
            }
        );

        // Once structural checks pass, B05 binding verification runs before
        // the forged signature is checked. Current B05 contract
        // (`verify_bound_signature`, b05_signer_binding.rs): the signing key
        // is resolved in the registry FIRST, so a key bound to no identity
        // fails as `UnboundKey` (key fingerprint) — the `UnknownIdentity`
        // check only runs after a bound key has been found. The "ghost"
        // author below signs with the unbound key, so `UnboundKey` is the
        // expected binding failure.
        let err_binding = log
            .append(&registry, &forged_unbound(EventKind::Claim, "ghost", "s", None, b"x".to_vec()))
            .unwrap_err();
        prop_assert_eq!(
            &err_binding,
            &ClaimError::Binding(BindingError::UnboundKey {
                key_fingerprint: key_fingerprint(&key_unbound.verifying_key().to_bytes()),
            })
        );

        // Error::source and Display contracts across all ClaimError variants.
        let non_binding_errors = [
            ClaimError::Malformed,
            ClaimError::UnknownKind(99),
            err_oversize,
            err_empty_author,
            err_empty_subject,
            err_empty_stmt,
            ClaimError::ClaimHasTarget,
            ClaimError::ReplyMissingTarget,
            err_unknown_target,
            err_subject_mismatch,
            ClaimError::DuplicateId(event_id),
        ];
        for err in &non_binding_errors {
            let err_display = format!("{err}");
            prop_assert!(!err_display.is_empty());
            prop_assert!(err.source().is_none());
        }
        let err_binding_display = format!("{err_binding}");
        prop_assert!(!err_binding_display.is_empty());
        prop_assert!(err_binding.source().is_some());
    }
}
