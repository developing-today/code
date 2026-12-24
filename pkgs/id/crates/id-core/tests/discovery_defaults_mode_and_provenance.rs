#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::discovery::{DefaultsMode, DefaultsProvenance, DefaultsSource, defaults_provenance};

#[test]
fn defaults_mode_and_provenance_describe_format_stably() {
    assert_eq!(DefaultsMode::default(), DefaultsMode::Append);
    assert_eq!(DefaultsMode::Append.as_str(), "append");
    assert_eq!(DefaultsMode::Replace.as_str(), "replace");

    let consts = DefaultsProvenance {
        source: DefaultsSource::ConstsOnly,
        sha256: None,
        mode: None,
    };
    assert_eq!(consts.describe(), "defaults: consts");

    let from_file = DefaultsProvenance {
        source: DefaultsSource::File,
        sha256: Some("deadbeef".to_owned()),
        mode: Some(DefaultsMode::Replace),
    };
    assert_eq!(
        from_file.describe(),
        "defaults: file sha256=deadbeef mode=replace"
    );

    assert!(!defaults_provenance().describe().is_empty());
}
