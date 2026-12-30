#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Integration property-based tests for `id_caps::roc_cap_req` (#21984, #20785, #4403).

use std::collections::BTreeMap;

use proptest::prelude::*;

use id_caps::cap_expr::{CapExpr, CapRequirementsDoc, OptionalClause, ParamVal};
use id_caps::roc_cap_req::{
    compose_capability_declarations, generate_cap_req, generate_cap_result,
};
use id_caps::world_caps::PurityLevel;

const ALL_PURITY_LEVELS: [PurityLevel; 7] = [
    PurityLevel::L1Pure,
    PurityLevel::L2ReproducibleWithDeps,
    PurityLevel::L3JournalPure,
    PurityLevel::L4GraphContained,
    PurityLevel::L5FetchImpure,
    PurityLevel::L6GathererPipeline,
    PurityLevel::UnscopedImpure,
];

fn purity_strategy() -> impl Strategy<Value = PurityLevel> {
    prop::sample::select(&ALL_PURITY_LEVELS[..])
}

/// Request providers with proven scalar U64 result metadata (`time.now`, `random.u64`).
fn scalar_result_cap_strategy() -> impl Strategy<Value = &'static str> {
    prop_oneof![Just("time.now"), Just("random.u64")]
}

fn make_doc(required: &[&str], optional: &[&str]) -> CapRequirementsDoc {
    CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AllOf(required.iter().map(|c| CapExpr::atom(*c)).collect()),
        optional: optional
            .iter()
            .enumerate()
            .map(|(idx, c)| OptionalClause {
                id: format!("opt_{idx}"),
                expr: CapExpr::atom(*c),
                degrade_note: None,
            })
            .collect(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// `compose_capability_declarations` is atomic and consistent with
    /// `generate_cap_req` / `generate_cap_result`: empty + `L1Pure` returns `Ok(None)`,
    /// empty + non-`L1Pure` fails closed, and non-empty valid scalar surfaces
    /// return `Ok(Some(pair))` with exact 1-to-1 `Req<HEX>` / `Got<HEX>` bijection
    /// plus `Refused({ code : Str })`.
    #[test]
    fn compose_atomicity_and_req_got_tag_bijection(
        req_caps in prop::collection::vec(scalar_result_cap_strategy(), 0..8),
        opt_caps in prop::collection::vec(scalar_result_cap_strategy(), 0..6),
        purity in purity_strategy(),
    ) {
        let doc = make_doc(&req_caps, &opt_caps);
        let req_res = generate_cap_req(&doc, purity);
        let res_res = generate_cap_result(&doc, purity);
        let composed = compose_capability_declarations(&doc, purity);

        let is_empty = req_caps.is_empty() && opt_caps.is_empty();
        if is_empty {
            if purity == PurityLevel::L1Pure {
                prop_assert_eq!(req_res.unwrap(), "");
                prop_assert_eq!(res_res.unwrap(), "");
                prop_assert_eq!(composed.unwrap(), None);
            } else {
                prop_assert!(req_res.is_err());
                prop_assert!(res_res.is_err());
                prop_assert!(composed.is_err());
            }
            return Ok(());
        }

        match composed {
            Ok(Some(pair)) => {
                prop_assert_eq!(&pair.cap_req, &req_res.unwrap());
                prop_assert_eq!(&pair.cap_result, &res_res.unwrap());
                prop_assert!(pair.cap_result.contains("Refused({ code : Str }),"), "condition must hold");

                let req_hexes: Vec<&str> = pair
                    .cap_req
                    .lines()
                    .filter_map(|l| l.strip_prefix("    Req"))
                    .map(|rest| rest.split('(').next().unwrap().trim_end_matches(','))
                    .collect();
                let got_hexes: Vec<&str> = pair
                    .cap_result
                    .lines()
                    .filter_map(|l| l.strip_prefix("    Got"))
                    .map(|rest| rest.split('(').next().unwrap())
                    .collect();
                prop_assert_eq!(req_hexes, got_hexes);
            }
            Ok(None) => prop_assert!(false, "non-empty surface must never return Ok(None)"),
            Err(_) => {
                // At least one side must have rejected (e.g. purity ceiling exceeded).
                prop_assert!(req_res.is_err() || res_res.is_err());
            }
        }
    }

    /// Purity admission is monotone: if a declaration succeeds at purity `p`,
    /// it succeeds with identical generated output at every `q >= p`.
    #[test]
    fn purity_admission_is_monotone_and_output_invariant(
        req_caps in prop::collection::vec(
            prop_oneof![Just("time.now"), Just("random.u64"), Just("http.fetch")],
            1..8,
        ),
        p_idx in 0usize..7,
        q_idx in 0usize..7,
    ) {
        let low = ALL_PURITY_LEVELS[p_idx.min(q_idx)];
        let high = ALL_PURITY_LEVELS[p_idx.max(q_idx)];
        let doc = make_doc(&req_caps, &[]);

        if let Ok(low_src) = generate_cap_req(&doc, low) {
            let high_src = generate_cap_req(&doc, high).unwrap();
            prop_assert_eq!(low_src, high_src);
        }
    }

    /// Unknown capability names, choice combinators (`AnyOf`/`Prefer`), scoped
    /// parameters, and unsupported schema versions fail closed before generation.
    #[test]
    fn unsupported_shapes_fail_closed(
        bad_cap in r"unknown\.[a-z0-9_]{1,16}",
        bad_schema in (2u32..1000u32),
        use_prefer in any::<bool>(),
    ) {
        let unknown_doc = make_doc(&[bad_cap.as_str()], &[]);
        prop_assert!(generate_cap_req(&unknown_doc, PurityLevel::UnscopedImpure).is_err());
        prop_assert!(compose_capability_declarations(&unknown_doc, PurityLevel::UnscopedImpure).is_err());

        let choice_expr = if use_prefer {
            CapExpr::Prefer(vec![CapExpr::atom("time.now")])
        } else {
            CapExpr::AnyOf(vec![CapExpr::atom("time.now")])
        };
        let choice_doc = CapRequirementsDoc {
            schema_version: 1,
            required: choice_expr,
            optional: vec![],
        };
        prop_assert!(generate_cap_req(&choice_doc, PurityLevel::UnscopedImpure).is_err());

        let mut params = BTreeMap::new();
        params.insert(
            "allow".to_owned(),
            ParamVal::StrList(vec!["example.com".to_owned()]),
        );
        let scoped_doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom_with_params("http.fetch", params),
            optional: vec![],
        };
        prop_assert!(generate_cap_req(&scoped_doc, PurityLevel::UnscopedImpure).is_err());

        let bad_ver_doc = CapRequirementsDoc {
            schema_version: bad_schema,
            required: CapExpr::atom("time.now"),
            optional: vec![],
        };
        prop_assert!(generate_cap_req(&bad_ver_doc, PurityLevel::UnscopedImpure).is_err());
    }
}
