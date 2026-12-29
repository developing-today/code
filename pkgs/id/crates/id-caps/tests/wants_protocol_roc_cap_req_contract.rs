//! Contract tests locking the `roc_cap_req` closed-union compiler seam against
//! `WANTS_PROTOCOL.md` (`pkgs/id/crates/id-caps`).
//!
//! Covers:
//! - Pure-profile (`PurityLevel::L1Pure`) empty-surface omission (`""` / `None`)
//!   vs fail-closed rejection of empty surfaces at non-pure levels.
//! - Deterministic hex-tag encoding (`Req<HEX>`, `Got<HEX>`) and canonical
//!   lexicographical tag ordering independent of declaration order or duplicates.
//! - Required vs optional argument Roc types (`Str`, `U64`, `[Absent, Present(T)]`)
//!   and fail-closed rejection of nested JSON `Object`/`Array` arguments.
//! - Atomic pair composition (`compose_capability_declarations`): succeeds only
//!   when both request and scalar `U64` result schemas exist (`time.now`,
//!   `random.u64`), never emitting a partial pair when result metadata is absent.
//! - Fail-closed rejection of non-Request providers (`Subscription`, `Event`,
//!   `PlatformModule`), `AnyOf`/`Prefer` choice expressions, scoped parameters,
//!   unknown/misspelled names, `RegistryProbe`, and unsupported schema versions.
//! - Full `PROVIDER_REGISTRY` purity lattice monotonicity check and `proptest!`
//!   invariants for hex-tag injectivity and order/duplicate invariance.

use std::collections::BTreeMap;

use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapRequirementsDoc, OptionalClause, ParamVal,
};
use id_caps::roc_cap_req::{
    RocCapabilityDeclarations, compose_capability_declarations, generate_cap_req,
    generate_cap_result,
};
use id_caps::world_caps::{
    ArgumentSchema, ArgumentType, PROVIDER_REGISTRY, ProviderKind, PurityLevel,
};
use proptest::prelude::*;

fn req_doc(caps: &[&str]) -> CapRequirementsDoc {
    CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(caps.iter().map(|cap| CapExpr::atom(*cap)).collect()),
        optional: Vec::new(),
    }
}

fn hex_upper(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for byte in input.bytes() {
        let hi = byte >> 4;
        let lo = byte & 0x0f;
        let to_hex = |nibble: u8| match nibble {
            0..=9 => char::from(b'0' + nibble),
            _ => char::from(b'A' + (nibble - 10)),
        };
        out.push(to_hex(hi));
        out.push(to_hex(lo));
    }
    out
}

#[test]
fn empty_surface_omits_module_only_at_l1_pure_and_fails_closed_otherwise() -> Result<(), String> {
    let empty = req_doc(&[]);
    assert_eq!(
        generate_cap_req(&empty, PurityLevel::L1Pure).map_err(|err| format!("{err}"))?,
        ""
    );
    assert_eq!(
        generate_cap_result(&empty, PurityLevel::L1Pure).map_err(|err| format!("{err}"))?,
        ""
    );
    assert_eq!(
        compose_capability_declarations(&empty, PurityLevel::L1Pure)
            .map_err(|err| format!("{err}"))?,
        None
    );

    for non_pure in [
        PurityLevel::L2ReproducibleWithDeps,
        PurityLevel::L3JournalPure,
        PurityLevel::L4GraphContained,
        PurityLevel::L5FetchImpure,
        PurityLevel::L6GathererPipeline,
        PurityLevel::UnscopedImpure,
    ] {
        assert!(generate_cap_req(&empty, non_pure).is_err());
        assert!(generate_cap_result(&empty, non_pure).is_err());
        assert!(compose_capability_declarations(&empty, non_pure).is_err());
    }
    Ok(())
}

#[test]
fn composed_pair_for_proven_scalar_providers_matches_exact_golden_contract() -> Result<(), String> {
    let input = req_doc(&["time.now", "random.u64"]);
    let composed = compose_capability_declarations(&input, PurityLevel::UnscopedImpure)
        .map_err(|err| format!("{err}"))?;

    let expected = RocCapabilityDeclarations {
        // Current generator output indents entries by four spaces
        // (line-continuation literals would strip that indentation).
        cap_req: String::from(
            "# Generated from PROVIDER_REGISTRY; not a capability grant.\nCapReq := [\n    Req72616E646F6D2E753634,\n    Req74696D652E6E6F77,\n].{}\n",
        ),
        cap_result: String::from(
            "# Typed result declaration; not a wire decoder or grant.\nCapResult := [\n    Got72616E646F6D2E753634({ value : U64 }),\n    Got74696D652E6E6F77({ now : U64 }),\n    Refused({ code : Str }),\n].{}\n",
        ),
    };
    assert_eq!(composed, Some(expected));
    Ok(())
}

#[test]
fn optional_clauses_merge_into_request_surface_and_stay_purity_gated() -> Result<(), String> {
    let mut doc = req_doc(&["time.now"]);
    doc.optional.push(OptionalClause {
        id: String::from("opt_history"),
        expr: CapExpr::atom("chat.history"),
        degrade_note: Some(String::from("skip history if absent")),
    });

    let generated =
        generate_cap_req(&doc, PurityLevel::UnscopedImpure).map_err(|err| format!("{err}"))?;
    let expected_chat_tag = format!("Req{}", hex_upper("chat.history"));
    let expected_time_tag = format!("Req{}", hex_upper("time.now"));
    assert!(generated.contains(&expected_chat_tag));
    assert!(generated.contains("count : [Absent, Present(U64)]"));
    assert!(generated.contains(&expected_time_tag));

    // Optional capabilities cannot bypass the declared purity ceiling.
    let err = generate_cap_req(&doc, PurityLevel::L1Pure);
    assert!(err.is_err());
    if let Err(e) = err {
        assert!(format!("{e}").contains("exceeds declared purity"));
    }
    Ok(())
}

#[test]
fn non_request_providers_nested_args_and_unknown_result_schemas_fail_closed() {
    // Subscription, Event, and PlatformModule are refused.
    for non_req in ["time.tick", "players", "form.result", "RocCap", "Key"] {
        assert!(
            generate_cap_req(&req_doc(&[non_req]), PurityLevel::UnscopedImpure).is_err(),
            "non-request provider {non_req} must fail closed"
        );
    }

    // Nested JSON object/array arguments fail closed (e.g., kv.set).
    let nested_err = generate_cap_req(&req_doc(&["kv.set"]), PurityLevel::UnscopedImpure);
    assert!(nested_err.is_err());
    if let Err(e) = nested_err {
        assert!(format!("{e}").contains("nested JSON"));
    }

    // Request provider with scalar args but no proven scalar result schema
    // succeeds for generate_cap_req, but fails compose_capability_declarations
    // so no partial pair is ever returned.
    assert!(generate_cap_req(&req_doc(&["http.fetch"]), PurityLevel::UnscopedImpure).is_ok());
    let result_err = generate_cap_result(&req_doc(&["http.fetch"]), PurityLevel::UnscopedImpure);
    assert!(result_err.is_err());
    if let Err(e) = result_err {
        assert!(format!("{e}").contains("no typed result schema: http.fetch"));
    }
    assert!(
        compose_capability_declarations(&req_doc(&["http.fetch"]), PurityLevel::UnscopedImpure)
            .is_err()
    );
}

#[test]
fn choice_expressions_scoped_params_bad_names_and_bad_schema_version_fail_closed() {
    // AnyOf and Prefer require grant-aware composition.
    let any_of = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AnyOf(vec![CapExpr::atom("time.now"), CapExpr::atom("random.u64")]),
        optional: Vec::new(),
    };
    assert!(generate_cap_req(&any_of, PurityLevel::UnscopedImpure).is_err());

    let prefer = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::Prefer(vec![CapExpr::atom("time.now"), CapExpr::atom("random.u64")]),
        optional: Vec::new(),
    };
    assert!(generate_cap_req(&prefer, PurityLevel::UnscopedImpure).is_err());

    // Scoped capability parameters fail closed.
    let mut params = BTreeMap::new();
    params.insert(
        String::from("allow"),
        ParamVal::StrList(vec![String::from("example.com")]),
    );
    let scoped = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::atom_with_params("http.fetch", params),
        optional: Vec::new(),
    };
    let scoped_err = generate_cap_req(&scoped, PurityLevel::UnscopedImpure);
    assert!(scoped_err.is_err());
    if let Err(e) = scoped_err {
        assert!(format!("{e}").contains("scoped capability requires grant-aware composition"));
    }

    // Misspelled capability, wildcard, and test-only RegistryProbe fail closed.
    for bad in ["tiem.now", "*", "RegistryProbe"] {
        assert!(generate_cap_req(&req_doc(&[bad]), PurityLevel::UnscopedImpure).is_err());
    }

    // Unsupported schema version fails closed.
    let bad_ver = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION + 1,
        required: CapExpr::AllOf(vec![CapExpr::atom("time.now")]),
        optional: Vec::new(),
    };
    assert!(generate_cap_req(&bad_ver, PurityLevel::UnscopedImpure).is_err());
}

#[test]
fn registry_purity_lattice_admission_matches_manifest_min_purity() {
    let all_levels = [
        PurityLevel::L1Pure,
        PurityLevel::L2ReproducibleWithDeps,
        PurityLevel::L3JournalPure,
        PurityLevel::L4GraphContained,
        PurityLevel::L5FetchImpure,
        PurityLevel::L6GathererPipeline,
        PurityLevel::UnscopedImpure,
    ];

    for manifest in PROVIDER_REGISTRY.entries() {
        if manifest.name == "RegistryProbe" {
            assert!(
                generate_cap_req(&req_doc(&[manifest.name]), PurityLevel::UnscopedImpure).is_err()
            );
            continue;
        }
        if manifest.kind != ProviderKind::Request {
            assert!(
                generate_cap_req(&req_doc(&[manifest.name]), PurityLevel::UnscopedImpure).is_err()
            );
            continue;
        }
        let ArgumentSchema::JsonObject(args) = manifest.argument_schema else {
            assert!(
                generate_cap_req(&req_doc(&[manifest.name]), PurityLevel::UnscopedImpure).is_err()
            );
            continue;
        };
        if args
            .iter()
            .any(|arg| matches!(arg.value_type, ArgumentType::Object | ArgumentType::Array))
        {
            assert!(
                generate_cap_req(&req_doc(&[manifest.name]), PurityLevel::UnscopedImpure).is_err()
            );
            continue;
        }
        for level in all_levels {
            let admitted = generate_cap_req(&req_doc(&[manifest.name]), level).is_ok();
            assert_eq!(
                admitted,
                manifest.min_purity_level() <= level,
                "purity mismatch for {} at {level:?}",
                manifest.name
            );
        }
    }
}

proptest! {
    #[test]
    fn cap_req_and_cap_result_are_order_and_duplicate_invariant(
        caps in prop::collection::vec(
            prop::sample::select(&["time.now", "random.u64"][..]),
            1..=16,
        )
    ) {
        let raw_doc = req_doc(&caps);
        let mut canonical = caps.clone();
        canonical.sort_unstable();
        canonical.dedup();
        let canonical_doc = req_doc(&canonical);

        let raw_pair = compose_capability_declarations(&raw_doc, PurityLevel::UnscopedImpure);
        let canonical_pair = compose_capability_declarations(&canonical_doc, PurityLevel::UnscopedImpure);
        prop_assert!(raw_pair.is_ok());
        prop_assert!(canonical_pair.is_ok());
        if let (Ok(Some(a)), Ok(Some(b))) = (raw_pair, canonical_pair) {
            prop_assert_eq!(&a, &b);
            prop_assert_eq!(
                a.cap_req.lines().filter(|l| l.starts_with("    Req")).count(),
                canonical.len()
            );
            prop_assert_eq!(
                a.cap_result.lines().filter(|l| l.starts_with("    Got")).count(),
                canonical.len()
            );
            prop_assert!(a.cap_result.contains("    Refused({ code : Str }),"), "condition must hold");
        }
    }

    #[test]
    fn hex_tag_encoding_is_injective_for_distinct_capability_names(
        a in "[a-z][a-z0-9._]{0,24}",
        b in "[a-z][a-z0-9._]{0,24}",
    ) {
        prop_assert_eq!(hex_upper(&a) == hex_upper(&b), a == b);
    }
}
