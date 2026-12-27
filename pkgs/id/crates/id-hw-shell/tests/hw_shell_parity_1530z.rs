//! Hardware shell capability statement exclusions, error classification, and
//! `ThinClient` initial state parity tests for `id-hw-shell`
//! (Refs #5781, #13403).

use id_hw_shell::thin_profile::ThinClient;
use id_hw_shell::{CONTRACT_NAME, CONTRACT_VERSION, HwError, capability_statement};

#[test]
fn hw_shell_capability_statement_and_exclusions_parity() {
    let stmt = capability_statement();
    assert_eq!(stmt["shell"], "id-hw-shell");
    assert_eq!(stmt["contract"]["name"], CONTRACT_NAME);
    assert_eq!(stmt["contract"]["version"], CONTRACT_VERSION);

    assert_eq!(stmt["frames_sent"][0], "join");
    assert_eq!(stmt["frames_sent"][1], "form_result");

    let providers = stmt["providers_declared"].as_array();
    assert!(providers.is_some_and(Vec::is_empty));

    let exclusion_names: Vec<&str> = stmt["exclusions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry["name"].as_str())
        .collect();
    for required in [
        "rich_rendering",
        "free_text_entry",
        "world_hosting",
        "provider_offers",
    ] {
        assert!(exclusion_names.contains(&required));
    }

    let free_text_err = HwError::FreeTextExcluded {
        field: "comment".to_owned(),
    };
    assert!(free_text_err.is_exclusion());
    assert!(free_text_err.to_string().contains("comment"));
    assert!(!HwError::NoChoicePresented.is_exclusion());
    assert!(!HwError::NoPresentationToken.is_exclusion());
}

#[test]
fn thin_client_cold_start_state_is_deterministic_and_empty() {
    let client = ThinClient::new();
    assert_eq!(client.subscribed_room(), None);
    assert_eq!(client.epoch(), 0);
    assert_eq!(client.head_seq(), 0);
    assert!(client.presence().is_empty());
    assert_eq!(client.resume_token(), None);
}
