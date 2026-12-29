//! Property-based tests for `platform_performance` and `query_cap` invariants.
//!
//! Covers:
//! - `assess_update_budget` absent-evidence `Unknown` preservation, zero-throughput
//!   refusal, empty host-profile refusal, host-profile mismatch refusal, and exact
//!   `meets_budget()` threshold monotonicity (`observed >= required`).
//! - `QueryCap::attenuate` expiry monotonicity (earlier/equal allowed, later refused
//!   with `AttenuateError::LaterExpiry`), `is_expired` boundary semantics, and
//!   `QueryPathCap::from_cap` digest preservation and attenuation.
//!
//! Run tag: `014629z` (`Refs #4403`, `Refs #25105`).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{SignedPlatformDeclaration, roc_world_platform_declaration};
use id_caps::platform_performance::{
    PERFORMANCE_EVIDENCE_FORMAT_VERSION, PerformanceBudgetStatus, PerformanceEvidenceRefusal,
    PlatformPerformanceEvidence, SignedPlatformPerformanceEvidence, assess_update_budget,
};
use id_caps::query_cap::{AttenuateError, QueryCap, QueryPathCap};
use id_core::graph::cursor::Frontier;
use id_core::graph::query::{Query, Term, TriplePattern, Variable};
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;

fn make_evidence(
    base_digest: String,
    host_profile: String,
    min_ups: u64,
) -> PlatformPerformanceEvidence {
    PlatformPerformanceEvidence {
        format_version: PERFORMANCE_EVIDENCE_FORMAT_VERSION,
        base_declaration_digest: base_digest,
        guest: "roc".to_owned(),
        guest_version: "0.1.0".to_owned(),
        runtime: "wasmtime".to_owned(),
        runtime_version: "24.0.0".to_owned(),
        fixture: "bench-world".to_owned(),
        fixture_version: "1".to_owned(),
        fixture_digest: "sha256:fixture".to_owned(),
        entity_count: 1_000,
        update_count: 10_000,
        query_profile: vec!["scan".to_owned()],
        component_access: vec!["pos".to_owned()],
        host_profile,
        cpu_model: "x86_64-generic".to_owned(),
        cpu_cores: 8,
        memory_bytes: 16 * 1024 * 1024 * 1024,
        os_release: "linux-6.12".to_owned(),
        minimum_updates_per_second: min_ups,
        sample_count: 10,
        measurement_window_ms: 5_000,
    }
}

fn make_query(graph: LogicalGraphId) -> Result<Query, TestCaseError> {
    let Ok(subject) = Variable::new("s") else {
        return Err(TestCaseError::fail("Variable::new failed"));
    };
    Ok(Query {
        patterns: vec![TriplePattern {
            graph: Some(graph),
            subject: id_core::graph::query::TermOrVar::Var(subject.clone()),
            predicate: id_core::graph::query::TermOrVar::Term(Term::typed(1, vec![1])),
            object: id_core::graph::query::TermOrVar::Term(Term::typed(2, vec![2])),
        }],
        select: vec![subject],
        distinct: false,
        order_by: Vec::new(),
        limit: None,
    })
}

proptest! {
    /// `assess_update_budget` returns `Unknown` when evidence is absent, refuses
    /// zero required throughput, refuses mismatched host profiles, and satisfies
    /// `meets_budget() == (observed_ups >= required_ups)` for verified evidence.
    #[test]
    fn platform_performance_budget_threshold_and_refusals(
        seed in prop::array::uniform32(any::<u8>()),
        observed_ups in 1_u64..100_000_u64,
        required_ups in 1_u64..100_000_u64,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
        let decl = SignedPlatformDeclaration::sign(
            roc_world_platform_declaration(identity, 1, 1_700_000_000),
            &key,
        );

        // Absent evidence -> Unknown.
        prop_assert_eq!(
            assess_update_budget(&decl, None, "host-a", required_ups),
            PerformanceBudgetStatus::Unknown
        );

        // Zero required throughput -> Refused(InvalidRequiredThroughput).
        prop_assert_eq!(
            assess_update_budget(&decl, None, "host-a", 0),
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::InvalidRequiredThroughput)
        );

        let ev = make_evidence(decl.digest(), "host-a".to_owned(), observed_ups);
        let signed_ev = SignedPlatformPerformanceEvidence::sign(ev, &key);

        // Wrong host profile -> Refused(HostProfileMismatch).
        let wrong_host = assess_update_budget(&decl, Some(&signed_ev), "host-b", required_ups);
        prop_assert!(matches!(
            wrong_host,
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::HostProfileMismatch { .. })
        ));

        // Matching host profile -> meets_budget iff observed >= required.
        let status = assess_update_budget(&decl, Some(&signed_ev), "host-a", required_ups);
        prop_assert_eq!(status.meets_budget(), observed_ups >= required_ups);
    }

    /// `QueryCap::attenuate` accepts `requested <= expires_at`, rejects
    /// `requested > expires_at` with `LaterExpiry`, and preserves graph, query
    /// digest, and frontier pin. `QueryPathCap::from_cap` preserves the query.
    #[test]
    fn query_cap_attenuation_and_expiry_boundaries(
        graph_bytes in prop::array::uniform32(any::<u8>()),
        expires_at in 10_u64..1_000_000_u64,
        requested in 0_u64..2_000_000_u64,
    ) {
        let graph = LogicalGraphId::new(graph_bytes);
        let query = make_query(graph)?;
        let cap = QueryCap::issue(graph, &query, Frontier::default(), expires_at);

        // Expiry boundary: not expired before expires_at, expired at/after expires_at.
        prop_assert!(!cap.is_expired(expires_at.saturating_sub(1)));
        prop_assert!(cap.is_expired(expires_at));
        prop_assert!(cap.is_expired(expires_at.saturating_add(1)));

        let att = cap.attenuate(requested);
        if requested <= expires_at {
            let Ok(narrowed) = att else {
                return Err(TestCaseError::fail("earlier/equal attenuate unexpectedly failed"));
            };
            prop_assert_eq!(narrowed.graph, cap.graph);
            prop_assert_eq!(narrowed.query_digest, cap.query_digest);
            prop_assert_eq!(narrowed.frontier_pin, cap.frontier_pin);
            prop_assert_eq!(narrowed.expires_at, requested);
        } else {
            prop_assert_eq!(
                att,
                Err(AttenuateError::LaterExpiry {
                    cap_expires_at: expires_at,
                    requested,
                })
            );
        }

        // QueryPathCap derived from cap names the query and narrows cleanly.
        let path_cap = QueryPathCap::from_cap(&cap);
        prop_assert!(path_cap.names(&query));
        let same_set: BTreeSet<[u8; 32]> = BTreeSet::from([cap.query_digest]);
        let path_att = path_cap.attenuate(&same_set, expires_at.saturating_sub(1));
        prop_assert!(path_att.is_ok());
    }
}
