//! Contract tests pinning `WANTS_PROTOCOL.md` Section 4 subscription/event
//! schemas and bounds, `ProviderRegistry` lookup/ordering/uniqueness, and
//! default-ceiling invariants against `id_caps::world_caps`.
//!
//! Refs #31813

use anyhow::{Result, anyhow};
use id_caps::world_caps::{
    ArgumentSchema, CATALOG, CATALOG_ENTRIES, CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_NAME,
    DefaultCeiling, MAX_EVENT_BYTES, MAX_LOC_WATCHES, MAX_TICK_INTERVALS,
    PRODUCTION_CATALOG_ENTRIES, ProviderBound, ProviderKind, ProviderRegistry,
    default_ceiling_names, is_sensor_cap, validate_ceiling_names,
};

#[test]
fn subscription_and_event_argument_schemas_and_bounds_match_spec() -> Result<()> {
    let reg = ProviderRegistry::new(PRODUCTION_CATALOG_ENTRIES);

    let tick = reg
        .get("time.tick")
        .ok_or_else(|| anyhow!("missing time.tick manifest"))?;
    assert!(matches!(tick.kind, ProviderKind::Subscription));
    assert!(matches!(
        tick.argument_schema,
        ArgumentSchema::Subscription("time.tick:<positive-milliseconds>")
    ));
    assert_eq!(tick.bounds.len(), 2);
    assert!(matches!(
        tick.bounds[0],
        ProviderBound::Items(n) if n == MAX_TICK_INTERVALS
    ));
    assert!(matches!(
        tick.bounds[1],
        ProviderBound::WorldLimit("min_tick_ms")
    ));

    let players = reg
        .get("players")
        .ok_or_else(|| anyhow!("missing players manifest"))?;
    assert!(matches!(players.kind, ProviderKind::Subscription));
    assert!(matches!(
        players.argument_schema,
        ArgumentSchema::Subscription("players")
    ));
    assert!(players.bounds.is_empty());

    let loc_watch = reg
        .get("loc.watch")
        .ok_or_else(|| anyhow!("missing loc.watch manifest"))?;
    assert!(matches!(loc_watch.kind, ProviderKind::Subscription));
    assert!(matches!(
        loc_watch.argument_schema,
        ArgumentSchema::Subscription("loc.watch:<positive-milliseconds>")
    ));
    assert_eq!(loc_watch.bounds.len(), 1);
    assert!(matches!(
        loc_watch.bounds[0],
        ProviderBound::Items(n) if n == MAX_LOC_WATCHES
    ));

    let speech_capture = reg
        .get("speech.capture")
        .ok_or_else(|| anyhow!("missing speech.capture manifest"))?;
    assert!(matches!(speech_capture.kind, ProviderKind::Subscription));
    assert!(matches!(
        speech_capture.argument_schema,
        ArgumentSchema::Subscription("speech.capture")
    ));
    assert_eq!(speech_capture.bounds.len(), 1);
    assert!(matches!(
        speech_capture.bounds[0],
        ProviderBound::ResponseBytes(n) if n == MAX_EVENT_BYTES
    ));

    let ipc_sub = reg
        .get("ipc.subscribe")
        .ok_or_else(|| anyhow!("missing ipc.subscribe manifest"))?;
    assert!(matches!(ipc_sub.kind, ProviderKind::Subscription));
    assert!(matches!(
        ipc_sub.argument_schema,
        ArgumentSchema::Subscription("ipc.subscribe")
    ));
    assert_eq!(ipc_sub.bounds.len(), 1);
    assert!(matches!(
        ipc_sub.bounds[0],
        ProviderBound::ResponseBytes(n) if n == MAX_EVENT_BYTES
    ));

    let form_result = reg
        .get("form.result")
        .ok_or_else(|| anyhow!("missing form.result manifest"))?;
    assert!(matches!(form_result.kind, ProviderKind::Event));
    assert!(matches!(
        form_result.argument_schema,
        ArgumentSchema::NotApplicable
    ));
    assert_eq!(form_result.bounds.len(), 1);
    assert!(matches!(
        form_result.bounds[0],
        ProviderBound::ResponseBytes(n) if n == MAX_EVENT_BYTES
    ));

    Ok(())
}

#[test]
fn provider_registry_lookup_ordering_uniqueness_and_default_ceiling_invariants() -> Result<()> {
    let prod_reg = ProviderRegistry::new(PRODUCTION_CATALOG_ENTRIES);
    let full_reg = ProviderRegistry::new(CATALOG_ENTRIES);

    let prod_ordered = prod_reg.ordered_names();
    assert_eq!(prod_ordered.len(), 110);
    assert_eq!(prod_ordered.as_slice(), CATALOG);
    assert_eq!(prod_reg.catalog_names().len(), 110);

    let full_ordered = full_reg.ordered_names();
    assert_eq!(&full_ordered[..110], CATALOG);
    assert_eq!(full_ordered[110], CLIENT_FILE_READ_NAME);
    assert_eq!(full_ordered[111], CLIENT_NOTIFY_NAME);
    assert_eq!(full_reg.catalog_names().len(), full_reg.entries().len());

    for entry in full_reg.entries() {
        let looked_up = full_reg
            .get(entry.name)
            .ok_or_else(|| anyhow!("registry lookup failed for {}", entry.name))?;
        assert_eq!(looked_up.name, entry.name);
        assert_eq!(looked_up.version, entry.version);
    }
    assert!(full_reg.get("unknown.provider.name").is_none());

    // Default ceiling is identical across production and assembled registries
    // (37 Included entries; client and feature-gated entries never widen it).
    let prod_ceiling = prod_reg.default_ceiling_names();
    let full_ceiling = full_reg.default_ceiling_names();
    let top_ceiling = default_ceiling_names();
    assert_eq!(prod_ceiling.len(), 37);
    assert_eq!(prod_ceiling, full_ceiling);
    assert_eq!(prod_ceiling, top_ceiling);

    // Client providers, sensors, and AudioOut are excluded from default ceilings.
    assert!(!full_ceiling.contains(CLIENT_FILE_READ_NAME));
    assert!(!full_ceiling.contains(CLIENT_NOTIFY_NAME));
    assert!(!full_ceiling.contains("AudioOut"));

    for entry in PRODUCTION_CATALOG_ENTRIES {
        if is_sensor_cap(entry.name) {
            assert!(!full_ceiling.contains(entry.name));
        }
        if matches!(entry.kind, ProviderKind::PlatformModule) && entry.name != "AudioOut" {
            assert!(matches!(entry.default_ceiling, DefaultCeiling::Included));
            assert!(full_ceiling.contains(entry.name));
        }
    }

    Ok(())
}

#[test]
fn validate_ceiling_names_accepts_known_host_and_client_entries_and_rejects_unknown() -> Result<()>
{
    let valid = vec![
        String::from("time.now"),
        String::from("AudioOut"),
        String::from(CLIENT_FILE_READ_NAME),
        String::from(CLIENT_NOTIFY_NAME),
    ];
    validate_ceiling_names(&valid)?;

    let invalid = vec![String::from("nonexistent.capability.entry")];
    assert!(validate_ceiling_names(&invalid).is_err());

    Ok(())
}
