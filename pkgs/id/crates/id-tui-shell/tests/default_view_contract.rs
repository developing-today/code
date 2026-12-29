#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_tui_shell::default_view::{DefaultViewPage, REGION_EXPLORE_GRAPH, TuiBreakpoint};

#[test]
fn default_view_pages_resolve_by_shortcut_and_token() {
    assert!(!REGION_EXPLORE_GRAPH.is_empty());
    assert_eq!(DefaultViewPage::ALL.len(), 5);

    for page in DefaultViewPage::ALL {
        assert!(!page.id().is_empty());
        assert!(!page.label().is_empty());
        assert_eq!(DefaultViewPage::from_key_char(page.shortcut()), Some(page));
        assert_eq!(DefaultViewPage::from_token(page.id()), Some(page));
    }
    assert_eq!(DefaultViewPage::from_key_char('z'), None);
}

#[test]
fn tui_breakpoints_classify_terminal_widths_monotonically() {
    let sm = TuiBreakpoint::from_cols(60);
    let xl = TuiBreakpoint::from_cols(200);
    assert_ne!(sm, xl);
    assert!(!sm.as_str().is_empty());
    assert!(!xl.as_str().is_empty());
}
