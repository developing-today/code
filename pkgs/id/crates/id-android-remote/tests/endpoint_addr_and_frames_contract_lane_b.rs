//! Host integration tests for `id_android_remote` endpoint-address parsing,
//! session update decoding, and client frame validation contracts.

use std::net::SocketAddr;

use id_android_remote::{
    INITIAL_VIEW_TIMEOUT, RECORDED_CAPABILITY_PLACEHOLDER, RemoteInputRefusal, RemoteSessionUpdate,
    RemoteView, check_client_frame, parse_endpoint_addr, parse_session_update, parse_view_frame,
    tap_pointer_frames,
};
use iroh::{EndpointAddr, EndpointId, TransportAddr};
use serde_json::json;

#[test]
fn parse_endpoint_addr_accepts_bare_id_compact_ip_and_rejects_malformed() -> Result<(), String> {
    let id_hex = "01".repeat(32);
    let endpoint_id: EndpointId = id_hex
        .parse()
        .map_err(|err| format!("parse endpoint id: {err}"))?;

    let bare = parse_endpoint_addr(&id_hex)
        .map_err(|err| format!("parse bare endpoint id: {err}"))?;
    assert_eq!(bare, EndpointAddr::from(endpoint_id));

    let sock: SocketAddr = "127.0.0.1:41234"
        .parse()
        .map_err(|err| format!("parse socket addr: {err}"))?;
    let compact = parse_endpoint_addr(&format!("{id_hex}@{sock}"))
        .map_err(|err| format!("parse compact endpoint addr: {err}"))?;
    assert_eq!(
        compact,
        EndpointAddr::from_parts(endpoint_id, [TransportAddr::Ip(sock)])
    );

    assert!(parse_endpoint_addr("").is_err());
    assert!(parse_endpoint_addr("not-an-endpoint").is_err());
    assert!(parse_endpoint_addr(&format!("{id_hex}@not-a-socket")).is_err());
    Ok(())
}

#[test]
fn parse_session_update_handles_view_input_refused_and_rejects_invalid_frames() -> Result<(), String> {
    let view_frame = json!({
        "type": "view",
        "sequence": 42,
        "view_revision": 3,
        "data": "launchpad: ready",
    });
    let view_update = parse_session_update(&view_frame)
        .map_err(|err| format!("parse view update: {err}"))?;
    assert_eq!(
        view_update,
        Some(RemoteSessionUpdate::View(RemoteView {
            sequence: 42,
            data: String::from("launchpad: ready"),
            surface: None,
        }))
    );

    let refused_frame = json!({
        "type": "input_refused",
        "event": "secondary_press",
        "environment": "android",
        "reason": "no_secondary_button",
    });
    let refusal_update = parse_session_update(&refused_frame)
        .map_err(|err| format!("parse refusal update: {err}"))?;
    assert_eq!(
        refusal_update,
        Some(RemoteSessionUpdate::InputRefused(RemoteInputRefusal {
            event: String::from("secondary_press"),
            reason: String::from("no_secondary_button"),
        }))
    );
    assert_eq!(
        parse_view_frame(&refused_frame).map_err(|err| format!("parse_view_frame: {err}"))?,
        None
    );

    assert!(parse_session_update(&json!({"type": "unknown_frame_v99"})).is_err());
    Ok(())
}

#[test]
fn check_client_frame_accepts_tap_frames_and_rejects_unknown_client_frames() -> Result<(), String> {
    assert!(INITIAL_VIEW_TIMEOUT.as_secs() > 0);
    assert!(!RECORDED_CAPABILITY_PLACEHOLDER.is_empty());

    for frame in tap_pointer_frames(5, 9, 45) {
        let kind = check_client_frame(&frame)
            .map_err(|err| format!("tap frame rejected: {err}"))?;
        assert_eq!(kind, "pointer");
    }

    assert!(check_client_frame(&json!({"type": "unrecognized_event"})).is_err());
    Ok(())
}
