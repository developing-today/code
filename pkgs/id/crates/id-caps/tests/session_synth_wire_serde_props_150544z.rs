//! Property-based tests for `id_caps::session_synth::wire_serde` lossless
//! TOML/JSON round-trips on `CapExprToml`, `CapRequirementsToml`,
//! `CapOfferSetWire`, `ContractVersionWire`, and `PlatformDeclarationWire`.

use std::collections::BTreeMap;

use id_caps::cap_expr::{CapExpr, CapOfferSet, CapRequirementsDoc, OptionalClause, ParamVal};
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_declaration::PlatformDeclaration;
use id_caps::session_synth::wire_serde::{
    CapExprToml, CapOfferSetWire, CapRequirementsToml, ContractVersionWire,
    PlatformDeclarationWire,
};
use proptest::prelude::*;

fn arb_param_val() -> impl Strategy<Value = ParamVal> {
    prop_oneof![
        "[a-z0-9_\\-\\.]{1,16}".prop_map(ParamVal::Str),
        (-10_000i64..=10_000i64).prop_map(ParamVal::Int),
        any::<bool>().prop_map(ParamVal::Bool),
        prop::collection::vec("[a-z0-9_\\-]{1,10}", 0..=4).prop_map(ParamVal::StrList),
    ]
}

fn arb_params() -> impl Strategy<Value = BTreeMap<String, ParamVal>> {
    prop::collection::btree_map("[a-z][a-z0-9_]{1,10}", arb_param_val(), 0..=4)
}

fn arb_cap_expr() -> impl Strategy<Value = CapExpr> {
    let leaf = ("[a-z][a-z0-9_\\.]{2,14}", arb_params())
        .prop_map(|(cap, params)| CapExpr::Atom { cap, params });
    leaf.prop_recursive(3, 16, 4, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..=4).prop_map(CapExpr::AllOf),
            prop::collection::vec(inner, 0..=4).prop_map(CapExpr::AnyOf),
        ]
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_cap_expr_toml_roundtrips_through_domain_and_json(
        expr in arb_cap_expr(),
    ) {
        let wire = CapExprToml::from_cap_expr(&expr);
        let back = wire.to_cap_expr();
        prop_assert_eq!(back.as_ref().ok(), Some(&expr));

        let json_res = serde_json::to_string(&wire);
        prop_assert!(json_res.is_ok());
        if let Ok(json) = json_res {
            let decoded: Result<CapExprToml, _> = serde_json::from_str(&json);
            prop_assert!(decoded.is_ok());
            if let Ok(wire2) = decoded {
                prop_assert_eq!(wire2.to_cap_expr().ok(), Some(expr));
            }
        }
    }

    #[test]
    fn prop_cap_requirements_toml_roundtrips_with_optional_clauses(
        required in arb_cap_expr(),
        opt_expr in arb_cap_expr(),
        clause_id in "[a-z][a-z0-9_\\-]{1,12}",
        note in prop::option::of("[a-z ]{1,24}"),
    ) {
        let doc = CapRequirementsDoc {
            schema_version: 1,
            required,
            optional: vec![OptionalClause {
                id: clause_id,
                expr: opt_expr,
                degrade_note: note,
            }],
        };
        let wire = CapRequirementsToml::from_requirements_doc(&doc);
        prop_assert_eq!(wire.to_requirements_doc().ok(), Some(doc));
    }

    #[test]
    fn prop_cap_offer_set_wire_and_contract_version_roundtrip(
        caps in prop::collection::btree_map("[a-z][a-z0-9_\\.]{2,12}", arb_params(), 0..=5),
        major in any::<u32>(),
        minor in any::<u32>(),
    ) {
        let offer = CapOfferSet { caps };
        let wire = CapOfferSetWire::from_offer_set(&offer);
        prop_assert_eq!(wire.to_offer_set(), offer);

        let cv = ContractVersion { major: major, minor: minor };
        let cv_wire = ContractVersionWire::from(cv);
        let cv_back = ContractVersion::from(cv_wire);
        prop_assert_eq!(cv_back, cv);
    }

    #[test]
    fn prop_platform_declaration_wire_roundtrips_and_rejects_bad_hex(
        identity in prop::array::uniform32(any::<u8>()),
        epoch in any::<u64>(),
        major in 1u32..=10u32,
        minor in 0u32..=50u32,
        issued_at in 1u64..=100_000u64,
        ttl in prop::option::of(1u64..=100_000u64),
    ) {
        let decl = PlatformDeclaration {
            format_version: 1,
            platform: "tui-client".to_owned(),
            identity: ProviderIdentity(identity),
            epoch,
            version: ContractVersion { major: major, minor: minor },
            issued_at,
            expires_at: ttl.map(|d| issued_at.saturating_add(d)),
            components: vec!["renderer".to_owned()],
            offered_capabilities: vec!["Screen".to_owned(), "Key".to_owned()],
            reserved_extensions: Vec::new(),
        };
        let mut wire = PlatformDeclarationWire::from_declaration(&decl);
        prop_assert_eq!(wire.identity_hex.len(), 64);
        prop_assert_eq!(wire.to_declaration().ok(), Some(decl));

        // Truncated or non-hex identity must fail closed.
        wire.identity_hex = "zz-not-valid-hex".to_owned();
        prop_assert!(wire.to_declaration().is_err());
    }
}
