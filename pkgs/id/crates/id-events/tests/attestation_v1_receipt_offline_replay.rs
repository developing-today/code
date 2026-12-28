//! Offline-replay verification tests for `id_events::attestation::v1::receipt`.
//!
//! Covers `WitnessTerms::validate` role-separation and timer invariants,
//! canonical JSON round-trips with duplicate-key and unknown-field rejection
//! for `Receipt` and `Closure`, and issuer-bound signing via `sign_receipt`
//! and `sign_closure`.

use id_events::attestation::v1::receipt::{
    CLOSURE_KIND, Closure, RECEIPT_KIND, Receipt, ReceiptEvent, TermsError, WitnessTerms,
    sign_closure, sign_receipt,
};
use id_events::attestation::v1::{V1SignError, VERSION};
use id_events::attestation::{GenesisAgreement, PlayerId, player_id};
use p2panda_core::{Hash, SigningKey};

fn key_from_seed(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn digest(label: &str) -> Hash {
    Hash::digest(label.as_bytes())
}

fn make_agreement(
    player_a: PlayerId,
    player_b: PlayerId,
    witness: Option<PlayerId>,
    terms: Option<WitnessTerms>,
) -> GenesisAgreement {
    GenesisAgreement {
        game_id: "offline-replay-match".to_owned(),
        logic_hash: digest("logic-v1"),
        players: [player_a, player_b],
        witness,
        objection_window_secs: 3600,
        witness_terms: terms,
    }
}

#[test]
fn witness_terms_validate_enforces_role_separation_and_window_bounds() {
    let a = player_id(&key_from_seed(1));
    let b = player_id(&key_from_seed(2));
    let w = player_id(&key_from_seed(3));
    let fb = player_id(&key_from_seed(4));
    let issuer = player_id(&key_from_seed(5));

    let valid = WitnessTerms {
        fallback: Some(fb),
        fallback_delay_secs: 600,
        receipt_issuer: Some(issuer),
        objection_cap_secs: 7200,
    };
    let ag = make_agreement(a, b, Some(w), Some(valid.clone()));
    assert_eq!(valid.validate(&ag), Ok(()));
    assert!(WitnessTerms::may_decide(&ag, &w));
    assert!(WitnessTerms::may_decide(&ag, &fb));
    assert!(!WitnessTerms::may_decide(&ag, &issuer));
    assert!(!WitnessTerms::may_decide(&ag, &a));

    // Fallback without primary witness fails closed.
    let no_primary = make_agreement(a, b, None, Some(valid.clone()));
    assert_eq!(
        valid.validate(&no_primary),
        Err(TermsError::FallbackWithoutWitness)
    );

    // Fallback equal to primary witness fails closed.
    let mut same_as_primary = valid.clone();
    same_as_primary.fallback = Some(w);
    assert_eq!(
        same_as_primary.validate(&ag),
        Err(TermsError::FallbackIsWitness)
    );

    // Fallback or receipt issuer cannot be a seated player.
    let mut fallback_player = valid.clone();
    fallback_player.fallback = Some(a);
    assert_eq!(
        fallback_player.validate(&ag),
        Err(TermsError::PartyIsPlayer)
    );

    let mut issuer_player = valid.clone();
    issuer_player.receipt_issuer = Some(b);
    assert_eq!(issuer_player.validate(&ag), Err(TermsError::PartyIsPlayer));

    // Fallback requires positive delay and an independent receipt issuer.
    let mut zero_delay = valid.clone();
    zero_delay.fallback_delay_secs = 0;
    assert_eq!(zero_delay.validate(&ag), Err(TermsError::ZeroFallbackDelay));

    let mut no_issuer = valid.clone();
    no_issuer.receipt_issuer = None;
    assert_eq!(
        no_issuer.validate(&ag),
        Err(TermsError::FallbackWithoutIssuer)
    );

    // Receipt issuer cannot be primary or fallback witness.
    let mut issuer_is_witness = valid.clone();
    issuer_is_witness.receipt_issuer = Some(w);
    assert_eq!(
        issuer_is_witness.validate(&ag),
        Err(TermsError::IssuerIsWitness)
    );

    // Objection cap must be at least agreement.objection_window_secs.
    let mut short_cap = valid;
    short_cap.objection_cap_secs = 3599;
    assert_eq!(short_cap.validate(&ag), Err(TermsError::CapTooShort));
}

#[test]
fn receipt_and_closure_reject_duplicate_json_keys_and_unknown_fields()
-> Result<(), Box<dyn std::error::Error>> {
    let receipt = Receipt {
        version: VERSION,
        agreement: digest("ag-1"),
        subject: digest("claim-1"),
        event: ReceiptEvent::Received { from: [0x11; 32] },
        at_secs: 1_700_000_000,
    };
    let encoded = receipt.body()?;
    let decoded = Receipt::from_body(&encoded)?;
    assert_eq!(decoded, receipt);

    // Injecting an unknown field must fail closed.
    let mut with_unknown = String::from_utf8(encoded.clone())?;
    with_unknown.pop();
    with_unknown.push_str(r#","extra":1}"#);
    assert!(Receipt::from_body(with_unknown.as_bytes()).is_err());

    // Injecting a duplicate `at_secs` key must fail closed.
    let mut with_dup = String::from_utf8(encoded)?;
    with_dup.pop();
    with_dup.push_str(r#","at_secs":1}"#);
    assert!(Receipt::from_body(with_dup.as_bytes()).is_err());

    let closure = Closure {
        version: VERSION,
        agreement: digest("ag-1"),
        decision: digest("decision-1"),
        closed_at_secs: 1_700_003_600,
    };
    let closure_bytes = closure.body()?;
    let decoded_closure = Closure::from_body(&closure_bytes)?;
    assert_eq!(decoded_closure, closure);

    let mut dup_closure = String::from_utf8(closure_bytes)?;
    dup_closure.pop();
    dup_closure.push_str(r#","closed_at_secs":0}"#);
    assert!(Closure::from_body(dup_closure.as_bytes()).is_err());
    Ok(())
}

#[test]
fn sign_receipt_and_sign_closure_enforce_issuer_identity_version_and_agreement_binding()
-> Result<(), Box<dyn std::error::Error>> {
    let key_a = key_from_seed(11);
    let key_b = key_from_seed(12);
    let key_w = key_from_seed(13);
    let key_fb = key_from_seed(14);
    let key_issuer = key_from_seed(15);

    let terms = WitnessTerms {
        fallback: Some(player_id(&key_fb)),
        fallback_delay_secs: 300,
        receipt_issuer: Some(player_id(&key_issuer)),
        objection_cap_secs: 7200,
    };
    let ag = make_agreement(
        player_id(&key_a),
        player_id(&key_b),
        Some(player_id(&key_w)),
        Some(terms),
    );
    let ag_hash = ag.agreement_hash()?;

    let receipt = Receipt {
        version: VERSION,
        agreement: ag_hash,
        subject: digest("claim-a"),
        event: ReceiptEvent::Served {
            to: player_id(&key_b),
        },
        at_secs: 1_700_000_500,
    };
    let event = sign_receipt(&key_issuer, 0, None, &ag, &receipt, Vec::new())?;
    assert_eq!(event.header.extensions.kind, RECEIPT_KIND);

    // Witness or player cannot impersonate the receipt issuer.
    assert!(matches!(
        sign_receipt(&key_w, 0, None, &ag, &receipt, Vec::new()),
        Err(V1SignError::NotReceiptIssuer)
    ));
    assert!(matches!(
        sign_receipt(&key_a, 0, None, &ag, &receipt, Vec::new()),
        Err(V1SignError::NotReceiptIssuer)
    ));

    // Wrong agreement hash or wrong wire version fails closed.
    let mut wrong_ag = receipt.clone();
    wrong_ag.agreement = digest("other-agreement");
    assert!(matches!(
        sign_receipt(&key_issuer, 0, None, &ag, &wrong_ag, Vec::new()),
        Err(V1SignError::WrongAgreement)
    ));

    let mut wrong_ver = receipt;
    wrong_ver.version = VERSION.saturating_add(1);
    assert!(matches!(
        sign_receipt(&key_issuer, 0, None, &ag, &wrong_ver, Vec::new()),
        Err(V1SignError::WrongAgreement)
    ));

    let closure = Closure {
        version: VERSION,
        agreement: ag_hash,
        decision: digest("decision-w"),
        closed_at_secs: 1_700_004_100,
    };
    let closure_event = sign_closure(&key_issuer, 1, Some(event.id), &ag, &closure, Vec::new())?;
    assert_eq!(closure_event.header.extensions.kind, CLOSURE_KIND);
    assert!(matches!(
        sign_closure(&key_w, 0, None, &ag, &closure, Vec::new()),
        Err(V1SignError::NotReceiptIssuer)
    ));
    Ok(())
}

#[test]
fn witness_terms_offline_defaults_accept_dangling_timers_characterization() {
    let a = player_id(&key_from_seed(21));
    let b = player_id(&key_from_seed(22));
    let w = player_id(&key_from_seed(23));
    let dangling = WitnessTerms {
        fallback: None,
        fallback_delay_secs: 999,
        receipt_issuer: None,
        objection_cap_secs: 999,
    };
    let ag = make_agreement(a, b, Some(w), Some(dangling.clone()));
    // Current behavior: non-zero delay/cap without fallback/issuer passes validate().
    assert_eq!(dangling.validate(&ag), Ok(()));
}
