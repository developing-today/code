//! Contract tests for `id_hw_shell` capability statement, exclusion names, and
//! `HwError` classification/formatting invariants.

use id_hw_shell::{CONTRACT_NAME, CONTRACT_VERSION, HwError, capability_statement};

#[test]
fn capability_statement_pins_contract_frames_and_named_exclusions() -> Result<(), String> {
    assert_eq!(CONTRACT_NAME, "shell");
    assert_eq!(CONTRACT_VERSION, 1);

    let stmt = capability_statement();
    assert_eq!(stmt["shell"], "id-hw-shell");
    assert_eq!(stmt["contract"]["name"], CONTRACT_NAME);
    assert_eq!(stmt["contract"]["version"], CONTRACT_VERSION);

    let sent = stmt["frames_sent"]
        .as_array()
        .ok_or_else(|| "frames_sent must be an array".to_string())?;
    let sent_names: Vec<&str> = sent.iter().filter_map(|v| v.as_str()).collect();
    assert_eq!(sent_names, vec!["join", "form_result"]);

    let providers = stmt["providers_declared"]
        .as_array()
        .ok_or_else(|| "providers_declared must be an array".to_string())?;
    assert!(providers.is_empty());

    let exclusions = stmt["exclusions"]
        .as_array()
        .ok_or_else(|| "exclusions must be an array".to_string())?;
    let exclusion_names: Vec<&str> = exclusions
        .iter()
        .filter_map(|e| e.get("name").and_then(|v| v.as_str()))
        .collect();
    assert_eq!(
        exclusion_names,
        vec![
            "rich_rendering",
            "free_text_entry",
            "world_hosting",
            "provider_offers",
        ]
    );
    Ok(())
}

#[test]
fn hw_error_is_exclusion_and_display_messages_match_contract() {
    let free_text = HwError::FreeTextExcluded {
        field: "notes".to_string(),
    };
    assert!(free_text.is_exclusion());
    assert!(free_text.to_string().contains("notes"));
    assert!(free_text.to_string().contains("free text"));

    for non_excl in [
        HwError::NoChoicePresented,
        HwError::NoPresentationToken,
        HwError::UnknownAction("submit".to_string()),
        HwError::UnknownField("confirm".to_string()),
        HwError::BadSelection {
            field: "mode".to_string(),
        },
        HwError::MissingSelection {
            field: "mode".to_string(),
        },
        HwError::MalformedFrame("seq"),
        HwError::HostRefused("busy".to_string()),
        HwError::OutOfContract("unexpected frame".to_string()),
    ] {
        assert!(
            !non_excl.is_exclusion(),
            "unexpected exclusion flag for {non_excl:?}"
        );
        assert!(!non_excl.to_string().is_empty());
    }
}
