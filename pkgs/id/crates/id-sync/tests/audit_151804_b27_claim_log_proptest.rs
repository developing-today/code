#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit suite for `id_sync::federation::slices::b27_claim_log` (#10231).
//!
//! ABI.md drift audit (Run 20270101-093018, base e3eccc0800bc):
//! Pure Rust `id-sync` property-based audit suite for `b27_claim_log`;
//! no `extern "C"`, `#[no_mangle]`, or Roc host/WASM linear-memory FFI
//! surface is exercised or exposed here.
//! Verified against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` (0 ABI drift; Refs #20792, #20785).

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::{BindingError, BindingRegistry};
use id_sync::federation::slices::b27_claim_log::{
    ClaimError, ClaimLog, EventBody, EventKind, MAX_STATEMENT_BYTES, SignedEvent, sign_event,
};
use proptest::prelude::*;

fn name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

fn make_body(
    event_id: [u8; 32],
    kind: EventKind,
    author: String,
    author_key: [u8; 32],
    subject: String,
    in_reply_to: Option<[u8; 32]>,
    statement: Vec<u8>,
    policy_digest: [u8; 32],
) -> EventBody {
    EventBody {
        event_id,
        kind,
        author,
        author_key,
        subject,
        in_reply_to,
        statement,
        issued_at: 100,
        policy_digest,
        expires_at: 500,
    }
}

proptest! {
    #[test]
    fn signed_event_encode_decode_roundtrip_and_strict_framing(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        reply_target in any::<[u8; 32]>(),
        policy in any::<[u8; 32]>(),
        author in name_strategy(),
        subject in name_strategy(),
        statement in proptest::collection::vec(any::<u8>(), 1..64),
        is_reply in any::<bool>(),
        trailing in any::<u8>(),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let (kind, target) = if is_reply {
            (EventKind::Reply, Some(reply_target))
        } else {
            (EventKind::Claim, None)
        };
        let body = make_body(event_id, kind, author, vk, subject, target, statement, policy);
        let ev = sign_event(&body, &sk);

        let wire = ev.encode();
        prop_assert_eq!(SignedEvent::decode(&wire), Ok(ev));

        let mut with_trailing = wire.clone();
        with_trailing.push(trailing);
        prop_assert_eq!(SignedEvent::decode(&with_trailing), Err(ClaimError::Malformed));

        let truncated = &wire[..wire.len() - 1];
        prop_assert_eq!(SignedEvent::decode(truncated), Err(ClaimError::Malformed));
    }

    #[test]
    fn claim_log_append_claim_and_reply_maintains_summary_and_evidence_neutrality(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        claim_id in any::<[u8; 32]>(),
        reply_id in any::<[u8; 32]>(),
        policy in any::<[u8; 32]>(),
        author_a in name_strategy(),
        author_b in name_strategy(),
        subject in name_strategy(),
        stmt_a in proptest::collection::vec(any::<u8>(), 1..64),
        stmt_b in proptest::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assume!(claim_id != reply_id);
        prop_assume!(author_a != author_b);
        prop_assume!(seed_a != seed_b);

        let sk_a = SigningKey::from_bytes(&seed_a);
        let vk_a = sk_a.verifying_key().to_bytes();
        let sk_b = SigningKey::from_bytes(&seed_b);
        let vk_b = sk_b.verifying_key().to_bytes();

        let mut reg = BindingRegistry::new();
        reg.bind(&author_a, vk_a).unwrap();
        reg.bind(&author_b, vk_b).unwrap();

        let claim = sign_event(
            &make_body(claim_id, EventKind::Claim, author_a, vk_a, subject.clone(), None, stmt_a, policy),
            &sk_a,
        );
        let reply = sign_event(
            &make_body(reply_id, EventKind::Reply, author_b, vk_b, subject.clone(), Some(claim_id), stmt_b, policy),
            &sk_b,
        );

        let mut log = ClaimLog::new();
        prop_assert_eq!(log.append(&reg, &claim.encode()), Ok(claim_id));
        prop_assert_eq!(log.append(&reg, &reply.encode()), Ok(reply_id));

        prop_assert_eq!(log.len(), 2);
        prop_assert!(log.contains(&claim_id));
        prop_assert!(log.contains(&reply_id));
        prop_assert_eq!(log.count_for_subject(&subject), 2);
        prop_assert_eq!(log.replies_to(&claim_id).len(), 1);

        let summary = log.summary();
        prop_assert_eq!(summary.total_events, 2);
        prop_assert_eq!(summary.claims, 1);
        prop_assert_eq!(summary.replies, 1);
        prop_assert_eq!(summary.distinct_authors, 2);
        prop_assert_eq!(summary.distinct_subjects, 1);

        for ev in log.evidence() {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }
    }

    #[test]
    fn claim_log_rejects_oversized_empty_duplicate_unknown_target_and_subject_mismatch(
        seed in any::<[u8; 32]>(),
        claim_id in any::<[u8; 32]>(),
        reply_id in any::<[u8; 32]>(),
        missing_id in any::<[u8; 32]>(),
        policy in any::<[u8; 32]>(),
        author in name_strategy(),
        subject_a in name_strategy(),
        subject_b in name_strategy(),
    ) {
        prop_assume!(claim_id != reply_id);
        prop_assume!(claim_id != missing_id);
        prop_assume!(subject_a != subject_b);

        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let mut reg = BindingRegistry::new();
        reg.bind(&author, vk).unwrap();

        let mut log = ClaimLog::new();

        let empty_stmt = sign_event(
            &make_body(claim_id, EventKind::Claim, author.clone(), vk, subject_a.clone(), None, Vec::new(), policy),
            &sk,
        );
        prop_assert_eq!(log.append(&reg, &empty_stmt.encode()), Err(ClaimError::EmptyStatement));

        let too_big = sign_event(
            &make_body(
                claim_id,
                EventKind::Claim,
                author.clone(),
                vk,
                subject_a.clone(),
                None,
                vec![b'a'; MAX_STATEMENT_BYTES + 1],
                policy,
            ),
            &sk,
        );
        prop_assert_eq!(
            log.append(&reg, &too_big.encode()),
            Err(ClaimError::StatementTooLarge {
                len: MAX_STATEMENT_BYTES + 1,
                max: MAX_STATEMENT_BYTES,
            })
        );

        let valid = sign_event(
            &make_body(claim_id, EventKind::Claim, author.clone(), vk, subject_a.clone(), None, b"ok".to_vec(), policy),
            &sk,
        );
        prop_assert_eq!(log.append(&reg, &valid.encode()), Ok(claim_id));
        prop_assert_eq!(
            log.append(&reg, &valid.encode()),
            Err(ClaimError::DuplicateId(claim_id))
        );

        let unknown_target = sign_event(
            &make_body(reply_id, EventKind::Reply, author.clone(), vk, subject_a.clone(), Some(missing_id), b"r".to_vec(), policy),
            &sk,
        );
        prop_assert_eq!(
            log.append(&reg, &unknown_target.encode()),
            Err(ClaimError::UnknownTarget(missing_id))
        );

        let wrong_subject = sign_event(
            &make_body(reply_id, EventKind::Reply, author, vk, subject_b.clone(), Some(claim_id), b"r".to_vec(), policy),
            &sk,
        );
        prop_assert_eq!(
            log.append(&reg, &wrong_subject.encode()),
            Err(ClaimError::SubjectMismatch {
                target_subject: subject_a,
                reply_subject: subject_b,
            })
        );
    }

    #[test]
    fn claim_log_enforces_b05_binding_and_signature_integrity(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        policy in any::<[u8; 32]>(),
        author in name_strategy(),
        subject in name_strategy(),
        flip_idx in 0usize..64,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let ev = sign_event(
            &make_body(event_id, EventKind::Claim, author.clone(), vk, subject, None, b"evidence".to_vec(), policy),
            &sk,
        );

        let empty_reg = BindingRegistry::new();
        let mut log = ClaimLog::new();
        prop_assert!(matches!(
            log.append(&empty_reg, &ev.encode()),
            Err(ClaimError::Binding(_))
        ));
        prop_assert!(log.is_empty());

        let mut reg = BindingRegistry::new();
        reg.bind(&author, vk).unwrap();
        let mut tampered = ev;
        tampered.signature[flip_idx] ^= 0x01;
        prop_assert_eq!(
            log.append(&reg, &tampered.encode()),
            Err(ClaimError::Binding(BindingError::BadSignature))
        );
        prop_assert!(log.is_empty());
    }
}
