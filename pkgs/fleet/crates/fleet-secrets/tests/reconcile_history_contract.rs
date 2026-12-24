use fleet_secrets::reconcile::history::{HISTORY_PREFIX, HistoryDate, HistoryReason, OWNING_STEP};

#[test]
fn history_constants_and_date_parser_contract() {
    assert_eq!(OWNING_STEP, 7);
    assert_eq!(HISTORY_PREFIX, "zz.delete");

    let valid = HistoryDate::parse("2026-12-09").expect("valid ISO date");
    assert_eq!(valid.as_string(), "2026-12-09");

    for bad in [
        "",
        "2026-13-01",
        "2026-00-10",
        "2026-12-32",
        "2026/12/09",
        "26-12-09",
    ] {
        assert!(HistoryDate::parse(bad).is_err(), "expected error for {bad}");
    }
}

#[test]
fn history_reasons_have_non_empty_schema_names_and_tokens() {
    let reasons = [
        HistoryReason::RetiredSuperseded,
        HistoryReason::DeletedOnSource,
        HistoryReason::Moved,
        HistoryReason::ScopeRemoved,
        HistoryReason::Revoked,
        HistoryReason::Compromised,
        HistoryReason::Inaccessible,
        HistoryReason::Unknown,
        HistoryReason::DuplicateInvalid,
    ];
    for r in reasons {
        assert!(!r.as_str().is_empty());
        assert!(!r.token().is_empty());
    }
}
