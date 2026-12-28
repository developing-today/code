//! Property-based tests for `platform_performance` and `agent_quota_ledger` invariants.
//!
//! Covers signed performance evidence verification, tamper detection, host/throughput
//! budget classification in `platform_performance`, and monotonic replenishment,
//! non-mutating `can_admit`/`spend_at`, rejoin spend preservation, and single-checkout
//! / stale-generation protection in `agent_quota_ledger`.

use ed25519_dalek::SigningKey;
use id_caps::agent_quota_ledger::{AgentQuotaLedger, QuotaLedgerStore};
use id_caps::declaration::ProviderIdentity;
use id_caps::mcp_policy::Quota;
use id_caps::platform_declaration::{SignedPlatformDeclaration, gemini_platform_declaration};
use id_caps::platform_performance::{
    PERFORMANCE_EVIDENCE_FORMAT_VERSION, PerformanceBudgetStatus, PerformanceEvidenceRefusal,
    PerformanceEvidenceStatus, PlatformPerformanceEvidence, SignedPlatformPerformanceEvidence,
    assess_update_budget, classify_performance_evidence,
};
use id_caps::role_config::{QuotaClass, Replenishment};
use proptest::prelude::*;

fn test_signing_key(seed_byte: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed_byte; 32])
}

fn test_declaration(key: &SigningKey) -> SignedPlatformDeclaration {
    SignedPlatformDeclaration::sign(
        gemini_platform_declaration(
            ProviderIdentity::from_verifying_key(&key.verifying_key()),
            1,
            1_700_000_000,
        ),
        key,
    )
}

fn sample_evidence(
    decl: &SignedPlatformDeclaration,
    min_ups: u64,
    host_profile: &str,
) -> PlatformPerformanceEvidence {
    PlatformPerformanceEvidence {
        format_version: PERFORMANCE_EVIDENCE_FORMAT_VERSION,
        base_declaration_digest: decl.declaration.digest(),
        guest: "roc-world-example".to_owned(),
        guest_version: "sha256:guest-v1".to_owned(),
        runtime: "roc-wasm".to_owned(),
        runtime_version: "1.0.0".to_owned(),
        fixture: "ecs-query".to_owned(),
        fixture_version: "1".to_owned(),
        fixture_digest: "a".repeat(64),
        entity_count: 1_000,
        update_count: 10_000,
        query_profile: vec!["pos.iter".to_owned()],
        component_access: vec!["pos:read".to_owned()],
        host_profile: host_profile.to_owned(),
        cpu_model: "Test CPU".to_owned(),
        cpu_cores: 4,
        memory_bytes: 8 * 1024 * 1024 * 1024,
        os_release: "linux-6.1".to_owned(),
        minimum_updates_per_second: min_ups,
        sample_count: 5,
        measurement_window_ms: 1_000,
    }
}

fn call_quota(calls: u64) -> Quota {
    Quota {
        frames: 0,
        tool_calls: calls,
        program_invocations: 0,
    }
}

fn quota_class(budget_calls: u64, every_secs: u64, amount: u64) -> QuotaClass {
    QuotaClass {
        budget: call_quota(budget_calls),
        replenishment: Some(Replenishment {
            every_secs,
            amount: call_quota(amount),
        }),
    }
}

proptest! {
    #[test]
    fn platform_performance_signing_and_budget_threshold_invariants(
        seed_byte in 1u8..=250u8,
        measured_ups in 1u64..=1_000_000u64,
        required_ups in 1u64..=1_000_000u64,
    ) {
        let key = test_signing_key(seed_byte);
        let decl = test_declaration(&key);

        // Absent evidence is always Unknown.
        prop_assert_eq!(
            classify_performance_evidence(&decl, None),
            Ok(PerformanceEvidenceStatus::Unknown)
        );
        prop_assert_eq!(
            assess_update_budget(&decl, None, "host-a", required_ups),
            PerformanceBudgetStatus::Unknown
        );

        let ev = sample_evidence(&decl, measured_ups, "host-a");
        let signed = SignedPlatformPerformanceEvidence::sign(ev, &key);
        prop_assert!(matches!(
            classify_performance_evidence(&decl, Some(&signed)),
            Ok(PerformanceEvidenceStatus::Verified(_))
        ));

        let status = assess_update_budget(&decl, Some(&signed), "host-a", required_ups);
        prop_assert_eq!(status.meets_budget(), measured_ups >= required_ups);

        // Wrong host profile fails closed.
        let wrong_host = assess_update_budget(&decl, Some(&signed), "host-other", required_ups);
        prop_assert!(matches!(
            wrong_host,
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::HostProfileMismatch { .. })
        ));

        // Zero required throughput fails closed.
        prop_assert_eq!(
            assess_update_budget(&decl, Some(&signed), "host-a", 0),
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::InvalidRequiredThroughput)
        );

        // Tampering with signed payload invalidates signature.
        let mut tampered = signed;
        tampered.evidence.minimum_updates_per_second = measured_ups.saturating_add(1);
        prop_assert_eq!(
            tampered.verify_for(&decl),
            Err(PerformanceEvidenceRefusal::BadSignature)
        );
    }

    #[test]
    fn agent_quota_ledger_can_admit_matches_charge_and_reopen_preserves_spend(
        budget in 1u64..=50u64,
        charge_a in 1u64..=25u64,
        charge_b in 1u64..=25u64,
        period in 10u64..=120u64,
        regain in 1u64..=10u64,
        elapsed in 0u64..=300u64,
    ) {
        let agent = [9u8; 32];
        let start = 1_000u64;
        let class = quota_class(budget, period, regain);
        let mut ledger = AgentQuotaLedger::open(agent, "w1", "scout", class.clone(), start);

        let qa = call_quota(charge_a);
        let can_a = ledger.can_admit(start, qa);
        let res_a = ledger.charge(start, qa);
        prop_assert_eq!(can_a, res_a.is_ok());

        let spend_before_reopen = ledger.spend_at(start);
        ledger.reopen("scout", class, start);
        prop_assert_eq!(ledger.spend_at(start), spend_before_reopen);

        // Moving clock forward never increases outstanding spend.
        let later = start.saturating_add(elapsed);
        let spend_later = ledger.spend_at(later);
        prop_assert!(spend_later.tool_calls <= spend_before_reopen.tool_calls);

        // can_admit predicts charge outcome without mutating state.
        let qb = call_quota(charge_b);
        let can_b = ledger.can_admit(later, qb);
        let res_b = ledger.charge(later, qb);
        prop_assert_eq!(can_b, res_b.is_ok());
    }
}

#[test]
fn quota_ledger_store_enforces_single_checkout_and_stale_generation_rejection() {
    let agent = [3u8; 32];
    let class = quota_class(5, 60, 1);
    let mut store = QuotaLedgerStore::new();

    let Ok(mut first) = store.open(agent, "world-x", "builder", class.clone(), 100) else {
        assert!(false, "initial store.open should succeed");
        return;
    };
    assert!(store.is_checked_out(&agent, "world-x"));
    assert!(store.open(agent, "world-x", "builder", class.clone(), 100).is_err());

    assert!(first.charge(101, call_quota(2)).is_ok());

    // Releasing forcefully invalidates the earlier handle's generation.
    let _ = store.release(&agent, "world-x");
    assert!(!store.is_checked_out(&agent, "world-x"));

    let Ok(second) = store.open(agent, "world-x", "builder", class, 102) else {
        assert!(false, "re-open after release should succeed");
        return;
    };
    // Stale first handle is rejected by close and cannot overwrite or clear second checkout.
    assert!(!store.close(first));
    assert!(store.is_checked_out(&agent, "world-x"));
    assert!(store.close(second));
    assert!(!store.is_checked_out(&agent, "world-x"));
}
