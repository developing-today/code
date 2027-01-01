//! ABI drift-audit boundary (`Refs #20792`, `Refs #20785`): this Rust
//! integration test exercises in-process `id-pg` query AST serde contracts
//! (`pkgs/id/crates/id-pg/src/lib.rs`) with zero `extern "C"`,
//! `#[no_mangle]`, or `roc_fx_*` FFI exports; Roc host ABI contracts remain
//! governed by `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc`.
//!
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_pg::{
    CountPref, Direction, FilterExpr, FilterLeaf, FilterOp, Method, OrderKey, Pagination,
    SelectItem, Target, Value,
};

#[test]
fn query_ast_components_roundtrip_via_serde_json() {
    let method: Method =
        serde_json::from_str(&serde_json::to_string(&Method::Get).unwrap()).unwrap();
    assert_eq!(method, Method::Get);

    let target = Target::Collection("items".to_owned());
    let target_rt: Target = serde_json::from_str(&serde_json::to_string(&target).unwrap()).unwrap();
    assert_eq!(target_rt, target);

    let select = vec![
        SelectItem::Column("id".to_owned()),
        SelectItem::Embed {
            relation: "tags".to_owned(),
            items: vec![SelectItem::Column("label".to_owned())],
        },
    ];
    let select_rt: Vec<SelectItem> =
        serde_json::from_str(&serde_json::to_string(&select).unwrap()).unwrap();
    assert_eq!(select_rt, select);

    let expr = FilterExpr::And(vec![
        FilterExpr::Leaf(FilterLeaf {
            column: "status".to_owned(),
            op: FilterOp::Eq,
            value: Value::Text("active".to_owned()),
        }),
        FilterExpr::Not(Box::new(FilterExpr::Leaf(FilterLeaf {
            column: "deleted".to_owned(),
            op: FilterOp::IsNull,
            value: Value::Bool(false),
        }))),
    ]);
    let expr_rt: FilterExpr = serde_json::from_str(&serde_json::to_string(&expr).unwrap()).unwrap();
    assert_eq!(expr_rt, expr);

    let order = OrderKey {
        column: "id".to_owned(),
        direction: Direction::Desc,
    };
    let order_rt: OrderKey = serde_json::from_str(&serde_json::to_string(&order).unwrap()).unwrap();
    assert_eq!(order_rt, order);

    let page = Pagination::Keyset {
        cursor: vec![Value::Int(42)],
    };
    let page_rt: Pagination = serde_json::from_str(&serde_json::to_string(&page).unwrap()).unwrap();
    assert_eq!(page_rt, page);

    let count: CountPref =
        serde_json::from_str(&serde_json::to_string(&CountPref::Exact).unwrap()).unwrap();
    assert_eq!(count, CountPref::Exact);
}
