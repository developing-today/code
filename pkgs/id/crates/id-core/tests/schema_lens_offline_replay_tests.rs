//! Offline-replay verification tests for [`id_core::schema_lens`]
//! (Refs #3447).
//!
//! These tests verify deterministic JSON projection/reversal, BLAKE3 domain
//! separation, wire-format fail-closed limits, nesting depth bounds,
//! field-name sanitization, lossy `Add`/`Remove` boundaries, and
//! `ConvertLens` pair-order hash sensitivity without touching disk or network.

use id_core::schema_lens::{
    AddLens, ConvertLens, FieldLensError, HeadLens, HoistLens, InLens, MapLens, PlanWireError,
    PlungeLens, RemoveLens, RenameError, RenameLens, SchemaPlan, SchemaPlanError, SchemaStep,
    SchemaStepError, WrapError, WrapLens,
};
use serde_json::{Value, json};

#[test]
fn rename_and_wrap_round_trip_and_domain_separated_hashes() {
    let rename = match RenameLens::new("a", "b") {
        Ok(lens) => lens,
        Err(err) => {
            assert_eq!(err, RenameError::InvalidField, "unexpected rename error");
            return;
        }
    };
    let wrap = match WrapLens::new("a", "b") {
        Ok(lens) => lens,
        Err(err) => {
            assert_eq!(err, WrapError::InvalidDeclaration, "unexpected wrap error");
            return;
        }
    };
    assert_ne!(rename.lens_hash(), wrap.lens_hash());

    let src = json!({"a": 42, "keep": "ok"});
    let projected = rename.project(&src);
    assert_eq!(projected, Ok(json!({"b": 42, "keep": "ok"})));
    if let Ok(val) = projected {
        assert_eq!(rename.reverse(&val), Ok(src.clone()));
    }

    // Collision refusal: destination already exists.
    let colliding = json!({"a": 1, "b": 2});
    assert_eq!(
        rename.project(&colliding),
        Err(RenameError::DestinationExists)
    );

    // Wrap round-trip and extra-member refusal on reverse.
    let wrapped = wrap.project(&src);
    assert_eq!(wrapped, Ok(json!({"b": {"a": 42}, "keep": "ok"})));
    if let Ok(val) = wrapped {
        assert_eq!(wrap.reverse(&val), Ok(src));
    }
    let extra_wrapper = json!({"b": {"a": 42, "extra": true}});
    assert_eq!(wrap.reverse(&extra_wrapper), Err(WrapError::InvalidWrapper));
}

#[test]
fn convert_lens_bijection_and_pair_order_hash_sensitivity() {
    let pairs_ab = vec![(json!("todo"), json!(0)), (json!("done"), json!(1))];
    let pairs_ba = vec![(json!("done"), json!(1)), (json!("todo"), json!(0))];

    let lens_ab = match ConvertLens::new("state", pairs_ab) {
        Ok(lens) => lens,
        Err(_) => {
            assert!(false, "valid bijection should construct");
            return;
        }
    };
    let lens_ba = match ConvertLens::new("state", pairs_ba) {
        Ok(lens) => lens,
        Err(_) => {
            assert!(false, "reordered bijection should construct");
            return;
        }
    };

    // Current behavior: pair order changes BLAKE3 lens_hash even for identical bijections.
    assert_ne!(lens_ab.lens_hash(), lens_ba.lens_hash());

    let input = json!({"state": "todo", "id": 7});
    let proj_ab = lens_ab.project(&input);
    let proj_ba = lens_ba.project(&input);
    assert_eq!(proj_ab, Ok(json!({"state": 0, "id": 7})));
    assert_eq!(proj_ab, proj_ba);
    if let Ok(val) = proj_ab {
        assert_eq!(lens_ab.reverse(&val), Ok(input));
    }

    // Duplicate target or non-scalar values are refused.
    assert_eq!(
        ConvertLens::new(
            "state",
            vec![(json!("a"), json!(1)), (json!("b"), json!(1))]
        ),
        Err(FieldLensError::InvalidDeclaration)
    );
    assert_eq!(
        ConvertLens::new("state", vec![(json!([1]), json!(1))]),
        Err(FieldLensError::InvalidDeclaration)
    );
}

#[test]
fn add_and_remove_lossy_boundaries_and_key_order_invariant_default_hash() {
    let mut map_a = serde_json::Map::new();
    map_a.insert("x".to_owned(), json!(1));
    map_a.insert("y".to_owned(), json!(2));
    let mut map_b = serde_json::Map::new();
    map_b.insert("y".to_owned(), json!(2));
    map_b.insert("x".to_owned(), json!(1));

    let add_a = AddLens::new("meta", Value::Object(map_a));
    let add_b = AddLens::new("meta", Value::Object(map_b));
    assert!(add_a.is_ok() && add_b.is_ok());
    if let (Ok(la), Ok(lb)) = (add_a, add_b) {
        assert_eq!(la.lens_hash(), lb.lens_hash());
        // Edits to an added field are dropped on reverse.
        let edited = json!({"keep": "v", "meta": {"x": 999}});
        assert_eq!(la.reverse(&edited), Ok(json!({"keep": "v"})));
    }

    let rem = RemoveLens::new("legacy", json!("default-val"));
    assert!(rem.is_ok());
    if let Ok(lens) = rem {
        let orig = json!({"keep": 1, "legacy": "custom-val"});
        let projected = lens.project(&orig);
        assert_eq!(projected, Ok(json!({"keep": 1})));
        if let Ok(val) = projected {
            assert_eq!(
                lens.reverse(&val),
                Ok(json!({"keep": 1, "legacy": "default-val"}))
            );
        }
    }
}

#[test]
fn hoist_plunge_and_head_round_trip_and_shape_refusals() {
    let hoist = HoistLens::new("box", "item");
    let plunge = PlungeLens::new("box", "item");
    let head = HeadLens::new("tags");
    assert!(hoist.is_ok() && plunge.is_ok() && head.is_ok());

    if let (Ok(h), Ok(p), Ok(hd)) = (hoist, plunge, head) {
        assert_ne!(h.lens_hash(), p.lens_hash());

        let plan = SchemaPlan::new(vec![SchemaStep::Hoist(h), SchemaStep::Head(hd)]);
        assert!(plan.is_ok());
        if let Ok(plan) = plan {
            let input = json!({"box": {"item": "ok"}, "tags": ["v1"]});
            let projected = plan.project(&input);
            assert_eq!(
                projected,
                Ok(json!({"box": {}, "item": "ok", "tags": "v1"}))
            );
            if let Ok(val) = projected {
                assert_eq!(plan.reverse(&val), Ok(input));
            }

            // Empty or multi-element arrays are refused by HeadLens.
            let bad_empty = json!({"box": {"item": "ok"}, "tags": []});
            assert!(matches!(
                plan.project(&bad_empty),
                Err(SchemaPlanError::Step {
                    index: 1,
                    reason: SchemaStepError::Field(FieldLensError::WrongShape),
                })
            ));
            let bad_two = json!({"box": {"item": "ok"}, "tags": ["a", "b"]});
            assert!(matches!(
                plan.project(&bad_two),
                Err(SchemaPlanError::Step {
                    index: 1,
                    reason: SchemaStepError::Field(FieldLensError::WrongShape),
                })
            ));
        }
    }
}

#[test]
fn nested_in_and_map_plans_preserve_order_and_report_failing_element_index() {
    let inner_rename = RenameLens::new("old", "new");
    assert!(inner_rename.is_ok());
    if let Ok(rn) = inner_rename {
        let inner_plan = SchemaPlan::new(vec![SchemaStep::Rename(rn)]);
        assert!(inner_plan.is_ok());
        if let Ok(ip) = inner_plan {
            let in_lens = InLens::new("cfg", ip.clone());
            let map_lens = MapLens::new("items", ip);
            assert!(in_lens.is_ok() && map_lens.is_ok());
            if let (Ok(il), Ok(ml)) = (in_lens, map_lens) {
                assert_ne!(il.lens_hash(), ml.lens_hash());
                let outer = SchemaPlan::new(vec![SchemaStep::In(il), SchemaStep::Map(ml)]);
                assert!(outer.is_ok());
                if let Ok(plan) = outer {
                    assert_eq!(plan.depth(), 2);
                    let src = json!({
                        "cfg": {"old": true},
                        "items": [{"old": 1}, {"old": 2}]
                    });
                    let projected = plan.project(&src);
                    assert_eq!(
                        projected,
                        Ok(json!({
                            "cfg": {"new": true},
                            "items": [{"new": 1}, {"new": 2}]
                        }))
                    );
                    if let Ok(val) = projected {
                        assert_eq!(plan.reverse(&val), Ok(src));
                    }

                    // Second element fails -> exact element index 1 reported.
                    let bad = json!({
                        "cfg": {"old": true},
                        "items": [{"old": 1}, {"missing": 2}]
                    });
                    assert!(matches!(
                        plan.project(&bad),
                        Err(SchemaPlanError::Step {
                            index: 1,
                            reason: SchemaStepError::Map { element: 1, .. },
                        })
                    ));
                }
            }
        }
    }
}

#[test]
fn plan_wire_round_trip_whitespace_invariance_and_fail_closed_limits() {
    let rn = RenameLens::new("from", "to");
    assert!(rn.is_ok());
    if let Ok(rn) = rn {
        let plan = SchemaPlan::new(vec![SchemaStep::Rename(rn)]);
        assert!(plan.is_ok());
        if let Ok(plan) = plan {
            let compact = plan.to_json();
            assert!(compact.is_ok());
            if let Ok(bytes) = compact {
                let decoded = SchemaPlan::from_json(&bytes);
                assert_eq!(decoded, Ok(plan.clone()));
                if let Ok(val) = serde_json::from_slice::<Value>(&bytes) {
                    if let Ok(pretty) = serde_json::to_vec_pretty(&val) {
                        let decoded_pretty = SchemaPlan::from_json(&pretty);
                        assert!(decoded_pretty.is_ok());
                        if let Ok(dp) = decoded_pretty {
                            assert_eq!(dp.plan_hash(), plan.plan_hash());
                        }
                    }
                }
            }
        }
    }

    // Oversized payload (> 32 KiB) refused before JSON parsing.
    let oversized = vec![b' '; 32 * 1024 + 1];
    assert_eq!(
        SchemaPlan::from_json(&oversized),
        Err(PlanWireError::TooLarge)
    );

    // Unsupported format refused.
    let bad_fmt = br#"{"format":"id.schema-lens.plan.v999","steps":[]}"#;
    assert_eq!(
        SchemaPlan::from_json(bad_fmt),
        Err(PlanWireError::UnsupportedFormat)
    );

    // Unknown top-level field refused via deny_unknown_fields.
    let unknown_field = br#"{"format":"id.schema-lens.plan.v1","steps":[],"extra":1}"#;
    assert_eq!(
        SchemaPlan::from_json(unknown_field),
        Err(PlanWireError::InvalidJson)
    );

    // Empty steps refused.
    let empty_steps = br#"{"format":"id.schema-lens.plan.v1","steps":[]}"#;
    assert_eq!(
        SchemaPlan::from_json(empty_steps),
        Err(PlanWireError::InvalidLength)
    );
}

#[test]
fn plan_depth_limit_rejects_excessive_nesting() {
    let rn = RenameLens::new("a", "b");
    assert!(rn.is_ok());
    if let Ok(rn) = rn {
        let mut current = match SchemaPlan::new(vec![SchemaStep::Rename(rn)]) {
            Ok(p) => p,
            Err(_) => {
                assert!(false, "base plan should construct");
                return;
            }
        };
        let mut hit_limit = false;
        for _ in 0..16 {
            match InLens::new("nested", current.clone()) {
                Ok(in_lens) => match SchemaPlan::new(vec![SchemaStep::In(in_lens)]) {
                    Ok(next) => current = next,
                    Err(_) => {
                        assert!(false, "wrapping valid InLens should succeed");
                        return;
                    }
                },
                Err(FieldLensError::InvalidDeclaration) => {
                    hit_limit = true;
                    break;
                }
                Err(_) => {
                    assert!(false, "expected InvalidDeclaration at depth limit");
                    return;
                }
            }
        }
        assert!(hit_limit, "nesting should hit MAX_PLAN_DEPTH");
    }
}

#[test]
fn plan_project_and_reverse_are_pure_and_do_not_mutate_on_mid_plan_failure() {
    let s1 = RenameLens::new("a", "b");
    let s2 = RenameLens::new("missing", "c");
    assert!(s1.is_ok() && s2.is_ok());
    if let (Ok(r1), Ok(r2)) = (s1, s2) {
        let plan = SchemaPlan::new(vec![SchemaStep::Rename(r1), SchemaStep::Rename(r2)]);
        assert!(plan.is_ok());
        if let Ok(plan) = plan {
            let input = json!({"a": 10});
            let snapshot = input.clone();
            let res_1 = plan.project(&input);
            let res_2 = plan.project(&input);
            assert_eq!(
                res_1,
                Err(SchemaPlanError::Step {
                    index: 1,
                    reason: SchemaStepError::Rename(RenameError::MissingSource),
                })
            );
            assert_eq!(res_1, res_2);
            assert_eq!(input, snapshot);
        }
    }
}

#[test]
fn field_name_validation_rejects_empty_control_chars_and_overlong_names() {
    let max_ok = "k".repeat(128);
    let overlong = "k".repeat(129);
    assert!(RenameLens::new(&max_ok, "dest").is_ok());
    assert_eq!(
        RenameLens::new(&overlong, "dest"),
        Err(RenameError::InvalidField)
    );
    assert_eq!(RenameLens::new("", "dest"), Err(RenameError::InvalidField));
    assert_eq!(
        RenameLens::new("a\nb", "dest"),
        Err(RenameError::InvalidField)
    );
    assert_eq!(
        RenameLens::new("a\x00b", "dest"),
        Err(RenameError::InvalidField)
    );
    assert_eq!(
        RenameLens::new("a\x1bb", "dest"),
        Err(RenameError::InvalidField)
    );
    assert_eq!(
        HeadLens::new(&overlong),
        Err(FieldLensError::InvalidDeclaration)
    );
}
