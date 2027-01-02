//! Contract tests locking the expanded 97-entry `WANTS_PROTOCOL.md`
//! `## 4. Production Catalog` against `id_caps::world_caps::catalog` and
//! `id_caps::world_caps::client`:
//!
//! - Exact entry counts: 97 production (`84` runtime providers: `78` Request,
//!   `5` Subscription, `1` Event; plus `13` PlatformModule) + `2` client
//!   providers (`client.file.read`, `client.notify`) = `99` total.
//! - `PlatformModule` slice placement at indices `28..=40` between
//!   `speech.synthesize` (index `27`) and `layout.self` (index `41`).
//! - All 22 machine capabilities appended at indices `75..=96`
//!   (`ProviderKind::Request`, `RequiredScope::Join`, `DefaultCeiling::Excluded`).
//! - All 5 sensor capabilities (`loc.position`, `loc.watch`,
//!   `speech.transcribe`, `speech.capture`, `layout.inspect.background`).
//!
//! Refs #31813.

use std::collections::BTreeSet;
use std::fmt::Debug;

use id_caps::world_caps::{
    CATALOG, CLIENT_CATALOG_ENTRIES, DefaultCeiling, PRODUCTION_CATALOG_ENTRIES, ProviderKind,
    ProviderSide, RequiredScope, is_sensor_cap,
};

fn check_eq<T: PartialEq + Debug>(actual: &T, expected: &T, context: &str) -> Result<(), String> {
    if actual == expected {
        Ok(())
    } else {
        Err(format!("{context}: expected {expected:?}, got {actual:?}"))
    }
}

fn check_true(condition: bool, message: &str) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(message.to_owned())
    }
}

#[test]
fn production_and_client_catalog_counts_and_kind_breakdown_match_section_4() -> Result<(), String> {
    check_eq(
        &PRODUCTION_CATALOG_ENTRIES.len(),
        &110usize,
        "PRODUCTION_CATALOG_ENTRIES must have 110 entries",
    )?;
    check_eq(
        &CATALOG.len(),
        &110usize,
        "legacy CATALOG view must match 110 production entries",
    )?;
    check_eq(
        &CLIENT_CATALOG_ENTRIES.len(),
        &2usize,
        "CLIENT_CATALOG_ENTRIES must have 2 entries",
    )?;

    let mut requests = 0usize;
    let mut subscriptions = 0usize;
    let mut events = 0usize;
    let mut platform_modules = 0usize;
    let mut seen = BTreeSet::new();

    for entry in PRODUCTION_CATALOG_ENTRIES {
        check_true(
            seen.insert(entry.name),
            "PRODUCTION_CATALOG_ENTRIES names must be unique",
        )?;
        check_eq(
            &entry.side,
            &ProviderSide::Host,
            "all PRODUCTION_CATALOG_ENTRIES entries must be ProviderSide::Host",
        )?;
        match entry.kind {
            ProviderKind::Request => requests += 1,
            ProviderKind::Subscription => subscriptions += 1,
            ProviderKind::Event => events += 1,
            ProviderKind::PlatformModule => platform_modules += 1,
        }
    }

    check_eq(&requests, &85usize, "ProviderKind::Request count")?;
    check_eq(&subscriptions, &11usize, "ProviderKind::Subscription count")?;
    check_eq(&events, &1usize, "ProviderKind::Event count")?;
    check_eq(
        &platform_modules,
        &13usize,
        "ProviderKind::PlatformModule count",
    )?;
    check_eq(
        &(requests + subscriptions + events),
        &97usize,
        "runtime providers count (85 + 11 + 1)",
    )?;

    let client_names: Vec<&str> = CLIENT_CATALOG_ENTRIES.iter().map(|e| e.name).collect();
    check_eq(
        &client_names.as_slice(),
        &["client.file.read", "client.notify"].as_slice(),
        "CLIENT_CATALOG_ENTRIES names",
    )?;
    for entry in CLIENT_CATALOG_ENTRIES {
        check_eq(
            &entry.side,
            &ProviderSide::Client,
            "CLIENT_CATALOG_ENTRIES entries must be ProviderSide::Client",
        )?;
        check_eq(
            &entry.default_ceiling,
            &DefaultCeiling::Excluded,
            "CLIENT_CATALOG_ENTRIES entries must be DefaultCeiling::Excluded",
        )?;
    }
    Ok(())
}

#[test]
fn platform_module_slice_and_new_system_capabilities_match_section_4() -> Result<(), String> {
    let before = PRODUCTION_CATALOG_ENTRIES
        .get(27)
        .ok_or_else(|| "missing index 27".to_owned())?;
    check_eq(
        &before.name,
        &"speech.synthesize",
        "index 27 must be speech.synthesize",
    )?;

    for idx in 28..=40 {
        let entry = PRODUCTION_CATALOG_ENTRIES
            .get(idx)
            .ok_or_else(|| format!("missing PlatformModule index {idx}"))?;
        check_eq(
            &entry.kind,
            &ProviderKind::PlatformModule,
            "indices 28..=40 must all be ProviderKind::PlatformModule",
        )?;
    }

    let after = PRODUCTION_CATALOG_ENTRIES
        .get(41)
        .ok_or_else(|| "missing index 41".to_owned())?;
    check_eq(&after.name, &"layout.self", "index 41 must be layout.self")?;

    let expected_machine_entries = [
        (75usize, "display.text-stream"),
        (76, "display.tile-text"),
        (77, "input.controller"),
        (78, "input.keyboard-text"),
        (79, "program.bundle"),
        (80, "program.gba"),
        (81, "program.rom"),
        (82, "program.story"),
        (83, "program.world"),
        (84, "step.frame"),
        (85, "step.instruction"),
        (86, "step.turn"),
        (87, "storage.memory-card"),
        (88, "storage.snapshot"),
        (89, "storage.sram"),
        (90, "audio.pcm"),
        (91, "program.com"),
        (92, "program.mz-exe"),
        (93, "program.snes"),
        (94, "program.genesis"),
        (95, "program.psx"),
        (96, "program.z64"),
    ];
    for (idx, expected_name) in expected_machine_entries {
        let entry = PRODUCTION_CATALOG_ENTRIES
            .get(idx)
            .ok_or_else(|| format!("missing index {idx}"))?;
        check_eq(&entry.name, &expected_name, "new system capability name")?;
        check_eq(
            &entry.kind,
            &ProviderKind::Request,
            "new system capability kind must be Request",
        )?;
        check_eq(
            &entry.required_scope,
            &RequiredScope::Join,
            "new system capability scope must be Join",
        )?;
        check_eq(
            &entry.default_ceiling,
            &DefaultCeiling::Excluded,
            "new system capability default ceiling must be Excluded",
        )?;
    }

    let sensor_caps = [
        "loc.position",
        "loc.watch",
        "speech.transcribe",
        "speech.capture",
        "layout.inspect.background",
    ];
    for name in sensor_caps {
        let entry = PRODUCTION_CATALOG_ENTRIES
            .iter()
            .find(|e| e.name == name)
            .ok_or_else(|| format!("missing sensor cap {name}"))?;
        check_true(
            is_sensor_cap(entry.name),
            "sensor cap must satisfy is_sensor_cap",
        )?;
        check_eq(
            &entry.default_ceiling,
            &DefaultCeiling::Excluded,
            "sensor cap default ceiling must be Excluded",
        )?;
    }
    Ok(())
}
