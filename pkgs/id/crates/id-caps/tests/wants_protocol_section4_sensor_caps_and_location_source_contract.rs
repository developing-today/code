//! Contract tests for `WANTS_PROTOCOL.md` §4 (`Production Catalog` — sensor capability
//! classification and `LocationSource` wire tokens):
//! - `is_sensor_cap` matches every `loc.*` capability plus `speech.transcribe`, `speech.capture`,
//!   and `layout.inspect.background`, and returns `false` for non-sensor capabilities
//! - `LocationSource` maps `Gnss`, `Network`, `Ip`, and `CallerSupplied` cleanly across
//!   `as_str()`, `parse()`, and `serde_json` `snake_case` serialization
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{LocationSource, PRODUCTION_CATALOG_ENTRIES, is_sensor_cap};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn is_sensor_cap_matches_loc_speech_and_background_layout_only() {
    for cap in [
        "loc.position",
        "loc.watch",
        "loc.custom",
        "speech.transcribe",
        "speech.capture",
        "layout.inspect.background",
    ] {
        assert!(is_sensor_cap(cap), "expected {cap} to be a sensor cap");
    }

    for non_sensor in [
        "time.now",
        "chat.say",
        "random.u64",
        "speech.speak",
        "layout.inspect",
        "location.position",
    ] {
        assert!(
            !is_sensor_cap(non_sensor),
            "expected {non_sensor} not to be a sensor cap"
        );
    }

    let catalog_sensors: Vec<&str> = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .map(|entry| entry.name)
        .filter(|name| is_sensor_cap(name))
        .collect();
    assert!(catalog_sensors.contains(&"loc.position"));
    assert!(catalog_sensors.contains(&"loc.watch"));
}

#[test]
fn location_source_round_trips_as_str_parse_and_snake_case_json() -> TestResult {
    let cases = [
        (LocationSource::Gnss, "gnss"),
        (LocationSource::Network, "network"),
        (LocationSource::Ip, "ip"),
        (LocationSource::CallerSupplied, "caller_supplied"),
    ];

    for (variant, wire) in cases {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(LocationSource::parse(wire), Some(variant));
        let encoded = serde_json::to_string(&variant)?;
        assert_eq!(encoded, format!("\"{wire}\""));
        let decoded: LocationSource = serde_json::from_str(&encoded)?;
        assert_eq!(decoded, variant);
    }

    for invalid in ["", "GNSS", "gps", "wifi", "caller-supplied"] {
        assert_eq!(LocationSource::parse(invalid), None);
    }
    Ok(())
}
