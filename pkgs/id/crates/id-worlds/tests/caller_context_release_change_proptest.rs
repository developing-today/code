//! Property-based tests for `world_caller_context` and `world::release_change`.
//!
//! Producer Wave 55 (`20261226-060943`, `Refs #20785`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, KeyInit, Mac};
use id_worlds::world::{
    ActivationRecord, DowngradePlan, DowngradeRefusal, ReleaseChange, ReleaseId,
    classify_release_change, plan_downgrade,
};
use id_worlds::world_caller_context::{
    InvalidWorldCallerContext, VerifiedWorldCaller, WORLD_CALLER_CONTEXT_LIFETIME_SECONDS,
    WORLD_CALLER_CONTEXT_TYPE, WorldCallerContextVerifier, WorldCallerJurisdiction,
    WorldCallerVerifierConfigError,
};
use proptest::prelude::*;
use serde_json::json;
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

fn sign_token(key: &[u8], header: &serde_json::Value, claims: &serde_json::Value) -> String {
    let h = URL_SAFE_NO_PAD.encode(serde_json::to_vec(header).unwrap());
    let c = URL_SAFE_NO_PAD.encode(serde_json::to_vec(claims).unwrap());
    let input = format!("{h}.{c}");
    let mut mac = HmacSha256::new_from_slice(key).unwrap();
    mac.update(input.as_bytes());
    let sig = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
    format!("{input}.{sig}")
}

fn jurisdiction_strategy() -> impl Strategy<Value = WorldCallerJurisdiction> {
    prop_oneof![
        Just(WorldCallerJurisdiction::Us),
        Just(WorldCallerJurisdiction::Eu),
        Just(WorldCallerJurisdiction::Fedramp),
    ]
}

fn release_id_strategy() -> impl Strategy<Value = ReleaseId> {
    (
        "[a-z0-9_-]{1,12}",
        "[0-9a-f]{8,16}",
        "[0-9]{1,2}\\.[0-9]{1,2}\\.[0-9]{1,2}",
    )
        .prop_map(|(publisher, content_hash, display_version)| ReleaseId {
            publisher,
            content_hash,
            display_version,
        })
}

proptest! {
    #[test]
    fn caller_context_config_validation(
        short_len in 0usize..32,
        valid_len in 32usize..=64,
        ws_issuer in "[ \\t\\n]{0,6}",
        ws_audience in "[ \\t\\n]{0,6}",
    ) {
        let short_key = vec![0x5Au8; short_len];
        prop_assert_eq!(
            WorldCallerContextVerifier::new(&short_key, "iss", "aud").err(),
            Some(WorldCallerVerifierConfigError::SecretTooShort)
        );

        let valid_key = vec![0xA5u8; valid_len];
        prop_assert_eq!(
            WorldCallerContextVerifier::new(&valid_key, &ws_issuer, "aud").err(),
            Some(WorldCallerVerifierConfigError::EmptyIssuerOrAudience)
        );
        prop_assert_eq!(
            WorldCallerContextVerifier::new(&valid_key, "iss", &ws_audience).err(),
            Some(WorldCallerVerifierConfigError::EmptyIssuerOrAudience)
        );
        prop_assert!(WorldCallerContextVerifier::new(&valid_key, "iss", "aud").is_ok());
    }

    #[test]
    fn caller_context_hs256_window_binding_and_tamper_invariants(
        secret in proptest::collection::vec(any::<u8>(), 32..=64),
        binding_id in "[0-9a-f]{32}",
        jurisdiction in jurisdiction_strategy(),
        iat in 1_000u64..2_000_000_000,
        now_offset in -5i64..=35i64,
        tamper_sig in any::<bool>(),
    ) {
        let verifier =
            WorldCallerContextVerifier::new(&secret, "https://hosted.example", "world-svc")
                .unwrap();
        let exp = iat.saturating_add(WORLD_CALLER_CONTEXT_LIFETIME_SECONDS);
        let header = json!({
            "alg": "HS256",
            "typ": WORLD_CALLER_CONTEXT_TYPE,
        });
        let claims = json!({
            "iss": "https://hosted.example",
            "aud": "world-svc",
            "sub": binding_id,
            "jurisdiction": jurisdiction.as_str(),
            "iat": iat,
            "exp": exp,
        });
        let mut token = sign_token(&secret, &header, &claims);
        if tamper_sig {
            let last = token.pop().unwrap();
            let flipped = if last == 'A' { 'B' } else { 'A' };
            token.push(flipped);
        }

        let now = if now_offset < 0 {
            iat.saturating_sub(now_offset.unsigned_abs())
        } else {
            iat.saturating_add(now_offset as u64)
        };
        let res = verifier.verify(&token, now);
        let in_window = now >= iat && now < exp;
        if !tamper_sig && in_window {
            prop_assert_eq!(
                res,
                Ok(VerifiedWorldCaller {
                    binding_id,
                    jurisdiction,
                })
            );
        } else {
            prop_assert_eq!(res, Err(InvalidWorldCallerContext));
        }
    }

    #[test]
    fn caller_context_rejects_bad_lifetime_or_unknown_fields(
        secret in proptest::collection::vec(any::<u8>(), 32..=48),
        binding_id in "[0-9a-f]{32}",
        iat in 10_000u64..1_000_000,
        bad_delta in prop_oneof![0u64..30, 31u64..120],
    ) {
        let verifier =
            WorldCallerContextVerifier::new(&secret, "https://hosted.example", "world-svc")
                .unwrap();
        let header = json!({
            "alg": "HS256",
            "typ": WORLD_CALLER_CONTEXT_TYPE,
        });
        let bad_lifetime = json!({
            "iss": "https://hosted.example",
            "aud": "world-svc",
            "sub": binding_id,
            "jurisdiction": "us",
            "iat": iat,
            "exp": iat + bad_delta,
        });
        let tok1 = sign_token(&secret, &header, &bad_lifetime);
        prop_assert_eq!(verifier.verify(&tok1, iat), Err(InvalidWorldCallerContext));

        let extra_field = json!({
            "iss": "https://hosted.example",
            "aud": "world-svc",
            "sub": binding_id,
            "jurisdiction": "eu",
            "iat": iat,
            "exp": iat + WORLD_CALLER_CONTEXT_LIFETIME_SECONDS,
            "extra": true,
        });
        let tok2 = sign_token(&secret, &header, &extra_field);
        prop_assert_eq!(verifier.verify(&tok2, iat), Err(InvalidWorldCallerContext));
    }

    #[test]
    fn release_change_classification_precedence_and_serde(
        active in release_id_strategy(),
        proposed in release_id_strategy(),
    ) {
        let encoded = serde_json::to_string(&active).unwrap();
        let decoded: ReleaseId = serde_json::from_str(&encoded).unwrap();
        prop_assert_eq!(decoded, active.clone());

        let mut obj: serde_json::Value = serde_json::from_str(&encoded).unwrap();
        obj.as_object_mut()
            .unwrap()
            .insert("unknown".to_owned(), serde_json::json!(1));
        prop_assert!(serde_json::from_str::<ReleaseId>(&serde_json::to_string(&obj).unwrap()).is_err());

        let class = classify_release_change(&active, &proposed);
        if active.publisher != proposed.publisher {
            prop_assert_eq!(class, ReleaseChange::PublisherChanged);
        } else if active.content_hash == proposed.content_hash {
            prop_assert_eq!(class, ReleaseChange::SameArtifact);
        } else if active.display_version == proposed.display_version {
            prop_assert_eq!(class, ReleaseChange::NewArtifactSameVersion);
        } else {
            prop_assert_eq!(class, ReleaseChange::NewVersion);
        }
    }

    #[test]
    fn release_change_plan_downgrade_priority_and_refusals(
        active in release_id_strategy(),
        prior in release_id_strategy(),
        activated_at_seq in 0u64..10_000,
        current_seq in 0u64..20_000,
        prior_checkpoint_retained in any::<bool>(),
        reverse_migration in any::<bool>(),
    ) {
        let record_no_prior = ActivationRecord {
            active: active.clone(),
            prior: None,
            activated_at_seq,
            prior_checkpoint_retained,
        };
        prop_assert_eq!(
            plan_downgrade(&record_no_prior, &prior, current_seq, reverse_migration),
            Err(DowngradeRefusal::NoPrior)
        );

        let record = ActivationRecord {
            active,
            prior: Some(prior.clone()),
            activated_at_seq,
            prior_checkpoint_retained,
        };
        // Round-trip ActivationRecord.
        let rec_json = serde_json::to_string(&record).unwrap();
        let rec_back: ActivationRecord = serde_json::from_str(&rec_json).unwrap();
        prop_assert_eq!(rec_back, record.clone());

        // Display version change alone does not invalidate SameArtifact target.
        let mut target_same = prior.clone();
        target_same.display_version = "99.0.0-label".to_owned();
        let res = plan_downgrade(&record, &target_same, current_seq, reverse_migration);

        if current_seq < activated_at_seq {
            prop_assert_eq!(
                res,
                Err(DowngradeRefusal::JournalBehindActivation {
                    current: current_seq,
                    activated: activated_at_seq,
                })
            );
        } else {
            let since = current_seq - activated_at_seq;
            if since == 0 && prior_checkpoint_retained {
                prop_assert_eq!(
                    res,
                    Ok(DowngradePlan::RestoreCheckpoint {
                        checkpoint_seq: activated_at_seq,
                    })
                );
            } else if reverse_migration {
                prop_assert_eq!(
                    res,
                    Ok(DowngradePlan::ReverseMigrate {
                        carried_entries: since,
                    })
                );
            } else if prior_checkpoint_retained {
                prop_assert_eq!(
                    res,
                    Ok(DowngradePlan::RestoreCheckpointAndBranch {
                        checkpoint_seq: activated_at_seq,
                        branch_first_seq: activated_at_seq.saturating_add(1),
                        branch_last_seq: current_seq,
                    })
                );
            } else {
                prop_assert_eq!(res, Err(DowngradeRefusal::NoSafePath { stranded: since }));
            }
        }
    }
}
