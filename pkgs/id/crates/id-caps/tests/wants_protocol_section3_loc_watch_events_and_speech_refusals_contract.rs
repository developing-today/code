//! Contract tests for `WANTS_PROTOCOL.md` §3 (Response Events and Error Codes):
//! - `loc_watch_reading_event` wire JSON shape across all 4 `LocationSource` variants and
//!   `LocationSource::parse` round-trip
//! - `loc_watch_revocation_event` exact JSON payload
//! - `parse_loc_watch_interval_ms` default floor and `bad_args` refusal reasons
//! - `SpeechCaptureConsent::refusal` and `SpeechMicrophone::refusal` standardized `CapError`s
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{
    CapError, LocationReading, LocationSource, MIN_LOC_WATCH_INTERVAL_MS, SpeechCaptureConsent,
    SpeechMicrophone, loc_watch_reading_event, loc_watch_revocation_event,
    parse_loc_watch_interval_ms,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn loc_watch_reading_event_serializes_all_four_sources_and_round_trips() -> TestResult {
    let sources = [
        (LocationSource::Gnss, "gnss"),
        (LocationSource::Network, "network"),
        (LocationSource::Ip, "ip"),
        (LocationSource::CallerSupplied, "caller_supplied"),
    ];
    for (source, wire) in sources {
        assert_eq!(source.as_str(), wire);
        assert_eq!(LocationSource::parse(wire), Some(source));

        let reading = LocationReading {
            lat: 44.5819,
            lon: -91.2249,
            accuracy_m: 12.5,
            fix_age_ms: 250,
            source,
        };
        reading.validate()?;
        let payload: serde_json::Value = serde_json::from_str(&loc_watch_reading_event(&reading))?;
        assert_eq!(payload["cap"], "loc.watch");
        assert_eq!(payload["lat"], 44.5819);
        assert_eq!(payload["lon"], -91.2249);
        assert_eq!(payload["accuracy_m"], 12.5);
        assert_eq!(payload["fix_age_ms"], 250);
        assert_eq!(payload["source"], wire);
    }
    assert_eq!(LocationSource::parse("gps"), None);
    Ok(())
}

#[test]
fn loc_watch_revocation_event_and_interval_parser_match_section3_contract() -> TestResult {
    let revoked: serde_json::Value = serde_json::from_str(&loc_watch_revocation_event())?;
    assert_eq!(
        revoked,
        serde_json::json!({
            "cap": "loc.watch",
            "event": "revoked",
            "reason": "consent_withdrawn"
        })
    );

    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch"),
        Ok(MIN_LOC_WATCH_INTERVAL_MS)
    );
    assert_eq!(parse_loc_watch_interval_ms("loc.watch:5000"), Ok(5_000));
    assert_eq!(parse_loc_watch_interval_ms("loc.watch:+07500"), Ok(7_500));

    assert_eq!(
        parse_loc_watch_interval_ms("players"),
        Err(CapError::bad_args_with("not a loc.watch spec"))
    );
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch.extra"),
        Err(CapError::bad_args_with("not a loc.watch spec"))
    );
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch:abc"),
        Err(CapError::bad_args_with(
            "loc.watch interval is not a number"
        ))
    );
    assert_eq!(
        parse_loc_watch_interval_ms("loc.watch:4999"),
        Err(CapError::bad_args_with(
            "loc.watch interval below the floor"
        ))
    );
    Ok(())
}

#[test]
fn speech_consent_and_microphone_refusals_emit_standardized_cap_errors() {
    assert_eq!(SpeechCaptureConsent::Granted.refusal(), None);
    assert_eq!(
        SpeechCaptureConsent::ConsentRequired.refusal(),
        Some(CapError::consent_required())
    );

    assert_eq!(SpeechMicrophone::Available.refusal(), None);
    assert_eq!(
        SpeechMicrophone::Unavailable.refusal(),
        Some(CapError::device_lacks_affordance())
    );
}
