//! Cross-module property-based tests for `query_ceiling` and `specialization`.
//!
//! Run telemetry:
//! - Active Model: Gemini (the runtime exposes only the generic name Gemini)
//! - Timestamp (UTC): 2026-12-25T07:07:29Z
//! - Timestamp (America/Chicago): 2026-12-25T01:07:29-06:00
//! - Seed: `Gemini|2026-12-25T07:07:29Z|2026-12-25T01:07:29-06:00`
//! - Refs #4403, Refs #25105

use id_caps::query_ceiling::{
    CeilingAttenuateError, CeilingQueryCap, CeilingServeError, serve_within_ceiling,
};
use id_caps::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1,
    SPECIALIZATION_SCHEMA_VERSION, SpecializationKind,
};
use id_core::freshness::{Frontier as FreshnessFrontier, InputFrontier, InputId};
use id_core::graph::query::{
    Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern, Variable,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use proptest::prelude::*;

fn make_query(graph_byte: u8) -> Option<Query> {
    let s = Variable::new("s").ok()?;
    Some(Query {
        patterns: vec![TriplePattern {
            graph: Some(LogicalGraphId::new([graph_byte; 32])),
            subject: Some(TermPattern::Var(s.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![s],
        limit: None,
        cursor: None,
    })
}

fn frontier_for(input_name: &str, head_seq: u64) -> FreshnessFrontier {
    FreshnessFrontier::from_inputs([(InputId::new(input_name), InputFrontier::list(head_seq, 0))])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn ceiling_cap_expiry_ttl_and_attenuation_are_monotonic(
        graph_byte in any::<u8>(),
        ceil_seq in 1u64..10_000u64,
        lower_delta in 0u64..10_000u64,
        raise_delta in 1u64..1_000u64,
        expires_at in 100u64..1_000_000u64,
        now in 0u64..1_100_000u64,
    ) {
        if let Some(q) = make_query(graph_byte) {
            let cap = CeilingQueryCap::issue(
                LogicalGraphId::new([graph_byte; 32]),
                &q,
                frontier_for("feed", ceil_seq),
                expires_at,
            );
            prop_assert!(cap.matches_query(&q));
            prop_assert_eq!(cap.is_expired(now), now >= expires_at);
            prop_assert_eq!(cap.remaining_ttl_secs(now), expires_at.saturating_sub(now));

            // Admits frontiers at or below ceiling; rejects strictly above.
            let lower_seq = ceil_seq.saturating_sub(lower_delta);
            prop_assert!(cap.admits(&frontier_for("feed", lower_seq)));
            prop_assert!(!cap.admits(&frontier_for("feed", ceil_seq + raise_delta)));

            // Attenuating to earlier expiry and lower ceiling succeeds.
            let att = cap.attenuate(expires_at.saturating_sub(1), frontier_for("feed", lower_seq));
            prop_assert!(att.is_ok());

            // Attenuating to later expiry fails closed with LaterExpiry.
            let later = cap.attenuate(expires_at.saturating_add(1), frontier_for("feed", lower_seq));
            prop_assert!(matches!(
                later,
                Err(CeilingAttenuateError::LaterExpiry { .. })
            ), "expected LaterExpiry");
            if let Err(err) = later {
                prop_assert_eq!(err.code(), "cap_later_expiry");
            }

            // Attenuating to raised ceiling fails closed with RaisedCeiling.
            let raised = cap.attenuate(expires_at, frontier_for("feed", ceil_seq + raise_delta));
            prop_assert_eq!(&raised, &Err(CeilingAttenuateError::RaisedCeiling));
            if let Err(err) = raised {
                prop_assert_eq!(err.code(), "cap_raised_ceiling");
            }

            // Attenuating to an incomparable input fails closed with IncomparableCeiling.
            let incomp = cap.attenuate(expires_at, frontier_for("other_feed", 1));
            prop_assert_eq!(&incomp, &Err(CeilingAttenuateError::IncomparableCeiling));
            if let Err(err) = incomp {
                prop_assert_eq!(err.code(), "cap_incomparable_ceiling");
            }
        }
    }

    #[test]
    fn serve_within_ceiling_enforces_expiry_digest_and_frontier(
        graph_byte in 1u8..250u8,
        ceil_seq in 5u64..500u64,
        expires_at in 50u64..10_000u64,
    ) {
        if let (Some(q), Some(other_q)) = (make_query(graph_byte), make_query(graph_byte + 1)) {
            let cap = CeilingQueryCap::issue(
                LogicalGraphId::new([graph_byte; 32]),
                &q,
                frontier_for("feed", ceil_seq),
                expires_at,
            );
            let assertion = StoredAssertion {
                record: EnvelopeId::from_content_id(ContentId::new(
                    HashProfile::RawBlake3_256,
                    [graph_byte; 32],
                )),
                index: 0,
                graph: LogicalGraphId::new([graph_byte; 32]),
                triple: Triple::new(
                    Term::typed(1, vec![10]),
                    Term::typed(2, vec![20]),
                    Term::typed(3, vec![30]),
                ),
                source_record: None,
            };
            let snap = Snapshot::new(vec![assertion]);
            let profile = Profile::INITIAL;

            // At or before ceiling and before expiry => Ok.
            let ok = serve_within_ceiling(
                &cap,
                &q,
                &snap,
                &frontier_for("feed", ceil_seq),
                &profile,
                expires_at - 1,
            );
            prop_assert!(ok.is_ok());

            // At expiry => Expired.
            let exp = serve_within_ceiling(
                &cap,
                &q,
                &snap,
                &frontier_for("feed", ceil_seq),
                &profile,
                expires_at,
            );
            prop_assert!(matches!(exp, Err(CeilingServeError::Expired)));
            if let Err(e) = exp {
                prop_assert!(e.is_cap_refusal());
                prop_assert!(!e.is_frontier_refusal());
                prop_assert_eq!(e.class(), "cap_expired");
            }

            // Different query digest => DigestMismatch.
            let mismatch = serve_within_ceiling(
                &cap,
                &other_q,
                &snap,
                &frontier_for("feed", ceil_seq),
                &profile,
                expires_at - 1,
            );
            prop_assert!(matches!(mismatch, Err(CeilingServeError::DigestMismatch)));

            // Snapshot above ceiling => AboveCeiling.
            let above = serve_within_ceiling(
                &cap,
                &q,
                &snap,
                &frontier_for("feed", ceil_seq + 1),
                &profile,
                expires_at - 1,
            );
            prop_assert!(matches!(above, Err(CeilingServeError::AboveCeiling)));
            if let Err(e) = above {
                prop_assert!(e.is_cap_refusal());
                prop_assert!(e.is_frontier_refusal());
                prop_assert_eq!(e.class(), "cap_above_freshness_ceiling");
            }

            // Incomparable frontier => IncomparableFrontier.
            let incomp = serve_within_ceiling(
                &cap,
                &q,
                &snap,
                &frontier_for("unrelated", 1),
                &profile,
                expires_at - 1,
            );
            prop_assert!(matches!(incomp, Err(CeilingServeError::IncomparableFrontier)));
            if let Err(e) = incomp {
                prop_assert!(e.is_frontier_refusal());
                prop_assert_eq!(e.class(), "cap_frontier_incomparable");
            }
        }
    }

    #[test]
    fn specialization_modes_kinds_and_severity_ordinals_are_consistent(
        idx in 0usize..4,
    ) {
        prop_assert_eq!(SPECIALIZATION_SCHEMA_VERSION, 1);
        prop_assert_eq!(PORTABLE_CORE_SEMANTIC_V1, "semantic/1");

        prop_assert!(EquivalenceMode::IdenticalRules.is_identical_rules());
        prop_assert!(!EquivalenceMode::IdenticalRules.is_platform_divergent());
        prop_assert_eq!(EquivalenceMode::IdenticalRules.wire_name(), "identical-rules");

        prop_assert!(EquivalenceMode::PlatformDivergent.is_platform_divergent());
        prop_assert!(!EquivalenceMode::PlatformDivergent.is_identical_rules());
        prop_assert_eq!(EquivalenceMode::PlatformDivergent.wire_name(), "platform-divergent");

        let severities = [
            DivergenceSeverity::CosmeticOnly,
            DivergenceSeverity::ErgonomicEnhanced,
            DivergenceSeverity::FeatureExtended,
            DivergenceSeverity::RulesDivergent,
        ];
        let sev = severities[idx];
        prop_assert_eq!(usize::from(sev.ordinal()), idx);
        prop_assert!(!sev.wire_name().is_empty());
        prop_assert_eq!(sev.is_cosmetic(), idx == 0);
        prop_assert_eq!(sev.is_rules_divergent(), idx == 3);
        prop_assert_eq!(sev.requires_blocking_interstitial(), idx == 3);

        let kinds = [
            SpecializationKind::RawHtml,
            SpecializationKind::RawCss,
            SpecializationKind::RawHttpHeaders,
            SpecializationKind::HttpCookies,
            SpecializationKind::HttpSseStream,
            SpecializationKind::KittyGraphics,
            SpecializationKind::KittyKeyboard,
            SpecializationKind::TerminalKeybindings,
        ];
        for k in kinds {
            prop_assert!(!k.wire_name().is_empty());
        }
    }
}
