//! Contract tests for `../src/grid.rs` and `../src/screen.rs`.
//! Verifies total grid accessors and portable `"kind":"screen"` JSON used by
//! `plaza_view`/`plaza_layout` under `../../roc-world/ABI.md` (Plaza guest ABI v1);
//! calls Rust helpers directly without invoking Wasm ABI exports.

use plaza_sdk::grid::Grid;
use plaza_sdk::screen::{Screen, Style, box_edge, json_quote};

#[test]
fn grid_is_total_out_of_bounds_and_computes_neighbors4() {
    let mut g = Grid::new(4, 3, '.');
    assert!(g.in_bounds(3, 2));
    assert!(!g.in_bounds(4, 0));
    assert_eq!(g.index(1, 2), Some(9));
    assert_eq!(g.index(4, 2), None);
    assert_eq!(g.get(10, 10, '?'), '?');

    g.set(1, 1, '#');
    g.set(10, 10, '!');
    assert_eq!(g.count('#'), 1);
    assert_eq!(g.count('!'), 0);
    assert_eq!(g.neighbors4(1, 1), vec![(1, 0), (2, 1), (1, 2), (0, 1)]);
    assert_eq!(g.row(1), vec!['.', '#', '.', '.']);
    assert!(g.row(99).is_empty());
}

#[test]
fn screen_text_box_and_json_render_contract() {
    let mut scr = Screen::new(8, 3);
    scr.boxed(0, 0, 8, 3, "hi");
    scr.put_text(1, 1, "ok", Style::default());

    let plain = scr.render_plain();
    assert!(plain.contains("hi"));
    assert!(plain.contains("ok"));

    let json = scr.render_json();
    assert!(json.contains(r#""kind":"screen""#));
    assert!(json.contains(r#""version":1"#));
    assert_eq!(box_edge(4, ""), "+--+");
    assert_eq!(json_quote("hello"), r#""hello""#);
}
