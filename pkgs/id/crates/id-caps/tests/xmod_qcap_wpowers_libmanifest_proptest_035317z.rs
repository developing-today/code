//! Cross-module property-based tests for `query_cap`, `world_powers`,
//! and `library_manifest` (`20261225-035317z`, Refs #4403, Refs #25105).
//!
//! Run telemetry:
//! - Active model: Gemini (the runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): `2026-12-25T03:53:17Z`
//! - Timestamp (`America/Chicago`): `2026-12-24T21:53:17-06:00`
//! - Randomization seed: `Gemini|2026-12-25T03:53:17Z|2026-12-24T21:53:17-06:00`

use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest};
use id_caps::query_cap::{AttenuateError, PathIssueError, QueryCap, QueryPathCap};
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_caps::world_powers::{MUTED_TAG, WorldPowers, power_to_change_tag};
use id_caps::world_scopes::WorldScopes;
use id_core::graph::cursor::Frontier;
use id_core::graph::query::{Query, TriplePattern};
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;

fn sample_query(limit: usize) -> Query {
    Query {
        patterns: vec![TriplePattern::default()],
        projection: vec![],
        limit: Some(limit.max(1) as u32),
        cursor: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_query_cap_expiry_attenuation_and_empty_path_refusal(
        graph_byte in 1_u8..=250_u8,
        exp_a in 10_u64..100_000_u64,
        exp_b in 0_u64..150_000_u64,
        limit in 1_usize..16_usize,
    ) {
        let graph = LogicalGraphId::new([graph_byte; 32]);
        let q = sample_query(limit);
        let frontier = Frontier([0u8; 32]);

        let cap = QueryCap::issue(graph, &q, frontier.clone(), exp_a);
        let att = cap.attenuate(exp_b);
        if exp_b > exp_a {
            prop_assert_eq!(
                att,
                Err(AttenuateError::LaterExpiry {
                    cap_expires_at: exp_a,
                    requested: exp_b,
                })
            );
        } else {
            let Ok(narrowed) = att else {
                prop_assert!(false, "earlier or equal expiry must attenuate cleanly");
                return Ok(());
            };
            prop_assert_eq!(narrowed.expires_at, exp_b);
            prop_assert_eq!(narrowed.graph, cap.graph);
            prop_assert_eq!(narrowed.query_digest, cap.query_digest);
        }

        // Empty path set is always refused at issuance.
        prop_assert_eq!(
            QueryPathCap::issue(graph, &[], frontier.clone(), exp_a),
            Err(PathIssueError::EmptyPathSet)
        );
        let Ok(path_cap) = QueryPathCap::issue(graph, &[q], frontier, exp_a) else {
            prop_assert!(false, "non-empty query slice must issue QueryPathCap");
            return Ok(());
        };
        prop_assert_eq!(path_cap.query_digests.len(), 1);
    }

    #[test]
    fn prop_world_powers_bitmask_roundtrip_and_scope_implication_monotonicity(
        raw_p in 0_u16..=WorldPowers::all_recognized().bits(),
        raw_s1 in 0_u8..=WorldScopes::all_recognized().bits(),
        raw_s2 in 0_u8..=WorldScopes::all_recognized().bits(),
    ) {
        let Some(p) = WorldPowers::from_bits(raw_p) else {
            prop_assert!(false, "recognized power bits must decode");
            return Ok(());
        };
        prop_assert_eq!(WorldPowers::from_bits(p.bits()), Some(p));
        let names: Vec<&str> = p.names().collect();
        prop_assert_eq!(WorldPowers::from_names(names), Some(p));

        let Some(s1) = WorldScopes::from_bits(raw_s1) else {
            prop_assert!(false, "recognized scope bits must decode");
            return Ok(());
        };
        let Some(s2) = WorldScopes::from_bits(raw_s2) else {
            prop_assert!(false, "recognized scope bits must decode");
            return Ok(());
        };
        let joined = s1.union(s2);
        let imp_union = WorldPowers::implied_by(joined);
        prop_assert!(imp_union.contains(WorldPowers::implied_by(s1)));
        prop_assert!(imp_union.contains(WorldPowers::implied_by(s2)));

        // Effective powers always contain both explicit and implied powers.
        let eff = WorldPowers::effective(s1, p);
        prop_assert!(eff.contains(p));
        prop_assert!(eff.contains(WorldPowers::implied_by(s1)));

        // Muted tag requires distinct power from ordinary tags.
        prop_assert_ne!(power_to_change_tag(MUTED_TAG), power_to_change_tag("custom-tag"));
    }

    #[test]
    fn prop_library_manifest_parse_purity_and_requirement_extraction(
        name in "[a-z][a-z0-9-]{1,14}",
        major in 0_u8..10_u8,
        minor in 0_u8..20_u8,
        patch in 0_u8..50_u8,
        with_cap in any::<bool>(),
    ) {
        let platform_block = if with_cap {
            "    platform {\n        requires \"time.now\" version=1\n    }\n"
        } else {
            ""
        };
        let kdl = format!(
            "library \"{name}\" version=\"{major}.{minor}.{patch}\" {{\n\
             \x20   kind \"source-library\"\n\
             \x20   build-mode \"compile-in\"\n\
             \x20   hash \"blake3:035317z\"\n\
             \x20   license \"MIT\"\n\
             {platform_block}}}\n"
        );
        let Ok(manifest) = LibraryManifest::parse(&kdl) else {
            prop_assert!(false, "valid library manifest KDL must parse");
            return Ok(());
        };
        prop_assert_eq!(manifest.name.as_str(), name.as_str());
        prop_assert_eq!(manifest.kind, LibraryKind::SourceLibrary);
        prop_assert_eq!(manifest.build_mode, BuildMode::CompileIn);
        prop_assert_eq!(manifest.is_pure(), !with_cap);
        prop_assert_eq!(manifest.is_structurally_pure(&PROVIDER_REGISTRY), !with_cap);
        prop_assert_eq!(manifest.requirement_names().contains("time.now"), with_cap);
    }
}
