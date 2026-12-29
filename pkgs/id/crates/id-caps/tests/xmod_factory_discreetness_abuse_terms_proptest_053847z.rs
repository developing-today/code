//! Cross-module property-based tests for `id_caps::factory_discreetness` and
//! `id_caps::abuse_terms`.
//!
//! Verifies that world abuse-rate policy validation and bucket projection
//! compose cleanly with Factory Discreetness closure proofs, check-ordering
//! precedence, and read-only `sense_key_projection` attenuation.
//!
//! Refs #4403, #25105.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::abuse_terms::{AbuseTerms, MAX_BURST, MAX_WINDOW_SECS, RateTerms};
use id_caps::factory_discreetness::{
    DiscreetnessRefusal, SenseKeyRefusal, sense_key_projection, verify_factory_discreetness,
};
use id_caps::used_caps::{PurityPartition, UsedCaps};
use id_caps::world_caps::{ImpurityKind, PurityLevel, WANTS_VERSION};
use proptest::prelude::*;

fn names(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn parse_certified(used: &[&str]) -> Result<UsedCaps, TestCaseError> {
    let used_json: Vec<String> = used.iter().map(|s| format!("\"{s}\"")).collect();
    let text = format!(
        "{{\"v\":{},\"subject\":\"worlds/proptest-factory\",\"used\":[{}],\"certified\":true,\"entry_points\":[\"main.init\",\"main.wants\"],\"scope\":\"whole-world\"}}",
        WANTS_VERSION,
        used_json.join(",")
    );
    match UsedCaps::parse_record(&text) {
        Ok((_subject, record)) => Ok(record),
        Err(err) => Err(TestCaseError::fail(format!(
            "parse_record failed for certified test fixture: {err}"
        ))),
    }
}

fn build_uncertified(used: &[&str], partial: bool) -> Result<UsedCaps, TestCaseError> {
    match UsedCaps::new(
        names(used),
        false,
        names(&["main.init"]),
        partial,
        BTreeSet::new(),
    ) {
        Ok(record) => Ok(record),
        Err(err) => Err(TestCaseError::fail(format!(
            "UsedCaps::new failed for uncertified fixture: {err}"
        ))),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn valid_abuse_terms_and_discreet_pure_ambient_closure_compose_cleanly(
        window_secs in 1_u32..=MAX_WINDOW_SECS,
        extra_burst in 0_u32..=MAX_BURST,
        include_ambient_read in any::<bool>(),
        extra_declared_count in 0_usize..=4_usize,
    ) {
        let burst = window_secs.saturating_add(extra_burst).min(MAX_BURST);
        let terms = AbuseTerms {
            chat: RateTerms::new(burst, window_secs),
        };
        prop_assert!(terms.validate().is_ok());

        let limits = terms.chat.bucket_limits();
        prop_assert_eq!(limits.frame_burst, u64::from(burst));
        prop_assert_eq!(limits.frames_per_sec, u64::from(burst) / u64::from(window_secs));
        prop_assert!(limits.frames_per_sec >= 1);
        prop_assert_eq!(limits.bytes_per_sec, 0);
        prop_assert_eq!(limits.byte_burst, 0);

        let policy = terms.chat_policy();
        prop_assert_eq!(policy.authorized, limits);
        prop_assert_eq!(policy.pre_authorization, limits);
        prop_assert_eq!(policy.max_connections_per_peer, usize::MAX);

        // Serde JSON round-trip preserves AbuseTerms exactly.
        let Ok(encoded) = serde_json::to_string(&terms) else {
            return Err(TestCaseError::fail("AbuseTerms serialization failed"));
        };
        let Ok(decoded) = serde_json::from_str::<AbuseTerms>(&encoded) else {
            return Err(TestCaseError::fail("AbuseTerms deserialization failed"));
        };
        prop_assert_eq!(decoded, terms);

        // Pure + optional ambient-read certified closure must pass both discreetness and sense-key projection.
        let used_slice: &[&str] = if include_ambient_read {
            &["layout.self", "fs.sandbox.read"]
        } else {
            &["layout.self"]
        };
        let used = parse_certified(used_slice)?;
        let mut declared = names(used_slice);
        for idx in 0..extra_declared_count {
            declared.insert(format!("extra.declared.{idx}"));
        }

        let Ok(proof) = verify_factory_discreetness(&used, &declared) else {
            return Err(TestCaseError::fail("pure + ambient-read closure must be discreet"));
        };
        prop_assert_eq!(&proof.used, used.used());
        prop_assert_eq!(&proof.declared, &declared);
        if include_ambient_read {
            prop_assert!(proof.ambient_reads.contains("fs.sandbox.read"));
        } else {
            prop_assert!(proof.ambient_reads.is_empty());
        }

        let partition = used.partition_by_purity();
        let Ok(projection) = sense_key_projection(&partition) else {
            return Err(TestCaseError::fail("discreet closure must project to a read-only sense key"));
        };
        prop_assert_eq!(projection.read_only, proof.used);
    }

    #[test]
    fn invalid_abuse_terms_and_uncertified_or_undeclared_closures_fail_closed(
        bad_kind in 0_u8..5_u8,
        delta in 1_u32..=1_000_u32,
        partial in any::<bool>(),
    ) {
        let bad_rate = match bad_kind {
            0 => RateTerms::new(0, 10),
            1 => RateTerms::new(50, 0),
            2 => RateTerms::new(MAX_BURST.saturating_add(delta), 10),
            3 => RateTerms::new(MAX_BURST, MAX_WINDOW_SECS.saturating_add(delta)),
            _ => {
                let w = delta.clamp(2, MAX_WINDOW_SECS);
                RateTerms::new(w - 1, w)
            }
        };
        let terms = AbuseTerms { chat: bad_rate };
        prop_assert!(terms.validate().is_err());

        // Uncertified scans must fail closed with UncertifiedScan even when capabilities
        // are undeclared and impure.
        let uncertified = build_uncertified(&["layout.self", "exec.python"], partial)?;
        let res = verify_factory_discreetness(&uncertified, &BTreeSet::new());
        prop_assert_eq!(res, Err(DiscreetnessRefusal::UncertifiedScan));

        // Certified closures with an undeclared capability must fail with UndeclaredUse
        // before impurity classification runs.
        let certified = parse_certified(&["layout.self", "fs.sandbox.read"])?;
        let res_undeclared = verify_factory_discreetness(&certified, &names(&["layout.self"]));
        prop_assert_eq!(
            res_undeclared,
            Err(DiscreetnessRefusal::UndeclaredUse {
                undeclared: names(&["fs.sandbox.read"]),
            })
        );
    }

    #[test]
    fn exfiltration_and_state_write_refusal_precedence_and_sense_key_attenuation(
        include_state_write in any::<bool>(),
        unknown_cap in "[a-z]{3,10}\\.[a-z]{3,10}",
    ) {
        // ExternalIo/CrossAppBridge takes precedence over StateWrite in verify_factory_discreetness.
        let used_caps: &[&str] = if include_state_write {
            &["layout.self", "http.fetch", "fs.sandbox.write"]
        } else {
            &["layout.self", "http.fetch"]
        };
        let used = parse_certified(used_caps)?;
        let declared = names(used_caps);
        let res = verify_factory_discreetness(&used, &declared);
        prop_assert!(
            matches!(
                res,
                Err(DiscreetnessRefusal::ExfiltrationReachable { ref capabilities })
                    if capabilities.contains("http.fetch")
            ),
            "expected ExfiltrationReachable refusal"
        );

        // StateWrite-only certified closure fails with StateWriteReachable.
        let sw_used = parse_certified(&["layout.self", "fs.sandbox.write"])?;
        let sw_res = verify_factory_discreetness(&sw_used, &names(&["layout.self", "fs.sandbox.write"]));
        prop_assert_eq!(
            sw_res,
            Err(DiscreetnessRefusal::StateWriteReachable {
                capabilities: names(&["fs.sandbox.write"]),
            })
        );

        // Sense-key projection rejects any non-AmbientRead impurity and any unmapped used_impure entry.
        let sw_partition = sw_used.partition_by_purity();
        prop_assert!(
            matches!(
                sense_key_projection(&sw_partition),
                Err(SenseKeyRefusal { kind: ImpurityKind::StateWrite, .. })
            ),
            "expected StateWrite sense-key refusal"
        );

        // Current PurityPartition shape: no `level` field; the derived
        // level lives in `derived_level`, and the old `Impure` maps to
        // UnscopedImpure.
        let unmapped_partition = PurityPartition {
            used_pure: names(&["layout.self"]),
            used_impure: names(&[unknown_cap.as_str()]),
            impurities: BTreeMap::new(),
            certified: false,
            certified_pure: false,
            derived_level: PurityLevel::UnscopedImpure,
        };
        prop_assert_eq!(
            sense_key_projection(&unmapped_partition),
            Err(SenseKeyRefusal {
                capability: unknown_cap,
                kind: ImpurityKind::Unknown,
            })
        );
    }
}
