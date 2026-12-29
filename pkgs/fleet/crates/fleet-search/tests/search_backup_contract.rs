use fleet_search::backup::{BACKUP_USAGE, valid_date};

#[test]
fn backup_usage_and_valid_date_contract() {
    assert!(BACKUP_USAGE.contains("fleet search backup"));
    assert!(BACKUP_USAGE.contains("--skip-dedupe"));
    assert!(BACKUP_USAGE.contains("ATLAS-BACKUP"));

    assert!(valid_date("2026-12-09"));
    assert!(valid_date("2024-02-29"));
    for bad in [
        "",
        "2026-13-01",
        "2026-00-10",
        "2026-12-32",
        "2026/12/09",
        "2026-1-9",
    ] {
        assert!(!valid_date(bad), "expected invalid date: {bad}");
    }
}
