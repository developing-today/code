//! Cross-module property-based tests for `storage_binding` and `query_ceiling`.
//!
//! Producer telemetry:
//! - Active model: Gemini (the executing runtime exposes only the generic name `Gemini`)
//! - Run timestamp (UTC): 2026-12-27T16:41:24Z
//! - Run timestamp (America/Chicago): 2026-12-27T10:41:24-06:00
//! - Randomization seed: Gemini|2026-12-27T16:41:24Z|2026-12-27T10:41:24-06:00

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::query_ceiling::{CeilingAttenuateError, CeilingQueryCap};
use id_caps::storage_binding::{
    StoreBackend, StoreDurability, bind_storage_needs, storage_plane_from_toml,
};
use id_caps::storage_needs::storage_needs_from_app_toml;
use id_core::freshness::{Frontier as FreshnessFrontier, InputFrontier, InputId};
use id_core::graph::query::{Query, TermPattern, TriplePattern, Variable};
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;

fn query_for(graph_byte: u8) -> Query {
    let s = Variable::new("s").unwrap();
    Query {
        patterns: vec![TriplePattern {
            graph: Some(LogicalGraphId::new([graph_byte; 32])),
            subject: Some(TermPattern::Var(s.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![s],
        limit: None,
        cursor: None,
    }
}

fn frontier_at(head_seq: u64) -> FreshnessFrontier {
    FreshnessFrontier::from_inputs([(InputId::new("feed"), InputFrontier::list(head_seq, 0))])
}

proptest! {
    #[test]
    fn storage_binding_enum_roundtrips_and_durability_launch_readiness(
        max_entry_bytes in 1024u64..=65536u64,
        use_quorum_store in any::<bool>(),
    ) {
        for backend in StoreBackend::ALL {
            prop_assert_eq!(StoreBackend::parse(backend.as_str()), Some(backend));
        }
        for dur in StoreDurability::ALL {
            prop_assert_eq!(StoreDurability::parse(dur.as_str()), Some(dur));
        }

        let app_toml = format!(
            r#"
[storage.needs.journal]
kind = "durable_journal"
scope = "world_run"
ordering = "strict_chain"
max_entry_bytes = {max_entry_bytes}
retention = "forever"
durability = "replicated_quorum"
"#
        );
        let store_dur = if use_quorum_store {
            "replicated_quorum"
        } else {
            "ephemeral"
        };
        let plane_toml = format!(
            r#"
[storage.stores.pg_main]
backend = "postgres"
kinds = ["durable_journal"]
orderings = ["strict_chain"]
durability = "{store_dur}"

[storage.bindings]
journal = "pg_main"
"#
        );

        let needs = storage_needs_from_app_toml(&app_toml).unwrap();
        let plane = storage_plane_from_toml(&plane_toml).unwrap();
        let report = bind_storage_needs(&needs, &plane);

        prop_assert_eq!(report.is_launch_ready(&needs), use_quorum_store);
        if use_quorum_store {
            prop_assert_eq!(report.bound_store("journal"), Some("pg_main"));
            prop_assert_eq!(report.shortfall_count(), 0);
        } else {
            prop_assert!(report.shortfall_count() >= 1);
        }
    }

    #[test]
    fn query_ceiling_attenuation_expiry_and_frontier_monotonicity(
        graph_byte in 1u8..=200u8,
        ceiling_seq in 10u64..=1_000u64,
        lower_delta in 0u64..=10u64,
        expires_at in 500u64..=10_000u64,
        now in 0u64..=12_000u64,
    ) {
        let q = query_for(graph_byte);
        let cap = CeilingQueryCap::issue(
            LogicalGraphId::new([graph_byte; 32]),
            &q,
            frontier_at(ceiling_seq),
            expires_at,
        );

        prop_assert!(cap.matches_query(&q));
        prop_assert_eq!(cap.is_expired(now), now >= expires_at);
        prop_assert_eq!(cap.remaining_ttl_secs(now), expires_at.saturating_sub(now));

        // Frontier at or below ceiling is admitted; strictly above ceiling is refused.
        let lower_seq = ceiling_seq.saturating_sub(lower_delta);
        prop_assert!(cap.admits(&frontier_at(lower_seq)));
        prop_assert!(!cap.admits(&frontier_at(ceiling_seq + 1)));

        // Narrowing ceiling & expiry succeeds; widening expiry or ceiling fails closed.
        let narrowed = cap
            .attenuate(expires_at - 1, frontier_at(lower_seq))
            .unwrap();
        prop_assert!(narrowed.admits(&frontier_at(lower_seq)));
        prop_assert!(matches!(
            cap.attenuate(expires_at + 1, frontier_at(ceiling_seq)),
            Err(CeilingAttenuateError::LaterExpiry { .. })
        ), "expected Err(CeilingAttenuateError::LaterExpiry)");
        prop_assert!(matches!(
            cap.attenuate(expires_at, frontier_at(ceiling_seq + 1)),
            Err(CeilingAttenuateError::RaisedCeiling)
        ), "expected Err(CeilingAttenuateError::RaisedCeiling)");
    }
}
