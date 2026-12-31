//! Offline-replay adversarial tests for `id_events::attestation::v1::receipt`.
//!
//! Covers fail-closed `WitnessTerms` validation, duplicate-key / unknown-field
//! rejection during `Receipt` and `Closure` decoding, issuer-only signing
//! authority, version and agreement binding, and offline no-issuer agreements.

#![allow(clippy::expect_used)]

use id_events::attestation::v1::receipt::{
    CLOSURE_KIND, Closure, RECEIPT_KIND, Receipt, ReceiptEvent, TermsError, WitnessTerms,
    sign_closure, sign_receipt,
};
use id_events::attestation::v1::{V1SignError, VERSION};
use id_events::attestation::{GenesisAgreement, PlayerId, player_id};
use p2panda_core::{Hash, SigningKey};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn id(seed: u8) -> PlayerId {
    player_id(&key(seed))
}

fn valid_terms() -> WitnessTerms {
    WitnessTerms {
        fallback: Some(id(5)),
        fallback_delay_secs: 600,
        receipt_issuer: Some(id(6)),
        objection_cap_secs: 7200,
    }
}

fn sample_agreement(terms: Option<WitnessTerms>) -> GenesisAgreement {
    GenesisAgreement {
        game_id: "offline-replay-match".to_owned(),
        logic_hash: Hash::digest(b"logic-v1"),
        players: [id(1), id(2)],
        witness: Some(id(3)),
        objection_window_secs: 3600,
        witness_terms: terms,
    }
}

fn sample_receipt(agreement: &GenesisAgreement) -> Receipt {
    Receipt {
        version: VERSION,
        agreement: agreement.agreement_hash().expect("agreement hash"),
        subject: Hash::digest(b"claim-subject"),
        event: ReceiptEvent::Received { from: id(1) },
        at_secs: 1_700_000_010,
    }
}

fn sample_closure(agreement: &GenesisAgreement) -> Closure {
    Closure {
        version: VERSION,
        agreement: agreement.agreement_hash().expect("agreement hash"),
        decision: Hash::digest(b"witness-decision"),
        closed_at_secs: 1_700_009_000,
    }
}

#[test]
fn offline_replay_witness_terms_validate_rejects_all_seven_error_variants() {
    let base = sample_agreement(Some(valid_terms()));
    assert_eq!(WitnessTerms::of(&base).validate(&base), Ok(()));
    assert!(WitnessTerms::may_decide(&base, &id(3)));
    assert!(WitnessTerms::may_decide(&base, &id(5)));
    assert!(!WitnessTerms::may_decide(&base, &id(1)));
    assert!(!WitnessTerms::may_decide(&base, &id(2)));
    assert!(!WitnessTerms::may_decide(&base, &id(6)));
    assert!(!WitnessTerms::may_decide(&base, &id(9)));

    // 1. FallbackWithoutWitness
    let mut no_witness = sample_agreement(Some(valid_terms()));
    no_witness.witness = None;
    assert_eq!(
        WitnessTerms::of(&no_witness).validate(&no_witness),
        Err(TermsError::FallbackWithoutWitness)
    );

    // 2. FallbackIsWitness
    let mut fallback_eq_witness = sample_agreement(Some(valid_terms()));
    fallback_eq_witness
        .witness_terms
        .as_mut()
        .expect("terms")
        .fallback = fallback_eq_witness.witness;
    assert_eq!(
        WitnessTerms::of(&fallback_eq_witness).validate(&fallback_eq_witness),
        Err(TermsError::FallbackIsWitness)
    );

    // 3. PartyIsPlayer (fallback is player A; issuer is player B)
    let mut fallback_is_player = sample_agreement(Some(valid_terms()));
    fallback_is_player
        .witness_terms
        .as_mut()
        .expect("terms")
        .fallback = Some(fallback_is_player.players[0]);
    assert_eq!(
        WitnessTerms::of(&fallback_is_player).validate(&fallback_is_player),
        Err(TermsError::PartyIsPlayer)
    );

    let mut issuer_is_player = sample_agreement(Some(valid_terms()));
    issuer_is_player
        .witness_terms
        .as_mut()
        .expect("terms")
        .receipt_issuer = Some(issuer_is_player.players[1]);
    assert_eq!(
        WitnessTerms::of(&issuer_is_player).validate(&issuer_is_player),
        Err(TermsError::PartyIsPlayer)
    );

    // 4. ZeroFallbackDelay
    let mut zero_delay = sample_agreement(Some(valid_terms()));
    zero_delay
        .witness_terms
        .as_mut()
        .expect("terms")
        .fallback_delay_secs = 0;
    assert_eq!(
        WitnessTerms::of(&zero_delay).validate(&zero_delay),
        Err(TermsError::ZeroFallbackDelay)
    );

    // 5. FallbackWithoutIssuer
    let mut no_issuer = sample_agreement(Some(valid_terms()));
    no_issuer
        .witness_terms
        .as_mut()
        .expect("terms")
        .receipt_issuer = None;
    assert_eq!(
        WitnessTerms::of(&no_issuer).validate(&no_issuer),
        Err(TermsError::FallbackWithoutIssuer)
    );

    // 6. IssuerIsWitness (issuer equals primary witness or fallback witness)
    let mut issuer_is_primary = sample_agreement(Some(valid_terms()));
    issuer_is_primary
        .witness_terms
        .as_mut()
        .expect("terms")
        .receipt_issuer = issuer_is_primary.witness;
    assert_eq!(
        WitnessTerms::of(&issuer_is_primary).validate(&issuer_is_primary),
        Err(TermsError::IssuerIsWitness)
    );

    let mut issuer_is_fallback = sample_agreement(Some(valid_terms()));
    let fb = issuer_is_fallback
        .witness_terms
        .as_ref()
        .expect("terms")
        .fallback;
    issuer_is_fallback
        .witness_terms
        .as_mut()
        .expect("terms")
        .receipt_issuer = fb;
    assert_eq!(
        WitnessTerms::of(&issuer_is_fallback).validate(&issuer_is_fallback),
        Err(TermsError::IssuerIsWitness)
    );

    // 7. CapTooShort (0 and strictly less than objection_window_secs)
    for bad_cap in [0_u64, 3599_u64] {
        let mut short_cap = sample_agreement(Some(valid_terms()));
        short_cap
            .witness_terms
            .as_mut()
            .expect("terms")
            .objection_cap_secs = bad_cap;
        assert_eq!(
            WitnessTerms::of(&short_cap).validate(&short_cap),
            Err(TermsError::CapTooShort)
        );
    }

    // Boundary: objection_cap_secs == objection_window_secs is accepted.
    let mut exact_cap = sample_agreement(Some(valid_terms()));
    exact_cap
        .witness_terms
        .as_mut()
        .expect("terms")
        .objection_cap_secs = exact_cap.objection_window_secs;
    assert_eq!(WitnessTerms::of(&exact_cap).validate(&exact_cap), Ok(()));
}

#[test]
fn offline_replay_receipt_and_closure_reject_duplicate_keys_and_unknown_fields() {
    let agreement = sample_agreement(Some(valid_terms()));
    let receipt = Receipt {
        version: VERSION,
        agreement: agreement.agreement_hash().expect("agreement hash"),
        subject: Hash::digest(b"served-notice"),
        event: ReceiptEvent::Served { to: id(2) },
        at_secs: 42,
    };
    let receipt_bytes = receipt.body().expect("serialize receipt");
    assert_eq!(
        Receipt::from_body(&receipt_bytes).expect("round-trip receipt"),
        receipt
    );

    let receipt_str = String::from_utf8(receipt_bytes).expect("utf8 receipt");
    // Literal duplicate key injection
    let dup_receipt = receipt_str.replacen(r#""at_secs":42"#, r#""at_secs":42,"at_secs":99"#, 1);
    assert!(Receipt::from_body(dup_receipt.as_bytes()).is_err());

    // Unicode-escaped duplicate key injection (\u0061 == 'a')
    let esc_dup_receipt =
        receipt_str.replacen(r#""at_secs":42"#, r#""at_secs":42,"\u0061t_secs":99"#, 1);
    assert!(Receipt::from_body(esc_dup_receipt.as_bytes()).is_err());

    // Unknown top-level field on Receipt
    let extra_receipt = receipt_str.replacen(r#""at_secs":42"#, r#""at_secs":42,"extra":true"#, 1);
    assert!(Receipt::from_body(extra_receipt.as_bytes()).is_err());

    // Unknown field inside nested ReceiptEvent
    let extra_event = receipt_str.replacen(r#""kind":"served""#, r#""kind":"served","rogue":1"#, 1);
    assert!(Receipt::from_body(extra_event.as_bytes()).is_err());

    // Closure round-trip, duplicate key, escaped duplicate key, and unknown field
    let closure = sample_closure(&agreement);
    let closure_bytes = closure.body().expect("serialize closure");
    assert_eq!(
        Closure::from_body(&closure_bytes).expect("round-trip closure"),
        closure
    );
    let closure_str = String::from_utf8(closure_bytes).expect("utf8 closure");

    let dup_closure = closure_str.replacen(
        r#""closed_at_secs":1700009000"#,
        r#""closed_at_secs":1700009000,"closed_at_secs":1"#,
        1,
    );
    assert!(Closure::from_body(dup_closure.as_bytes()).is_err());

    let esc_dup_closure =
        closure_str.replacen(r#""version":1"#, r#""version":1,"\u0076ersion":1"#, 1);
    assert!(Closure::from_body(esc_dup_closure.as_bytes()).is_err());

    let extra_closure =
        closure_str.replacen(r#""version":1"#, r#""version":1,"injected":"value""#, 1);
    assert!(Closure::from_body(extra_closure.as_bytes()).is_err());

    // Unknown field in WitnessTerms
    let terms_json = serde_json::to_string(&valid_terms()).expect("serialize terms");
    let extra_terms = terms_json.replacen('}', r#","rogue_term":1}"#, 1);
    assert!(serde_json::from_str::<WitnessTerms>(&extra_terms).is_err());
}

#[test]
fn offline_replay_sign_receipt_and_closure_enforce_issuer_only_authority() {
    let agreement = sample_agreement(Some(valid_terms()));
    let receipt = sample_receipt(&agreement);
    let closure = sample_closure(&agreement);

    // Only key(6) (the named receipt_issuer) may sign.
    let signed_receipt =
        sign_receipt(&key(6), 0, None, &agreement, &receipt, Vec::new()).expect("issuer receipt");
    assert_eq!(signed_receipt.header.extensions.kind, RECEIPT_KIND);

    // Sequence 1 must name the author's previous event as its
    // backlink on main (chain::sign MissingBacklink rule).
    let signed_closure = sign_closure(
        &key(6),
        1,
        Some(signed_receipt.id),
        &agreement,
        &closure,
        Vec::new(),
    )
    .expect("issuer closure");
    assert_eq!(signed_closure.header.extensions.kind, CLOSURE_KIND);

    // Seated players (1, 2), primary witness (3), fallback witness (5), and outsider (9) are rejected.
    for unauthorized_seed in [1_u8, 2, 3, 5, 9] {
        assert!(matches!(
            sign_receipt(
                &key(unauthorized_seed),
                0,
                None,
                &agreement,
                &receipt,
                Vec::new()
            ),
            Err(V1SignError::NotReceiptIssuer)
        ));
        assert!(matches!(
            sign_closure(
                &key(unauthorized_seed),
                0,
                None,
                &agreement,
                &closure,
                Vec::new()
            ),
            Err(V1SignError::NotReceiptIssuer)
        ));
    }

    // Invalid WitnessTerms fail closed before signature creation even for the named issuer.
    let mut bad_terms_agreement = sample_agreement(Some(valid_terms()));
    bad_terms_agreement
        .witness_terms
        .as_mut()
        .expect("terms")
        .fallback_delay_secs = 0;
    let bad_receipt = sample_receipt(&bad_terms_agreement);
    let bad_closure = sample_closure(&bad_terms_agreement);
    assert!(matches!(
        sign_receipt(
            &key(6),
            0,
            None,
            &bad_terms_agreement,
            &bad_receipt,
            Vec::new()
        ),
        Err(V1SignError::InvalidTerms(TermsError::ZeroFallbackDelay))
    ));
    assert!(matches!(
        sign_closure(
            &key(6),
            0,
            None,
            &bad_terms_agreement,
            &bad_closure,
            Vec::new()
        ),
        Err(V1SignError::InvalidTerms(TermsError::ZeroFallbackDelay))
    ));
}

#[test]
fn offline_replay_sign_receipt_and_closure_reject_wrong_version_and_wrong_agreement() {
    let agreement = sample_agreement(Some(valid_terms()));
    let mut wrong_ver_receipt = sample_receipt(&agreement);
    wrong_ver_receipt.version = VERSION + 1;
    assert!(matches!(
        sign_receipt(&key(6), 0, None, &agreement, &wrong_ver_receipt, Vec::new()),
        Err(V1SignError::WrongAgreement)
    ));

    let mut zero_ver_receipt = sample_receipt(&agreement);
    zero_ver_receipt.version = 0;
    assert!(matches!(
        sign_receipt(&key(6), 0, None, &agreement, &zero_ver_receipt, Vec::new()),
        Err(V1SignError::WrongAgreement)
    ));

    let mut wrong_hash_receipt = sample_receipt(&agreement);
    wrong_hash_receipt.agreement = Hash::digest(b"cross-match-replay-agreement");
    assert!(matches!(
        sign_receipt(
            &key(6),
            0,
            None,
            &agreement,
            &wrong_hash_receipt,
            Vec::new()
        ),
        Err(V1SignError::WrongAgreement)
    ));

    let mut wrong_ver_closure = sample_closure(&agreement);
    wrong_ver_closure.version = VERSION + 1;
    assert!(matches!(
        sign_closure(&key(6), 0, None, &agreement, &wrong_ver_closure, Vec::new()),
        Err(V1SignError::WrongAgreement)
    ));

    let mut wrong_hash_closure = sample_closure(&agreement);
    wrong_hash_closure.agreement = Hash::digest(b"cross-match-replay-closure");
    assert!(matches!(
        sign_closure(
            &key(6),
            0,
            None,
            &agreement,
            &wrong_hash_closure,
            Vec::new()
        ),
        Err(V1SignError::WrongAgreement)
    ));
}

#[test]
fn offline_replay_agreement_without_issuer_forbids_fallback_and_blocks_receipts() {
    let offline_agreement = sample_agreement(None);
    let terms = WitnessTerms::of(&offline_agreement);
    assert_eq!(terms, WitnessTerms::default());
    assert_eq!(terms.validate(&offline_agreement), Ok(()));

    // Only the primary witness may decide when witness_terms is None.
    assert!(WitnessTerms::may_decide(&offline_agreement, &id(3)));
    for seed in [1_u8, 2, 5, 6, 9] {
        assert!(!WitnessTerms::may_decide(&offline_agreement, &id(seed)));
    }

    // No key may sign receipts or closures when no receipt_issuer is configured.
    let receipt = sample_receipt(&offline_agreement);
    let closure = sample_closure(&offline_agreement);
    for seed in [1_u8, 2, 3, 5, 6, 9] {
        assert!(matches!(
            sign_receipt(
                &key(seed),
                0,
                None,
                &offline_agreement,
                &receipt,
                Vec::new()
            ),
            Err(V1SignError::NotReceiptIssuer)
        ));
        assert!(matches!(
            sign_closure(
                &key(seed),
                0,
                None,
                &offline_agreement,
                &closure,
                Vec::new()
            ),
            Err(V1SignError::NotReceiptIssuer)
        ));
    }
}
