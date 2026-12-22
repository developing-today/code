//! Cross-module property-based invariants across federation slices
//! B27 (`b27_claim_log`) and B28 (`b28_takeover_response`).
//!
//! Refs #10231, #10232, #9106, #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[allow(dead_code)]
#[path = "../src/federation/slices/b01_key_lifecycle.rs"]
mod b01_key_lifecycle;

#[allow(dead_code)]
#[path = "../src/federation/slices/b02_key_revocation.rs"]
mod b02_key_revocation;

#[allow(dead_code)]
#[path = "../src/federation/slices/b05_signer_binding.rs"]
mod b05_signer_binding;

#[allow(dead_code)]
#[path = "../src/federation/slices/b27_claim_log.rs"]
mod b27_claim_log;

#[allow(dead_code)]
#[path = "../src/federation/slices/b28_takeover_response.rs"]
mod b28_takeover_response;

use std::collections::BTreeSet;

use b02_key_revocation::{HistoricalValidity, RevalidationEvidence};
use b05_signer_binding::BindingRegistry;
use b27_claim_log::{
    ClaimError, ClaimLog, EventBody, EventKind, MAX_STATEMENT_BYTES, SignedEvent, sign_event,
};
use b28_takeover_response::{
    Cause, Declaration, IncidentKind, Refusal, TakeoverError, TakeoverResponder, Window,
};
use ed25519_dalek::SigningKey;
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// A signed B27 claim and subject reply round-trip losslessly, never alter
    /// reputation scores directly (`alters_reputation_score() == false`,
    /// `reputation_delta() == 0`), and when an operator declares a B28
    /// takeover incident based on that dispute, revocation is immediate and
    /// blast-radius windowing strictly partitions Prior vs. Suspect records.
    #[test]
    fn b27_claim_evidence_to_b28_takeover_and_blast_radius(
        accuser_seed in 1u8..=80u8,
        subject_seed in 81u8..=160u8,
        statement in prop::collection::vec(1u8..=126u8, 1..=64),
        reply_stmt in prop::collection::vec(1u8..=126u8, 1..=64),
        prior_t in 10u64..100u64,
        suspect_offset in 1u64..50u64,
        detect_offset in 1u64..50u64,
        use_undetermined in any::<bool>(),
    ) {
        let accuser_sk = signing_key(accuser_seed);
        let accuser_vk = accuser_sk.verifying_key().to_bytes();
        let subject_sk = signing_key(subject_seed);
        let subject_vk = subject_sk.verifying_key().to_bytes();
        let accuser_id = format!("observer-{accuser_seed}");
        let subject_id = format!("server-{subject_seed}");

        let mut bindings = BindingRegistry::new();
        bindings.bind(&accuser_id, accuser_vk).expect("bind accuser");
        bindings.bind(&subject_id, subject_vk).expect("bind subject");

        // 1. Record B27 claim + subject reply and verify evidence-only invariants.
        let claim_id = [accuser_seed; 32];
        let reply_id = [subject_seed; 32];
        let claim_body = EventBody {
            event_id: claim_id,
            kind: EventKind::Claim,
            author: accuser_id.clone(),
            author_key: accuser_vk,
            subject: subject_id.clone(),
            in_reply_to: None,
            statement: statement.clone(),
            issued_at: prior_t,
            policy_digest: [0x11; 32],
            expires_at: prior_t + 1_000,
        };
        let signed_claim = sign_event(&claim_body, &accuser_sk);
        let claim_wire = signed_claim.encode();
        prop_assert_eq!(SignedEvent::decode(&claim_wire), Ok(signed_claim.clone()));

        let mut log = ClaimLog::new();
        prop_assert_eq!(log.append(&bindings, &claim_wire), Ok(claim_id));
        prop_assert_eq!(
            log.append(&bindings, &claim_wire),
            Err(ClaimError::DuplicateId(claim_id))
        );

        let reply_body = EventBody {
            event_id: reply_id,
            kind: EventKind::Reply,
            author: subject_id.clone(),
            author_key: subject_vk,
            subject: subject_id.clone(),
            in_reply_to: Some(claim_id),
            statement: reply_stmt,
            issued_at: prior_t + 1,
            policy_digest: [0x11; 32],
            expires_at: prior_t + 1_000,
        };
        let reply_wire = sign_event(&reply_body, &subject_sk).encode();
        prop_assert_eq!(log.append(&bindings, &reply_wire), Ok(reply_id));
        prop_assert_eq!(log.len(), 2);

        for ev in log.evidence() {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }

        // 2. Operator responds in B28: enroll server, admit one Prior and one Suspect record.
        let suspected_from = prior_t + suspect_offset;
        let detected_at = suspected_from + detect_offset;

        let mut responder = TakeoverResponder::new();
        responder.enroll_server(&subject_id, subject_vk, 1).expect("enroll");
        responder
            .admit("rec-prior", [1u8; 32], subject_vk, &subject_id, prior_t, None, claim_wire.clone())
            .expect("admit prior");
        responder
            .admit("rec-suspect", [2u8; 32], subject_vk, &subject_id, suspected_from, None, reply_wire)
            .expect("admit suspect");

        let kind = if use_undetermined {
            IncidentKind::Undetermined
        } else {
            IncidentKind::ServerTakeover
        };
        let blast = responder
            .declare(
                Declaration {
                    incident_id: format!("inc-{accuser_seed}-{subject_seed}"),
                    server: subject_id.clone(),
                    kind,
                    suspected_from,
                },
                detected_at,
            )
            .expect("declare incident");

        prop_assert!(blast.cause.server_hostile());
        prop_assert_eq!(
            blast.cause,
            if use_undetermined {
                Cause::Indeterminate
            } else {
                Cause::ServerTakeover
            }
        );

        let prior_set = blast.in_window(Window::Prior);
        let suspect_set = blast.in_window(Window::Suspect);
        prop_assert!(prior_set.contains("rec-prior"));
        prop_assert!(!prior_set.contains("rec-suspect"));
        prop_assert!(suspect_set.contains("rec-suspect"));
        prop_assert!(!suspect_set.contains("rec-prior"));

        // Immediate refusal of any new data from the taken-over server/key.
        let dec = responder.decision(&subject_vk, &subject_id, detected_at);
        prop_assert!(matches!(
            dec,
            Err(Refusal::RevokedKey | Refusal::DisabledPeer | Refusal::HostileLineage)
        ));

        // A key from the hostile lineage cannot re-attest a quarantined record.
        let reval = responder.revalidate(
            "rec-suspect",
            &RevalidationEvidence::Reattested {
                key: subject_vk,
                proof: b"self-attest".to_vec(),
            },
            detected_at + 1,
        );
        prop_assert_eq!(reval, Err(TakeoverError::AttestingKeyInHostileLineage));
    }

    /// KeyCompromise (non-hostile server) revokes only the named leaked key,
    /// preserves a rotated replacement key, and rejects invalid B27 statement
    /// sizes above `MAX_STATEMENT_BYTES`.
    #[test]
    fn key_compromise_preserves_rotated_key_and_b27_enforces_statement_cap(
        old_seed in 1u8..=120u8,
        new_seed in 121u8..=240u8,
        extra_bytes in 1usize..=64usize,
    ) {
        let old_sk = signing_key(old_seed);
        let old_vk = old_sk.verifying_key().to_bytes();
        let new_sk = signing_key(new_seed);
        let new_vk = new_sk.verifying_key().to_bytes();
        let server = format!("honest-{old_seed}");

        // B27 statement cap enforcement.
        let mut bindings = BindingRegistry::new();
        bindings.bind(&server, old_vk).expect("bind");
        let oversized = EventBody {
            event_id: [old_seed; 32],
            kind: EventKind::Claim,
            author: server.clone(),
            author_key: old_vk,
            subject: "peer-other".to_owned(),
            in_reply_to: None,
            statement: vec![b'x'; MAX_STATEMENT_BYTES + extra_bytes],
            issued_at: 10,
            policy_digest: [0x22; 32],
            expires_at: 200,
        };
        let wire = sign_event(&oversized, &old_sk).encode();
        let mut log = ClaimLog::new();
        prop_assert_eq!(
            log.append(&bindings, &wire),
            Err(ClaimError::StatementTooLarge {
                len: MAX_STATEMENT_BYTES + extra_bytes,
                max: MAX_STATEMENT_BYTES,
            })
        );

        // B28 KeyCompromise revokes old_vk only; new_vk remains allowed.
        let mut responder = TakeoverResponder::new();
        responder.enroll_server(&server, old_vk, 1).expect("enroll");
        responder.rotate(&server, new_vk, 20, 10).expect("rotate");
        responder
            .admit("rec-old", [3u8; 32], old_vk, &server, 25, None, b"old".to_vec())
            .expect("admit old");
        responder
            .admit("rec-new", [4u8; 32], new_vk, &server, 25, None, b"new".to_vec())
            .expect("admit new");

        let mut leaked = BTreeSet::new();
        leaked.insert(old_vk);
        let blast = responder
            .declare(
                Declaration {
                    incident_id: format!("leak-{old_seed}"),
                    server: server.clone(),
                    kind: IncidentKind::KeyCompromise { keys: leaked },
                    suspected_from: 20,
                },
                30,
            )
            .expect("declare key compromise");

        prop_assert!(!blast.cause.server_hostile());
        prop_assert!(blast.records.contains_key("rec-old"));
        prop_assert!(!blast.records.contains_key("rec-new"));
        prop_assert_eq!(responder.decision(&old_vk, &server, 30), Err(Refusal::RevokedKey));
        prop_assert_eq!(responder.decision(&new_vk, &server, 30), Ok(()));
        prop_assert_eq!(
            responder.historical_validity("rec-new"),
            Some(HistoricalValidity::Valid)
        );
    }
}
