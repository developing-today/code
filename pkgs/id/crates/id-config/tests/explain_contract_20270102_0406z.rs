//! End-to-end contract tests for `id_config::explain` (layer attribution,
//! fixed gates, override narrowing, deadline clamping, deterministic digest,
//! and display output).
//!
//! Refs #10194.
//! Refs #9111.

use id_config::explain::{SOURCE_DEFAULT, SOURCE_DOCUMENT, SOURCE_FIXED, explain};
use id_config::{ConfigError, FIXED_GATE_IDS};

#[test]
fn explain_reports_fixed_gates_defaults_and_digest_for_minimal_document() -> Result<(), ConfigError>
{
    let exp = explain(r#"{"schema_version": 1}"#)?;

    assert!(!exp.is_empty());
    assert_eq!(exp.len(), exp.entries.len());
    assert_eq!(exp.digest.len(), 64);
    assert!(exp.digest.chars().all(|c| c.is_ascii_hexdigit()));

    let fixed = exp.entries_by_source(SOURCE_FIXED);
    assert_eq!(fixed.len(), FIXED_GATE_IDS.len());
    assert!(fixed.iter().all(|entry| entry.is_fixed()));

    let defaults = exp.entries_by_source(SOURCE_DEFAULT);
    assert!(!defaults.is_empty());
    assert!(defaults.iter().all(|entry| entry.is_default()));
    assert!(exp.overridden_entries().is_empty());
    assert!(exp.clamped_entries().is_empty());

    let rendered = format!("{exp}");
    assert!(rendered.ends_with(&format!("digest = sha256:{}", exp.digest)));
    Ok(())
}

#[test]
fn explain_tracks_document_overrides_clamping_and_deterministic_digest() -> Result<(), ConfigError>
{
    let input_a = r#"{
        "schema_version": 1,
        "config_id": "cfg-lane-a-0406z",
        "revision": 2,
        "mode": "hosted-tenant",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 6, "max_bytes": 4096, "max_time_ms": 10000, "max_fan_out": 8},
        "overrides": [
            {"scope": "z:tight", "ceilings": {"max_hops": 2}},
            {"scope": "a:loose", "ceilings": {"max_hops": 5}}
        ],
        "fanout": {"deadline_ms": 1200, "per_peer_timeout_ms": 3000},
        "extensions": {"example.com/lane": "lane-a"}
    }"#;

    let input_b = r#"{
        "schema_version": 1,
        "config_id": "cfg-lane-a-0406z",
        "revision": 2,
        "mode": "hosted-tenant",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 6, "max_bytes": 4096, "max_time_ms": 10000, "max_fan_out": 8},
        "overrides": [
            {"scope": "a:loose", "ceilings": {"max_hops": 5}},
            {"scope": "z:tight", "ceilings": {"max_hops": 2}}
        ],
        "fanout": {"deadline_ms": 1200, "per_peer_timeout_ms": 3000},
        "extensions": {"example.com/lane": "lane-a"}
    }"#;

    let exp_a = explain(input_a)?;
    let exp_b = explain(input_b)?;
    assert_eq!(exp_a.digest, exp_b.digest);

    let max_hops = exp_a.entry("ceilings.max_hops");
    assert!(matches!(
        max_hops,
        Some(entry) if entry.value == "2" && entry.source == "override:z:tight" && entry.is_overridden()
    ));

    let per_peer = exp_a.entry("fanout.per_peer_timeout_ms");
    assert!(matches!(
        per_peer,
        Some(entry) if entry.value == "1200" && entry.source == "clamped:fanout.deadline_ms" && entry.is_clamped()
    ));

    let deadline = exp_a.entry("fanout.deadline_ms");
    assert!(matches!(
        deadline,
        Some(entry) if entry.value == "1200" && entry.source == SOURCE_DOCUMENT
    ));

    let ext = exp_a.entry("extensions.example.com/lane");
    assert!(matches!(
        ext,
        Some(entry) if entry.value == "\"lane-a\"" && entry.source == "document (retained, not executed)"
    ));

    assert!(!exp_a.overridden_entries().is_empty());
    assert!(!exp_a.clamped_entries().is_empty());
    Ok(())
}

#[test]
fn explain_rejects_invalid_documents_fail_closed() {
    assert!(matches!(
        explain(r#"{"schema_version": 99}"#),
        Err(ConfigError::UnsupportedSchemaVersion(99))
    ));
    assert!(matches!(
        explain(r#"{"schema_version": 1, "unknown_top_key": true}"#),
        Err(ConfigError::Parse(_))
    ));
}
