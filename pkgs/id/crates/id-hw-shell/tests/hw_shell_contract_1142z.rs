//! Hardware shell capability statement and error-exclusion contract tests.
#![allow(missing_docs)]

use id_hw_shell::{CONTRACT_NAME, CONTRACT_VERSION, HwError, capability_statement};

#[test]
fn capability_statement_pins_minimal_frames_and_explicit_exclusions() {
    let stmt = capability_statement();
    assert_eq!(stmt["shell"], "id-hw-shell");
    assert_eq!(stmt["contract"]["name"], CONTRACT_NAME);
    assert_eq!(stmt["contract"]["version"], CONTRACT_VERSION);

    let sent = stmt["frames_sent"].as_array();
    assert!(sent.is_some_and(|arr| arr.len() == 2));
    assert_eq!(stmt["frames_sent"][0], "join");
    assert_eq!(stmt["frames_sent"][1], "form_result");

    let providers = stmt["providers_declared"].as_array();
    assert!(providers.is_some_and(Vec::is_empty));

    let exclusions = stmt["exclusions"].as_array();
    assert!(exclusions.is_some_and(|arr| arr.len() >= 4));
    let names: Vec<&str> = exclusions
        .into_iter()
        .flatten()
        .filter_map(|item| item["name"].as_str())
        .collect();
    assert!(names.contains(&"rich_rendering"));
    assert!(names.contains(&"free_text_entry"));
    assert!(names.contains(&"world_hosting"));
    assert!(names.contains(&"provider_offers"));
}

#[test]
fn hw_error_identifies_capability_exclusions_and_formats_clearly() {
    let excluded = HwError::FreeTextExcluded {
        field: "notes".to_owned(),
    };
    assert!(excluded.is_exclusion());
    assert!(excluded.to_string().contains("notes"));

    for non_exclusion in [
        HwError::NoChoicePresented,
        HwError::NoPresentationToken,
        HwError::UnknownAction("submit".to_owned()),
        HwError::UnknownField("missing".to_owned()),
        HwError::BadSelection {
            field: "choice".to_owned(),
        },
        HwError::MissingSelection {
            field: "confirm".to_owned(),
        },
        HwError::MalformedFrame("seq"),
        HwError::HostRefused("denied".to_owned()),
    ] {
        assert!(!non_exclusion.is_exclusion());
        assert!(!non_exclusion.to_string().is_empty());
    }
}
