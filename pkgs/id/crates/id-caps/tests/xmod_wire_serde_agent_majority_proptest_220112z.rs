//! Cross-module property-based tests coupling `session_synth` wire serde and `agent_majority`.
//!
//! Run telemetry:
//! - Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): 2026-12-25T22:01:12Z
//! - Timestamp (America/Chicago): 2026-12-25T16:01:12-06:00
//! - Seed: `Gemini|2026-12-25T22:01:12Z|2026-12-25T16:01:12-06:00`
//! - Refs #4403, Refs #25105

use std::collections::BTreeMap;

use id_caps::agent_majority::{
    EVENT_PROFILE_SET, ProfileStore, ReviewProminence, VISITOR_ROLE, VisitorDefaults,
    VisitorError, WorldProfile, starter_visitor_role,
};
use id_caps::cap_expr::{CapExpr, CapOfferSet, ParamVal};
use id_caps::role_config::RoleRegistry;
use id_caps::session_synth::{CapExprToml, CapOfferSetWire, CapRequirementsToml};
use proptest::prelude::*;

fn arb_cap_name() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("world.join".to_owned()),
        Just("world.chat".to_owned()),
        Just("world.input".to_owned()),
        Just("surface.read".to_owned()),
    ]
}

fn arb_param_val() -> impl Strategy<Value = ParamVal> {
    prop_oneof![
        any::<bool>().prop_map(ParamVal::Bool),
        (-10_000i64..=10_000i64).prop_map(ParamVal::Int),
        "[a-z0-9_-]{1,12}".prop_map(ParamVal::Str),
    ]
}

fn arb_atom_expr() -> impl Strategy<Value = CapExpr> {
    (
        arb_cap_name(),
        prop::collection::btree_map("[a-z][a-z0-9_]{0,7}", arb_param_val(), 0..=3),
    )
        .prop_map(|(cap, params)| CapExpr::Atom { cap, params })
}

fn arb_cap_expr() -> impl Strategy<Value = CapExpr> {
    prop_oneof![
        arb_atom_expr(),
        prop::collection::vec(arb_atom_expr(), 0..=3).prop_map(CapExpr::AllOf),
        prop::collection::vec(arb_atom_expr(), 1..=3).prop_map(CapExpr::AnyOf),
        prop::collection::vec(arb_atom_expr(), 1..=3).prop_map(CapExpr::Prefer),
    ]
}

fn arb_prominence() -> impl Strategy<Value = ReviewProminence> {
    prop_oneof![
        Just(ReviewProminence::Collapsed),
        Just(ReviewProminence::Normal),
        Just(ReviewProminence::Prominent),
    ]
}

proptest! {
    /// `CapExprToml` round-trips every valid `CapExpr` losslessly through both
    /// `from_cap_expr`/`to_cap_expr` and JSON serialization.
    #[test]
    fn cap_expr_toml_roundtrip_and_malformed_rejection(expr in arb_cap_expr()) {
        let wire = CapExprToml::from_cap_expr(&expr);
        let back = wire.to_cap_expr();
        prop_assert_eq!(back.ok(), Some(expr.clone()));

        let json = serde_json::to_string(&wire);
        prop_assert!(json.is_ok());
        if let Ok(encoded) = json {
            let parsed: Result<CapExprToml, _> = serde_json::from_str(&encoded);
            prop_assert_eq!(parsed.ok(), Some(wire));
        }

        // Reject node specifying both `cap` and `op`, or neither.
        let both = CapExprToml {
            cap: Some("world.join".to_owned()),
            params: None,
            op: Some("all_of".to_owned()),
            items: Some(Vec::new()),
        };
        prop_assert!(both.to_cap_expr().is_err());

        let neither = CapExprToml {
            cap: None,
            params: None,
            op: None,
            items: None,
        };
        prop_assert!(neither.to_cap_expr().is_err());
    }

    /// `CapOfferSetWire` and `CapRequirementsToml::empty_v1()` preserve exact
    /// capability maps and round-trip cleanly across JSON.
    #[test]
    fn offer_set_wire_and_empty_requirements_roundtrip(
        caps in prop::collection::btree_map(
            arb_cap_name(),
            prop::collection::btree_map("[a-z][a-z0-9_]{0,6}", arb_param_val(), 0..=2),
            0..=4,
        ),
    ) {
        let set = CapOfferSet { caps };
        let wire = CapOfferSetWire::from_offer_set(&set);
        prop_assert_eq!(wire.to_offer_set(), set);

        let encoded = serde_json::to_string(&wire);
        prop_assert!(encoded.is_ok());
        if let Ok(text) = encoded {
            let decoded: Result<CapOfferSetWire, _> = serde_json::from_str(&text);
            prop_assert_eq!(decoded.ok(), Some(wire));
        }

        let empty_req = CapRequirementsToml::empty_v1();
        let doc = empty_req.to_requirements_doc();
        prop_assert!(doc.is_ok());
        if let Ok(parsed_doc) = doc {
            let round = CapRequirementsToml::from_requirements_doc(&parsed_doc);
            prop_assert_eq!(round, empty_req);
        }
    }

    /// `ProfileStore::set` enforces owner-only updates, rejects zero cadence
    /// or unknown visitor roles, increments version monotonically on success,
    /// and emits audited `EVENT_PROFILE_SET` records.
    #[test]
    fn profile_store_owner_gating_and_version_monotonicity(
        agent_majority in any::<bool>(),
        presence_emphasis in any::<bool>(),
        cadence in 1u64..=86_400u64,
        prominence in arb_prominence(),
        now in 1_000u64..=10_000_000u64,
        non_owner in "[a-z]{3,10}",
    ) {
        prop_assume!(non_owner != "alice");

        let mut registry = RoleRegistry::new("world-alpha");
        let _ = registry.upsert(starter_visitor_role(), "alice", now);

        let mut store = ProfileStore::new("world-alpha", "alice");
        prop_assert_eq!(store.version(), 0);
        prop_assert_eq!(store.profile(), &WorldProfile::ordinary());

        let candidate = WorldProfile {
            agent_majority,
            visitor_role: VISITOR_ROLE.to_owned(),
            visitor_defaults: VisitorDefaults {
                presence_emphasis,
                summary_cadence_secs: cadence,
                review_prominence: prominence,
            },
            population: Default::default(),
        };

        // Non-owner is always refused without changing version.
        let denied = store.set(&registry, &non_owner, candidate.clone(), now);
        prop_assert_eq!(denied, Err(VisitorError::NotOwner));
        prop_assert_eq!(store.version(), 0);
        prop_assert_eq!(VisitorError::NotOwner.code(), "not_owner");

        // Zero cadence is refused with BadProfile even for owner.
        let mut zero_cadence = candidate.clone();
        zero_cadence.visitor_defaults.summary_cadence_secs = 0;
        let bad = store.set(&registry, "alice", zero_cadence, now + 1);
        prop_assert_eq!(bad, Err(VisitorError::BadProfile));
        prop_assert_eq!(store.version(), 0);

        // Unknown role is refused with UnknownRole even for owner.
        let mut missing_role = candidate.clone();
        missing_role.visitor_role = "nonexistent-role".to_owned();
        let unk = store.set(&registry, "alice", missing_role, now + 2);
        prop_assert_eq!(unk, Err(VisitorError::UnknownRole));
        prop_assert_eq!(store.version(), 0);

        // Valid owner update succeeds and bumps version to 1.
        let v1 = store.set(&registry, "alice", candidate.clone(), now + 3);
        prop_assert_eq!(v1, Ok(1));
        prop_assert_eq!(store.version(), 1);
        prop_assert_eq!(store.profile(), &candidate);
        prop_assert!(store.events().iter().all(|e| e.kind == EVENT_PROFILE_SET));
        prop_assert_eq!(store.events().len(), 4);

        // JSON export round-trips back to the stored WorldProfile.
        // Current contract (agent_majority.rs `ProfileStore::to_json`):
        // the export is an envelope `{world, version, profile}` — the
        // profile lives under the `profile` key (production's own unit
        // test reads `json["profile"]` the same way).
        let exported = store.to_json();
        prop_assert_eq!(&exported["world"], &serde_json::json!("world-alpha"));
        prop_assert_eq!(&exported["version"], &serde_json::json!(1));
        let parsed: Result<WorldProfile, _> =
            serde_json::from_value(exported["profile"].clone());
        prop_assert_eq!(parsed.ok(), Some(candidate));

        // Strict deny_unknown_fields rejects unexpected keys in JSON.
        let mut extra = BTreeMap::new();
        extra.insert("unknown_field".to_owned(), "x".to_owned());
        if let Ok(bad_json) = serde_json::to_string(&extra) {
            let rejected: Result<WorldProfile, _> = serde_json::from_str(&bad_json);
            prop_assert!(rejected.is_err());
        }
    }
}
