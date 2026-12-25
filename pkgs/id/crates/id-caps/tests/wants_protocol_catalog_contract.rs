//! Section 4 (`Production Catalog`) contract tests binding
//! `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md` to `id_caps::world_caps`.
//!
//! Verifies row-by-row parity between the Markdown tables in Sections 4.1–4.3
//! of `WANTS_PROTOCOL.md` and the live `PRODUCTION_CATALOG_ENTRIES`,
//! `CLIENT_CATALOG_ENTRIES`, `CATALOG`, `CATALOG_ENTRIES`, and
//! `PROVIDER_REGISTRY` definitions, plus sensor-cap wildcard isolation and
//! grant/ceiling name validation invariants.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::world_caps::{
    CATALOG, CATALOG_ENTRIES, CLIENT_CATALOG_ENTRIES, CLIENT_PROVIDER_NAMESPACE, CapError,
    CapLedger, Decision, DefaultCeiling, PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY,
    ProviderKind, ProviderSide, RequiredScope, default_ceiling_names, is_known, is_sensor_cap,
    validate_ceiling_names, validate_grant_names,
};
use proptest::prelude::*;

const WANTS_PROTOCOL_MD: &str = include_str!("../WANTS_PROTOCOL.md");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DocCatalogRow<'a> {
    name: &'a str,
    kind: ProviderKind,
    default_ceiling: DefaultCeiling,
    annotated_sensor: bool,
}

fn section_slice<'a>(
    doc: &'a str,
    start_heading: &str,
    end_heading: Option<&str>,
) -> Option<&'a str> {
    let start = doc.find(start_heading)?;
    let rest = &doc[start + start_heading.len()..];
    match end_heading {
        Some(end) => {
            let end_idx = rest.find(end)?;
            Some(&rest[..end_idx])
        }
        None => Some(rest),
    }
}

fn parse_markdown_catalog_table(section: &str) -> Result<Vec<DocCatalogRow<'_>>, String> {
    let mut rows = Vec::new();
    for line in section.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('|') || !trimmed.ends_with('|') {
            continue;
        }
        let cols: Vec<&str> = trimmed
            .trim_matches('|')
            .split('|')
            .map(str::trim)
            .collect();
        if cols.len() != 3 {
            continue;
        }
        if cols[0] == "Capability"
            || cols[0] == "Module"
            || cols[0].chars().all(|c| c == '-' || c == ':' || c == ' ')
        {
            continue;
        }
        let name = cols[0]
            .strip_prefix('`')
            .and_then(|s| s.strip_suffix('`'))
            .ok_or_else(|| format!("expected backticked capability name, got {:?}", cols[0]))?;
        let kind = match cols[1] {
            "Request" => ProviderKind::Request,
            "Subscription" => ProviderKind::Subscription,
            "Event" => ProviderKind::Event,
            "PlatformModule" => ProviderKind::PlatformModule,
            other => return Err(format!("unknown ProviderKind {other:?} for {name}")),
        };
        let (default_ceiling, annotated_sensor) = match cols[2] {
            "Included" => (DefaultCeiling::Included, false),
            "Excluded" => (DefaultCeiling::Excluded, false),
            "Excluded (sensor)" => (DefaultCeiling::Excluded, true),
            other => return Err(format!("unknown DefaultCeiling {other:?} for {name}")),
        };
        rows.push(DocCatalogRow {
            name,
            kind,
            default_ceiling,
            annotated_sensor,
        });
    }
    Ok(rows)
}

#[test]
fn section_4_1_and_4_2_tables_match_production_catalog_entries_row_for_row() {
    let runtime_section = section_slice(
        WANTS_PROTOCOL_MD,
        "### 4.1 Runtime providers (62)",
        Some("### 4.2 Platform modules (13)"),
    );
    assert!(
        runtime_section.is_some(),
        "WANTS_PROTOCOL.md must contain Section 4.1 heading"
    );
    let platform_section = section_slice(
        WANTS_PROTOCOL_MD,
        "### 4.2 Platform modules (13)",
        Some("### 4.3 Client-Side and Feature-Gated Catalog Segments"),
    );
    assert!(
        platform_section.is_some(),
        "WANTS_PROTOCOL.md must contain Section 4.2 heading"
    );

    let runtime_rows = match runtime_section.map(parse_markdown_catalog_table) {
        Some(Ok(rows)) => rows,
        Some(Err(err)) => {
            assert!(err.is_empty(), "failed parsing Section 4.1 table: {err}");
            return;
        }
        None => return,
    };
    let platform_rows = match platform_section.map(parse_markdown_catalog_table) {
        Some(Ok(rows)) => rows,
        Some(Err(err)) => {
            assert!(err.is_empty(), "failed parsing Section 4.2 table: {err}");
            return;
        }
        None => return,
    };

    assert_eq!(
        runtime_rows.len(),
        62,
        "Section 4.1 must list 62 runtime providers"
    );
    assert_eq!(
        platform_rows.len(),
        13,
        "Section 4.2 must list 13 platform modules"
    );
    assert_eq!(
        PRODUCTION_CATALOG_ENTRIES.len(),
        runtime_rows.len() + platform_rows.len(),
        "PRODUCTION_CATALOG_ENTRIES count must equal Section 4.1 + Section 4.2"
    );

    let mut doc_by_name: BTreeMap<&str, DocCatalogRow<'_>> = BTreeMap::new();
    for row in runtime_rows.iter().chain(platform_rows.iter()) {
        assert!(
            doc_by_name.insert(row.name, *row).is_none(),
            "duplicate capability row in WANTS_PROTOCOL.md Section 4: {}",
            row.name
        );
    }

    for row in &runtime_rows {
        assert_ne!(
            row.kind,
            ProviderKind::PlatformModule,
            "Section 4.1 runtime provider {} must not be PlatformModule",
            row.name
        );
    }
    for row in &platform_rows {
        assert_eq!(
            row.kind,
            ProviderKind::PlatformModule,
            "Section 4.2 platform module {} must have kind PlatformModule",
            row.name
        );
    }

    for entry in PRODUCTION_CATALOG_ENTRIES {
        let doc_row = doc_by_name.get(entry.name);
        assert!(
            doc_row.is_some(),
            "PRODUCTION_CATALOG_ENTRIES entry {} missing from WANTS_PROTOCOL.md Section 4",
            entry.name
        );
        if let Some(row) = doc_row {
            assert_eq!(
                entry.kind, row.kind,
                "ProviderKind mismatch for {}",
                entry.name
            );
            assert_eq!(
                entry.default_ceiling, row.default_ceiling,
                "DefaultCeiling mismatch for {}",
                entry.name
            );
            assert_eq!(
                is_sensor_cap(entry.name),
                row.annotated_sensor,
                "sensor annotation mismatch for {}",
                entry.name
            );
        }
        assert_eq!(
            entry.side,
            ProviderSide::Host,
            "PRODUCTION_CATALOG_ENTRIES entry {} must be ProviderSide::Host",
            entry.name
        );
        assert_eq!(
            entry.side_contract_violation(),
            None,
            "side contract violation for {}",
            entry.name
        );
    }
}

#[test]
fn section_4_3_client_segment_and_catalog_assembly_invariants() {
    let client_section = section_slice(
        WANTS_PROTOCOL_MD,
        "### 4.3 Client-Side and Feature-Gated Catalog Segments",
        None,
    );
    assert!(
        client_section.is_some(),
        "WANTS_PROTOCOL.md must contain Section 4.3 heading"
    );

    // Legacy CATALOG view matches PRODUCTION_CATALOG_ENTRIES 1-to-1 and excludes client entries.
    let prod_names: Vec<&str> = PRODUCTION_CATALOG_ENTRIES.iter().map(|e| e.name).collect();
    assert_eq!(
        CATALOG,
        prod_names.as_slice(),
        "legacy CATALOG view must match PRODUCTION_CATALOG_ENTRIES exactly"
    );

    // CATALOG_ENTRIES begins with PRODUCTION_CATALOG_ENTRIES followed immediately by CLIENT_CATALOG_ENTRIES.
    assert!(
        CATALOG_ENTRIES.len() >= PRODUCTION_CATALOG_ENTRIES.len() + CLIENT_CATALOG_ENTRIES.len()
    );
    for (idx, prod) in PRODUCTION_CATALOG_ENTRIES.iter().enumerate() {
        assert_eq!(CATALOG_ENTRIES[idx].name, prod.name);
    }
    let client_offset = PRODUCTION_CATALOG_ENTRIES.len();
    for (idx, client) in CLIENT_CATALOG_ENTRIES.iter().enumerate() {
        assert_eq!(CATALOG_ENTRIES[client_offset + idx].name, client.name);
        assert_eq!(client.side, ProviderSide::Client);
        assert_eq!(client.default_ceiling, DefaultCeiling::Excluded);
        assert_eq!(client.required_scope, RequiredScope::Join);
        assert!(client.name.starts_with(CLIENT_PROVIDER_NAMESPACE));
        assert!(!CATALOG.contains(&client.name));
        assert!(is_known(client.name));
        if let Some(sec) = client_section {
            let needle = format!("`{}`", client.name);
            assert!(
                sec.contains(&needle),
                "Section 4.3 must document client provider {}",
                client.name
            );
        }
    }

    // Default ceiling contains every Included entry and zero Excluded entries.
    let defaults = default_ceiling_names();
    assert_eq!(defaults, PROVIDER_REGISTRY.default_ceiling_names());
    let expected_defaults: BTreeSet<String> = CATALOG_ENTRIES
        .iter()
        .filter(|e| e.default_ceiling == DefaultCeiling::Included)
        .map(|e| e.name.to_owned())
        .collect();
    assert_eq!(defaults, expected_defaults);
    assert!(!defaults.contains("AudioOut"));
    assert!(defaults.contains("Screen"));
}

#[test]
fn sensor_caps_are_excluded_from_default_ceiling_wildcard_and_grant_on_use() {
    let defaults = default_ceiling_names();
    let sensor_entries: Vec<&str> = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .filter(|e| is_sensor_cap(e.name))
        .map(|e| e.name)
        .collect();
    assert_eq!(
        sensor_entries,
        vec![
            "loc.position",
            "loc.watch",
            "speech.transcribe",
            "speech.capture",
            "layout.inspect.background",
        ]
    );

    let wildcard_grant: BTreeSet<String> = [String::from("*")].into_iter().collect();
    let all_allowed: BTreeSet<String> = CATALOG_ENTRIES.iter().map(|e| e.name.to_owned()).collect();

    for cap in sensor_entries {
        assert!(
            !defaults.contains(cap),
            "sensor cap {cap} must not be in default_ceiling_names()"
        );

        let mut wildcard_ledger = CapLedger::new(wildcard_grant.clone(), false);
        wildcard_ledger.set_allowed(all_allowed.clone());
        assert_eq!(
            wildcard_ledger.decide(cap),
            Decision::Deny(CapError::consent_required()),
            "wildcard `*` must never grant sensor cap {cap}"
        );

        let mut gou_ledger = CapLedger::new(BTreeSet::new(), true);
        gou_ledger.set_allowed(all_allowed.clone());
        assert_eq!(
            gou_ledger.decide(cap),
            Decision::Deny(CapError::consent_required()),
            "grant_on_use must never mint a grant for sensor cap {cap}"
        );
        assert!(
            !gou_ledger.is_granted(cap),
            "sensor cap {cap} must remain ungranted after grant_on_use denial"
        );
    }
}

#[test]
fn validate_grant_and_ceiling_names_enforce_catalog_membership_and_wildcard_rule() {
    let all_names: Vec<String> = CATALOG_ENTRIES.iter().map(|e| e.name.to_owned()).collect();
    assert!(validate_grant_names(&all_names).is_ok());
    assert!(validate_ceiling_names(&all_names).is_ok());

    let wildcard_only = vec![String::from("*")];
    assert!(validate_grant_names(&wildcard_only).is_ok());
    assert!(validate_ceiling_names(&wildcard_only).is_err());

    let mut with_wildcard = all_names;
    with_wildcard.push(String::from("*"));
    assert!(validate_grant_names(&with_wildcard).is_ok());
    assert!(validate_ceiling_names(&with_wildcard).is_err());
}

proptest! {
    #[test]
    fn unknown_capability_names_are_rejected_by_catalog_and_validators(
        suffix in "[a-z][a-z0-9._-]{0,24}"
    ) {
        let unknown = format!("unknown.{suffix}");
        prop_assert!(!is_known(&unknown));
        prop_assert!(PROVIDER_REGISTRY.get(&unknown).is_none());
        let list = vec![unknown];
        prop_assert!(validate_grant_names(&list).is_err());
        prop_assert!(validate_ceiling_names(&list).is_err());
    }
}
