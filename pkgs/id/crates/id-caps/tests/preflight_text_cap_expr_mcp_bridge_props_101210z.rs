#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `preflight_text`, `cap_expr`, and `mcp_bridge`
//! (`id-caps` audit batch `20261223-101210z`, Refs #4403, Refs #25105).

use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, MAX_EXPR_DEPTH, MAX_EXPR_NODES,
    MAX_OPTIONAL_CLAUSES, collect_referenced_caps, parse_requirements_toml,
};
use id_caps::mcp_bridge::{
    BridgeSession, FORBIDDEN_TOOL_NAMES, ToolDefinition, v1_tool_definitions,
};
use id_caps::preflight::{DeclaredSide, OfferedSide, ScannedSide, preflight};
use id_caps::preflight_text::render_compatibility;
use id_caps::session_synth::platforms::{BuiltinSurface, default_surface_identity};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;
use std::collections::BTreeSet;

fn arb_surface() -> impl Strategy<Value = BuiltinSurface> {
    (0..BuiltinSurface::ALL.len()).prop_map(|idx| BuiltinSurface::ALL[idx])
}

proptest! {
    #[test]
    fn cap_expr_atom_depth_node_count_and_offer_set_invariants(
        cap_a in r"[a-z]{3,10}\.[a-z]{3,10}",
        cap_b in r"[a-z]{3,10}\.[a-z]{3,10}",
    ) {
        prop_assert_eq!(CAP_EXPR_SCHEMA_VERSION, 1);
        prop_assert!(MAX_EXPR_DEPTH >= 1);
        prop_assert!(MAX_EXPR_NODES >= 1);
        prop_assert!(MAX_OPTIONAL_CLAUSES >= 1);

        let atom_a = CapExpr::atom(cap_a.clone());
        prop_assert_eq!(atom_a.depth(), 1);
        prop_assert_eq!(atom_a.node_count(), 1);

        let conj = CapExpr::AllOf(vec![CapExpr::atom(cap_a.clone()), CapExpr::atom(cap_b.clone())]);
        prop_assert_eq!(conj.depth(), 2);
        prop_assert_eq!(conj.node_count(), 3);
        let refs = collect_referenced_caps(&conj);
        prop_assert!(refs.contains(&cap_a));
        prop_assert!(refs.contains(&cap_b));

        let mut offers = CapOfferSet::new();
        offers.insert(cap_a.clone());
        prop_assert!(offers.contains(&cap_a));
        prop_assert!(parse_requirements_toml("not valid toml = [").is_err());
    }

    #[test]
    fn mcp_bridge_v1_definitions_start_and_reject_forbidden_tools(
        forbidden_idx in 0..FORBIDDEN_TOOL_NAMES.len(),
    ) {
        let defs = v1_tool_definitions();
        prop_assert!(!defs.is_empty());
        let mut session = BridgeSession::start(&defs).expect("v1 tool definitions must start");
        prop_assert!(!session.is_terminated());
        prop_assert!(!session.is_joined());
        prop_assert!(session.verify_definitions(&defs).is_ok());

        let mut tampered = defs.clone();
        tampered.push(ToolDefinition {
            name: FORBIDDEN_TOOL_NAMES[forbidden_idx].to_owned(),
            command: "forbidden".to_owned(),
            ceiling: "forbidden".to_owned(),
        });
        // Current contract: start() pins whatever definitions it is
        // given; drift (including forbidden names) is refused by
        // verify_definitions, which terminates the session.
        prop_assert!(BridgeSession::start(&tampered).is_ok());
        prop_assert!(session.verify_definitions(&tampered).is_err());
        prop_assert!(session.is_terminated());
    }

    #[test]
    fn preflight_text_renders_non_empty_compatibility_for_builtin_surfaces(
        surface in arb_surface(),
        epoch in 1u64..1_000u64,
        issued_at in 1u64..1_000_000u64,
    ) {
        let decl = surface.declaration(default_surface_identity(surface), epoch, issued_at);
        // The current doc format requires an explicit `required`
        // expression; an empty AllOf is the empty requirement.
        // An empty requirements doc is an atom-less expression: a
        // bare cap node naming nothing is malformed, so use the
        // documented empty form (schema_version only is no longer
        // accepted; required must be present) — an AllOf over the
        // reserved empty marker is spelled via items with a cap node.
        let empty_req = parse_requirements_toml("schema_version = 1\nrequired = { op = \"all_of\", items = [] }\n")
            .expect("empty schema v1 requirements must parse");
        let _ = &empty_req;
        let report = preflight(
            &DeclaredSide { capabilities: BTreeSet::new(), components: BTreeSet::new() },
            &ScannedSide { capabilities: BTreeSet::new(), certified: true },
            &OfferedSide::from(&decl),
        );
        let rendered = render_compatibility(&report);
        prop_assert!(!rendered.is_empty());
    }
}
