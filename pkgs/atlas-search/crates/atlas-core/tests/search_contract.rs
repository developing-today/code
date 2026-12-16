//! Contract tests for `atlas_core::search`.

use atlas_core::search::{MESSAGE_TEXT_CAP, SearchMode, SearchOptions};

#[test]
fn search_mode_and_options_defaults() {
    assert_eq!(MESSAGE_TEXT_CAP, 50_000);
    assert_eq!(SearchMode::default(), SearchMode::Hybrid);

    for mode in [SearchMode::Fts, SearchMode::Vector, SearchMode::Hybrid] {
        assert_eq!(SearchMode::parse(mode.as_str()), Some(mode));
    }
    assert_eq!(SearchMode::parse("invalid"), None);

    let opts = SearchOptions::new("contract test query");
    assert_eq!(opts.query, "contract test query");
    assert_eq!(opts.mode, SearchMode::Hybrid);
}
