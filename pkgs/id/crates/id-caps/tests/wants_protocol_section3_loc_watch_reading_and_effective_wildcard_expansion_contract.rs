//! Contract tests for `WANTS_PROTOCOL.md` Section 3
//! (`## 3. Response Events and Error Codes`).
//!
//! Pins `loc_watch_reading_event` wire JSON across all 4 `LocationSource`
//! variants (`gnss`, `network`, `ip`, `caller_supplied`), `LocationReading::to_json`
//! parity, and `CapLedger::effective` wildcard (`"*"`) expansion excluding
//! ungranted sensor capabilities while honoring explicit in-ceiling sensor
//! grants and excluding out-of-ceiling grants.

use std::collections::BTreeSet;

use anyhow::Result;
use id_caps::world_caps::{
    CapLedger, LocationReading, LocationSource, loc_watch_reading_event,
};

fn set_of(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|&s| s.to_owned()).collect()
}

#[test]
fn loc_watch_reading_event_encodes_all_four_location_sources_with_cap_tag() -> Result<()> {
    let cases = [
        (LocationSource::Gnss, "gnss"),
        (LocationSource::Network, "network"),
        (LocationSource::Ip, "ip"),
        (LocationSource::CallerSupplied, "caller_supplied"),
    ];

    for (source, expected_source) in cases {
        let reading = LocationReading {
            lat: 44.5819,
            lon: -91.2248,
            accuracy_m: 12.5,
            fix_age_ms: 250,
            source,
        };

        let mut expected = reading.to_json();
        expected["cap"] = serde_json::json!("loc.watch");

        let wire = loc_watch_reading_event(&reading);
        let parsed: serde_json::Value = serde_json::from_str(&wire)?;
        assert_eq!(parsed, expected);
        assert_eq!(
            parsed,
            serde_json::json!({
                "cap": "loc.watch",
                "lat": 44.5819,
                "lon": -91.2248,
                "accuracy_m": 12.5,
                "fix_age_ms": 250,
                "source": expected_source,
            })
        );
    }

    Ok(())
}

#[test]
fn effective_expands_wildcard_without_ungranted_sensors_and_respects_ceiling() {
    let ceiling = set_of(&[
        "time.now",
        "world.info",
        "loc.watch",
        "speech.transcribe",
        "speech.capture",
        "layout.inspect.background",
    ]);

    // Wildcard alone expands to non-sensor allowed caps only.
    let mut wildcard_only = CapLedger::new(set_of(&["*"]), false);
    wildcard_only.set_allowed(ceiling.clone());
    assert_eq!(
        wildcard_only.effective(),
        set_of(&["time.now", "world.info"])
    );

    // Wildcard + one explicit in-ceiling sensor grant + one out-of-ceiling sensor grant.
    let mut wildcard_plus_sensor =
        CapLedger::new(set_of(&["*", "loc.watch", "loc.position"]), false);
    wildcard_plus_sensor.set_allowed(ceiling.clone());
    assert_eq!(
        wildcard_plus_sensor.effective(),
        set_of(&["time.now", "world.info", "loc.watch"])
    );

    // Without wildcard, effective is the exact intersection of granted and allowed.
    let mut explicit_only = CapLedger::new(set_of(&["world.info", "chat.say", "loc.watch"]), false);
    explicit_only.set_allowed(ceiling);
    assert_eq!(
        explicit_only.effective(),
        set_of(&["world.info", "loc.watch"])
    );
}
