//! Cross-module property-based tests for `surface_host` × `mcp_gateway`.
//!
//! Run telemetry:
//! - Active model: Gemini (runtime exposes only generic name `Gemini`)
//! - Run UTC: 2026-12-24T02:59:41Z
//! - Run America/Chicago: 2026-12-23T20:59:41-06:00
//! - Seed: Gemini|2026-12-24T02:59:41Z|2026-12-23T20:59:41-06:00

use id_caps::mcp_gateway::{
    ATTACH_TOOL, DETACH_TOOL, McpRoute, NAV_TOOL, PROTOCOL_VERSIONS, STATUS_TOOL, alias_for,
};
use id_caps::surface_host::{EVENT_HOST_REFUSED, RetryOutcome, SurfaceHost};
use id_caps::work_surfaces::WorkSurfaces;
use proptest::prelude::*;

proptest! {
    #[test]
    fn alias_for_satisfies_format_bounds_and_idempotence(raw in ".*") {
        let alias = alias_for(&raw);
        prop_assert!(!alias.is_empty());
        prop_assert!(alias.len() <= 24);
        prop_assert!(alias.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'));
        prop_assert!(!alias.trim_matches('_').is_empty());
        prop_assert_eq!(alias_for(&alias), alias);
    }

    #[test]
    fn alias_for_strips_trailing_slashes_and_whitespace(
        seg in "[A-Za-z0-9_-]{1,20}",
        slashes in 0usize..5,
    ) {
        let mut with_slashes = seg.clone();
        for _ in 0..slashes {
            with_slashes.push('/');
        }
        let padded = format!("  {with_slashes}  ");
        prop_assert_eq!(alias_for(&seg), alias_for(&padded));
    }

    #[test]
    fn alias_for_uses_last_segment_after_path_or_colon(
        prefix in "[a-z0-9]{1,8}",
        sep in prop_oneof![Just('/'), Just(':')],
        leaf in "[A-Za-z0-9]{1,12}",
    ) {
        let combined = format!("{prefix}{sep}{leaf}");
        prop_assert_eq!(alias_for(&combined), alias_for(&leaf));
    }

    #[test]
    fn surface_host_serializes_and_round_trips_world_with_mcp_route(
        world in "[a-z0-9_-]{1,24}",
        tick in any::<u64>(),
        endpoint in "[a-z0-9:/.-]{1,32}",
        original in "[a-z0-9_]{1,24}",
    ) {
        let host = SurfaceHost::new(WorkSurfaces::new(world.clone()));
        prop_assert!(host.serializes());
        let read_ok = host.read(|surfaces| !format!("{surfaces:?}").is_empty());
        prop_assert!(read_ok);

        let recovered = SurfaceHost::new(host.into_surfaces());
        prop_assert!(recovered.serializes());

        let route = McpRoute {
            tick,
            target: alias_for(&world),
            endpoint: endpoint.clone(),
            original: original.clone(),
        };
        prop_assert_eq!(route.clone(), route);
        prop_assert!(!route.target.is_empty());
    }

    #[test]
    fn retry_outcome_variants_preserve_fields(revision in any::<u64>(), rejections in any::<u32>()) {
        let edited = RetryOutcome::Edited { revision, rejections };
        let abandoned = RetryOutcome::Abandoned { rejections };
        prop_assert_ne!(edited.clone(), abandoned.clone());
        prop_assert_eq!(edited, RetryOutcome::Edited { revision, rejections });
        prop_assert_eq!(abandoned, RetryOutcome::Abandoned { rejections });
    }
}

#[test]
fn gateway_and_surface_host_constants_are_well_formed() {
    assert!(!EVENT_HOST_REFUSED.is_empty());
    assert!(!PROTOCOL_VERSIONS.is_empty());
    for pair in PROTOCOL_VERSIONS.windows(2) {
        assert!(pair[0] > pair[1]);
    }
    let tools = [ATTACH_TOOL, DETACH_TOOL, STATUS_TOOL, NAV_TOOL];
    for (idx, a) in tools.iter().enumerate() {
        assert!(!a.is_empty());
        for b in &tools[idx + 1..] {
            assert_ne!(a, b);
        }
    }
}
