//! Property-based tests for `safety_review_queue` signed closures and moderator authority.

use ed25519_dalek::SigningKey;
use id_worlds::safety_review_queue::{
    ClosureDecision, MAX_CLOSURE_BYTES, MAX_CLOSURE_NOTE_BYTES, ModeratorAuthority, Moderators,
    QueueError, SignedClosure,
};
use proptest::prelude::*;

fn encode_lower_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn decision_strategy() -> impl Strategy<Value = ClosureDecision> {
    prop_oneof![
        Just(ClosureDecision::Actioned),
        Just(ClosureDecision::NoAction),
        Just(ClosureDecision::Duplicate),
    ]
}

fn valid_note_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![Just('\n'), Just('\t'), proptest::char::range(' ', '~'),],
        0..=256,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

fn disallowed_control_char() -> impl Strategy<Value = char> {
    prop_oneof![
        Just('\0'),
        Just('\x07'),
        Just('\x0b'),
        Just('\x1b'),
        Just('\x7f')
    ]
}

proptest! {
    #[test]
    fn signed_closure_round_trips_for_valid_inputs(
        key_seed in any::<[u8; 32]>(),
        report_bytes in any::<[u8; 32]>(),
        decision in decision_strategy(),
        note in valid_note_strategy(),
        decided_at_ms in any::<u64>(),
    ) {
        let signing_key = SigningKey::from_bytes(&key_seed);
        let expected_moderator = encode_lower_hex(&signing_key.verifying_key().to_bytes());
        let report_id = encode_lower_hex(&report_bytes);

        let signed_res = SignedClosure::sign(
            &report_id,
            decision,
            &note,
            decided_at_ms,
            &signing_key,
        );
        prop_assert!(signed_res.is_ok());

        if let Ok(signed) = signed_res {
            let verified_res = signed.verify();
            prop_assert!(verified_res.is_ok());
            if let Ok(closure) = verified_res {
                prop_assert_eq!(closure.moderator, expected_moderator);
                prop_assert_eq!(closure.report_id, report_id);
                prop_assert_eq!(closure.decision, decision);
                prop_assert_eq!(closure.note, note);
                prop_assert_eq!(closure.decided_at_ms, decided_at_ms);
            }
        }
    }

    #[test]
    fn sign_rejects_invalid_report_id_and_disallowed_notes(
        key_seed in any::<[u8; 32]>(),
        report_bytes in any::<[u8; 32]>(),
        decision in decision_strategy(),
        ctrl in disallowed_control_char(),
        extra_bytes in 1_usize..64,
        decided_at_ms in any::<u64>(),
    ) {
        let signing_key = SigningKey::from_bytes(&key_seed);
        let valid_report_id = encode_lower_hex(&report_bytes);

        // Short report_id (62 hex chars instead of 64).
        let short_id = &valid_report_id[..62];
        let short_res = SignedClosure::sign(short_id, decision, "ok", decided_at_ms, &signing_key);
        prop_assert!(matches!(short_res, Err(QueueError::Malformed(_))));

        // Uppercase hex when at least one letter exists.
        let upper_id = valid_report_id.to_ascii_uppercase();
        if upper_id != valid_report_id {
            let upper_res =
                SignedClosure::sign(&upper_id, decision, "ok", decided_at_ms, &signing_key);
            prop_assert!(matches!(upper_res, Err(QueueError::Malformed(_))));
        }

        // Note containing disallowed ASCII control character.
        let bad_note = format!("prefix{ctrl}suffix");
        let ctrl_res =
            SignedClosure::sign(&valid_report_id, decision, &bad_note, decided_at_ms, &signing_key);
        prop_assert!(matches!(ctrl_res, Err(QueueError::Malformed(_))));

        // Oversized note (> MAX_CLOSURE_NOTE_BYTES).
        let oversized_note = "a".repeat(MAX_CLOSURE_NOTE_BYTES.saturating_add(extra_bytes));
        let size_res = SignedClosure::sign(
            &valid_report_id,
            decision,
            &oversized_note,
            decided_at_ms,
            &signing_key,
        );
        prop_assert!(matches!(size_res, Err(QueueError::Malformed(_))));
    }

    #[test]
    fn verify_rejects_tampered_signature_or_payload_and_oversized_closure(
        key_seed in any::<[u8; 32]>(),
        report_bytes in any::<[u8; 32]>(),
        decision in decision_strategy(),
        note in valid_note_strategy(),
        decided_at_ms in any::<u64>(),
        flip_idx in 0_usize..128,
    ) {
        let signing_key = SigningKey::from_bytes(&key_seed);
        let report_id = encode_lower_hex(&report_bytes);

        let signed_res = SignedClosure::sign(
            &report_id,
            decision,
            &note,
            decided_at_ms,
            &signing_key,
        );
        prop_assert!(signed_res.is_ok());

        if let Ok(signed) = signed_res {
            // Tamper with one hex nibble of the signature.
            let mut sig_bytes = signed.signature.clone().into_bytes();
            if let Some(slot) = sig_bytes.get_mut(flip_idx) {
                *slot = if *slot == b'0' { b'1' } else { b'0' };
            }
            if let Ok(bad_sig) = String::from_utf8(sig_bytes) {
                let tampered_sig = SignedClosure {
                    closure: signed.closure.clone(),
                    signature: bad_sig,
                };
                prop_assert!(matches!(tampered_sig.verify(), Err(QueueError::Signature)));
            }

            // Tamper with the closure JSON payload (whitespace suffix keeps JSON valid).
            let tampered_payload = SignedClosure {
                closure: format!("{} ", signed.closure),
                signature: signed.signature.clone(),
            };
            prop_assert!(matches!(
                tampered_payload.verify(),
                Err(QueueError::Signature | QueueError::Malformed(_))
            ));

            // Oversized closure payload must be rejected as Malformed.
            let oversized = SignedClosure {
                closure: " ".repeat(MAX_CLOSURE_BYTES.saturating_add(1)),
                signature: signed.signature,
            };
            prop_assert!(matches!(oversized.verify(), Err(QueueError::Malformed(_))));
        }
    }

    #[test]
    fn moderators_authority_matches_exact_lowercase_hex_keys(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
    ) {
        let key_a = SigningKey::from_bytes(&seed_a).verifying_key();
        let key_b = SigningKey::from_bytes(&seed_b).verifying_key();
        let hex_a = encode_lower_hex(&key_a.to_bytes());
        let hex_b = encode_lower_hex(&key_b.to_bytes());

        let authority = Moderators::new([key_a]);
        prop_assert!(authority.is_moderator(&hex_a));

        let upper_a = hex_a.to_ascii_uppercase();
        if upper_a != hex_a {
            prop_assert!(!authority.is_moderator(&upper_a));
        }

        if hex_b != hex_a {
            prop_assert!(!authority.is_moderator(&hex_b));
        }
    }
}
