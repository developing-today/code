//! Contract tests for `WANTS_PROTOCOL.md` Section 3 (lines 171-230):
//! `result_event` vs `subscription_refused_event` wire JSON and `MAX_EVENT_BYTES`
//! asymmetry, `LocationSource`/`LocationReading`, `loc_watch_reading_event`, and
//! `loc_watch_revocation_event`.

use id_caps::world_caps::{
    CapError, LocationReading, LocationSource, MAX_EVENT_BYTES, loc_watch_reading_event,
    loc_watch_revocation_event, result_event, subscription_refused_event,
};

#[test]
fn section3_result_event_envelopes_and_max_event_bytes_fallback() {
    assert_eq!(MAX_EVENT_BYTES, 65_536);

    let ok_raw = result_event("r1", Ok(serde_json::json!({"ok_count": 3})));
    let ok_parsed = serde_json::from_str::<serde_json::Value>(&ok_raw);
    assert!(ok_parsed.is_ok());
    if let Ok(v) = ok_parsed {
        assert_eq!(v["cap"], "result");
        assert_eq!(v["id"], "r1");
        assert_eq!(v["ok"], true);
        assert_eq!(v["value"]["ok_count"], 3);
        assert!(v.get("error").is_none());
        assert!(v.get("reason").is_none());
    }

    let err_no_reason = result_event("r2", Err(CapError::denied()));
    let err_no_reason_parsed = serde_json::from_str::<serde_json::Value>(&err_no_reason);
    assert!(err_no_reason_parsed.is_ok());
    if let Ok(v) = err_no_reason_parsed {
        assert_eq!(v["cap"], "result");
        assert_eq!(v["id"], "r2");
        assert_eq!(v["ok"], false);
        assert_eq!(v["error"], "cap_denied");
        assert!(v.get("reason").is_none());
    }

    let err_with_reason = result_event("r3", Err(CapError::bad_args_with("malformed_url")));
    let err_with_reason_parsed = serde_json::from_str::<serde_json::Value>(&err_with_reason);
    assert!(err_with_reason_parsed.is_ok());
    if let Ok(v) = err_with_reason_parsed {
        assert_eq!(v["error"], "bad_args");
        assert_eq!(v["reason"], "malformed_url");
    }

    // Oversized Ok(value) and oversized Err(error) both fall back to result_too_large without reason.
    let huge = "x".repeat(MAX_EVENT_BYTES + 128);
    for oversized in [
        result_event("big-ok", Ok(serde_json::json!(huge.clone()))),
        result_event("big-err", Err(CapError::failed_with(huge))),
    ] {
        assert!(oversized.len() <= MAX_EVENT_BYTES);
        let parsed = serde_json::from_str::<serde_json::Value>(&oversized);
        assert!(parsed.is_ok());
        if let Ok(v) = parsed {
            assert_eq!(v["cap"], "result");
            assert_eq!(v["ok"], false);
            assert_eq!(v["error"], "result_too_large");
            assert!(v.get("reason").is_none());
        }
    }
}

#[test]
fn section3_subscription_refused_event_omits_max_event_bytes_fallback() {
    let bare = subscription_refused_event("time.tick:500", &CapError::denied());
    let bare_parsed = serde_json::from_str::<serde_json::Value>(&bare);
    assert!(bare_parsed.is_ok());
    if let Ok(v) = bare_parsed {
        assert_eq!(v["cap"], "subscription");
        assert_eq!(v["spec"], "time.tick:500");
        assert_eq!(v["ok"], false);
        assert_eq!(v["error"], "cap_denied");
        assert!(v.get("reason").is_none());
    }

    let huge_reason = "r".repeat(MAX_EVENT_BYTES + 256);
    let oversized_sub = subscription_refused_event(
        "loc.watch:5000",
        &CapError::bad_args_with(huge_reason.clone()),
    );
    assert!(oversized_sub.len() > MAX_EVENT_BYTES);
    let oversized_parsed = serde_json::from_str::<serde_json::Value>(&oversized_sub);
    assert!(oversized_parsed.is_ok());
    if let Ok(v) = oversized_parsed {
        assert_eq!(v["cap"], "subscription");
        assert_eq!(v["spec"], "loc.watch:5000");
        assert_eq!(v["ok"], false);
        assert_eq!(v["error"], "bad_args");
        assert_eq!(v["reason"], huge_reason);
    }
}

#[test]
fn section3_location_source_and_loc_watch_events_wire_contract() {
    for (source, wire) in [
        (LocationSource::Gnss, "gnss"),
        (LocationSource::Network, "network"),
        (LocationSource::Ip, "ip"),
        (LocationSource::CallerSupplied, "caller_supplied"),
    ] {
        assert_eq!(source.as_str(), wire);
        assert_eq!(LocationSource::parse(wire), Some(source));
    }
    assert_eq!(LocationSource::parse("gps"), None);

    let reading = LocationReading {
        lat: 44.5812,
        lon: -91.2268,
        accuracy_m: 12.5,
        fix_age_ms: 420,
        source: LocationSource::Gnss,
    };
    assert!(reading.validate().is_ok());
    assert!(reading.refuse_beyond_ceiling(12.5).is_ok());
    assert_eq!(
        reading.refuse_beyond_ceiling(10.0),
        Err(CapError::precision_ceiling())
    );

    let delivery_raw = loc_watch_reading_event(&reading);
    let delivery_parsed = serde_json::from_str::<serde_json::Value>(&delivery_raw);
    assert!(delivery_parsed.is_ok());
    if let Ok(v) = delivery_parsed {
        assert_eq!(v["cap"], "loc.watch");
        assert_eq!(v["lat"], 44.5812);
        assert_eq!(v["lon"], -91.2268);
        assert_eq!(v["accuracy_m"], 12.5);
        assert_eq!(v["fix_age_ms"], 420);
        assert_eq!(v["source"], "gnss");
    }

    let revoked_raw = loc_watch_revocation_event();
    let revoked_parsed = serde_json::from_str::<serde_json::Value>(&revoked_raw);
    assert!(revoked_parsed.is_ok());
    if let Ok(v) = revoked_parsed {
        assert_eq!(
            v,
            serde_json::json!({
                "cap": "loc.watch",
                "event": "revoked",
                "reason": "consent_withdrawn"
            })
        );
    }
}
