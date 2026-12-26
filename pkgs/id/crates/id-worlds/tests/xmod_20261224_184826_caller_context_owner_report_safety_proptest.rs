//! Cross-module property-based tests for `world_caller_context`,
//! `world_owner_report`, and `safety_transparency`.
//!
//! Refs #20785.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, KeyInit, Mac};
use id_worlds::safety_review_queue::ClosureLog;
use id_worlds::safety_transparency::{
    ReadAuthority, TransparencyAction, TransparencyError, ViewLimits, ViewRequest, WorldActor,
    action_hash, replay,
};
use id_worlds::world_caller_context::{
    InvalidWorldCallerContext, VerifiedWorldCaller, WORLD_CALLER_CONTEXT_LIFETIME_SECONDS,
    WORLD_CALLER_CONTEXT_TYPE, WorldCallerContextVerifier, WorldCallerJurisdiction,
    WorldCallerVerifierConfigError,
};
use id_worlds::world_owner_report::{
    OWNER_REPORT_SCHEMA_VERSION, PreflightShortfallAccumulator, PreflightShortfallError,
    PreflightShortfallKind, PreflightShortfallSample, aggregate_preflight_shortfalls,
};
use proptest::prelude::*;
use serde_json::json;
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

fn sign_hs256_token(
    key: &[u8],
    issuer: &str,
    audience: &str,
    binding_id: &str,
    jurisdiction: WorldCallerJurisdiction,
    iat: u64,
    exp: u64,
) -> Result<String, TestCaseError> {
    let header = json!({ "alg": "HS256", "typ": WORLD_CALLER_CONTEXT_TYPE });
    let claims = json!({
        "iss": issuer,
        "aud": audience,
        "sub": binding_id,
        "jurisdiction": jurisdiction.as_str(),
        "iat": iat,
        "exp": exp,
    });
    let header_bytes = serde_json::to_vec(&header)
        .map_err(|err| TestCaseError::fail(format!("header json failed: {err}")))?;
    let claims_bytes = serde_json::to_vec(&claims)
        .map_err(|err| TestCaseError::fail(format!("claims json failed: {err}")))?;
    let signing_input = format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(header_bytes),
        URL_SAFE_NO_PAD.encode(claims_bytes)
    );
    let mut mac = HmacSha256::new_from_slice(key)
        .map_err(|err| TestCaseError::fail(format!("hmac init failed: {err}")))?;
    mac.update(signing_input.as_bytes());
    let sig = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
    Ok(format!("{signing_input}.{sig}"))
}

fn jurisdiction_strategy() -> impl Strategy<Value = WorldCallerJurisdiction> {
    prop_oneof![
        Just(WorldCallerJurisdiction::Us),
        Just(WorldCallerJurisdiction::Eu),
        Just(WorldCallerJurisdiction::Fedramp),
    ]
}

fn shortfall_kind_strategy() -> impl Strategy<Value = PreflightShortfallKind> {
    prop_oneof![
        Just(PreflightShortfallKind::MissingCapability),
        Just(PreflightShortfallKind::IncompatibleProvider),
        Just(PreflightShortfallKind::InsufficientBudget),
    ]
}

struct DenyAllReaders;

impl ReadAuthority for DenyAllReaders {
    fn may_read(&self, _reader: &str) -> bool {
        false
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_caller_context_verifier_config_and_hs256_roundtrip(
        key in any::<[u8; 32]>(),
        wrong_key in any::<[u8; 32]>(),
        short_len in 0_usize..32,
        binding_bytes in any::<[u8; 16]>(),
        jurisdiction in jurisdiction_strategy(),
        now in 1_000_u64..2_000_000_000,
        offset in 0_u64..WORLD_CALLER_CONTEXT_LIFETIME_SECONDS,
    ) {
        prop_assume!(key != wrong_key);
        let issuer = "https://hosted.example";
        let audience = "world-service";

        let short_res = WorldCallerContextVerifier::new(&key[..short_len], issuer, audience);
        prop_assert!(matches!(short_res, Err(WorldCallerVerifierConfigError::SecretTooShort)));

        let blank_iss = WorldCallerContextVerifier::new(&key, "   ", audience);
        prop_assert!(matches!(blank_iss, Err(WorldCallerVerifierConfigError::EmptyIssuerOrAudience)));

        let verifier = WorldCallerContextVerifier::new(&key, issuer, audience)
            .map_err(|err| TestCaseError::fail(format!("verifier init failed: {err}")))?;

        let mut binding_id = String::with_capacity(32);
        for b in binding_bytes {
            use std::fmt::Write as _;
            let _ = write!(&mut binding_id, "{b:02x}");
        }

        let iat = now.saturating_sub(offset);
        let exp = iat.saturating_add(WORLD_CALLER_CONTEXT_LIFETIME_SECONDS);
        let token = sign_hs256_token(&key, issuer, audience, &binding_id, jurisdiction, iat, exp)?;

        let verified = verifier
            .verify(&token, now)
            .map_err(|err| TestCaseError::fail(format!("valid token rejected: {err}")))?;
        prop_assert_eq!(
            verified,
            VerifiedWorldCaller {
                binding_id: binding_id.clone(),
                jurisdiction,
            }
        );

        // Wrong key and expired timestamps must fail closed with InvalidWorldCallerContext.
        let wrong_verifier = WorldCallerContextVerifier::new(&wrong_key, issuer, audience)
            .map_err(|err| TestCaseError::fail(format!("wrong verifier init failed: {err}")))?;
        prop_assert_eq!(wrong_verifier.verify(&token, now), Err(InvalidWorldCallerContext));
        prop_assert_eq!(
            verifier.verify(&token, exp.saturating_add(1)),
            Err(InvalidWorldCallerContext)
        );
    }

    #[test]
    fn prop_owner_report_k_anonymity_suppression_and_dedup(
        raw_samples in prop::collection::vec((0_u8..12, shortfall_kind_strategy()), 0..48),
        threshold in 2_usize..6,
    ) {
        prop_assert_eq!(OWNER_REPORT_SCHEMA_VERSION, 1);

        let samples: Vec<PreflightShortfallSample> = raw_samples
            .iter()
            .map(|&(p, kind)| PreflightShortfallSample {
                participant: [p; 16],
                kind,
            })
            .collect();

        prop_assert_eq!(
            aggregate_preflight_shortfalls(&samples, 1, 100),
            Err(PreflightShortfallError::InvalidThreshold)
        );

        let cells = aggregate_preflight_shortfalls(&samples, threshold, samples.len().max(1))
            .map_err(|err| TestCaseError::fail(format!("aggregate failed: {err:?}")))?;

        let mut expected: BTreeMap<PreflightShortfallKind, BTreeSet<u8>> = BTreeMap::new();
        for &(p, kind) in &raw_samples {
            expected.entry(kind).or_default().insert(p);
        }

        for cell in &cells {
            prop_assert!(cell.participants >= threshold);
            let exp_count = expected.get(&cell.kind).map_or(0, BTreeSet::len);
            prop_assert_eq!(cell.participants, exp_count);
        }
        let expected_released = expected
            .values()
            .filter(|set| set.len() >= threshold)
            .count();
        prop_assert_eq!(cells.len(), expected_released);
    }

    #[test]
    fn prop_owner_report_budget_overflow_invalidates_entire_window(
        budget in 1_usize..16,
        kind in shortfall_kind_strategy(),
    ) {
        let mut acc = PreflightShortfallAccumulator::new(2, budget)
            .map_err(|err| TestCaseError::fail(format!("accumulator init failed: {err:?}")))?;

        for i in 0..budget {
            let key = [u8::try_from(i % 255).unwrap_or(0); 16];
            acc.observe(PreflightShortfallSample {
                participant: key,
                kind,
            })
            .map_err(|err| TestCaseError::fail(format!("within-budget observe failed: {err:?}")))?;
        }

        let overflow = acc.observe(PreflightShortfallSample {
            participant: [0xff; 16],
            kind,
        });
        prop_assert_eq!(overflow, Err(PreflightShortfallError::TooManySamples));
        prop_assert_eq!(acc.finish(), Err(PreflightShortfallError::TooManySamples));
    }

    #[test]
    fn prop_safety_transparency_action_hash_determinism_and_domain_binding(
        line_a in 1_u64..10_000,
        line_b in 1_u64..10_000,
        pid in 1_u64..10_000,
        mod_pid in 1_u64..10_000,
        at_ms in proptest::option::of(1_u64..1_000_000),
    ) {
        let act_admin = TransparencyAction::ParticipantRevoked {
            journal_line: line_a,
            participant_id: pid,
            by: WorldActor::Admin,
            at_ms,
        };
        let act_mod = TransparencyAction::ParticipantRevoked {
            journal_line: line_a,
            participant_id: pid,
            by: WorldActor::Moderator {
                participant_id: mod_pid,
            },
            at_ms,
        };
        let h_admin_1 = action_hash(&act_admin);
        let h_admin_2 = action_hash(&act_admin);
        prop_assert_eq!(&h_admin_1, &h_admin_2);
        prop_assert_eq!(h_admin_1.len(), 64);
        prop_assert_ne!(&h_admin_1, &action_hash(&act_mod));

        if line_a != line_b {
            let act_other_line = TransparencyAction::ParticipantRevoked {
                journal_line: line_b,
                participant_id: pid,
                by: WorldActor::Admin,
                at_ms,
            };
            prop_assert_ne!(h_admin_1, action_hash(&act_other_line));
        }

        let closures = ClosureLog::new();
        let req = ViewRequest {
            world_id: "world-audit",
            reader: "unauthorized-reader",
            limits: ViewLimits::default(),
        };
        let res = replay(Cursor::new(b""), &closures, &req, &DenyAllReaders);
        prop_assert!(matches!(res, Err(TransparencyError::NotAuthorized)), "assertion failed");
    }
}
