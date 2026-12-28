//! Cross-platform presenter parity tests for `id-bevy-presenter` covering
//! `Surface`/`SurfaceGrants`/`device_manifest` provider mapping and
//! `remote::{Request, Reply}` JSON round-trips (Refs #5781, #13705).

use std::error::Error;

use id_bevy_presenter::remote::{MAX_BATCHES_PER_READ, Reply, Request};
use id_bevy_presenter::{SURFACE_SIZE, Surface, SurfaceGrants, device_manifest};
use serde_json::json;

type TestResult = Result<(), Box<dyn Error>>;

#[test]
fn provider_surface_grants_and_device_manifest_enforce_strict_matching() -> TestResult {
    let (w, h) = SURFACE_SIZE;
    let manifest = device_manifest(w, h);
    assert_eq!(manifest.display["kind"], "pixel");
    assert_eq!(manifest.display["width"], w);
    assert_eq!(manifest.display["height"], h);
    assert_eq!(manifest.network["transport"], "shell-contract");

    for surface in Surface::ALL {
        assert_eq!(Surface::from_label(surface.label()), Some(surface));
    }
    assert_eq!(Surface::from_label("AUDIO_OUT"), None);

    let partial = SurfaceGrants::from_granted_names(&["Screen".to_owned(), "Key".to_owned()])
        .map_err(|e| format!("{e:?}"))?;
    assert!(partial.allows(Surface::Render));
    assert!(partial.allows(Surface::Input));
    assert!(!partial.allows(Surface::AudioOut));
    assert_eq!(partial.missing(), vec![Surface::AudioOut]);
    assert_eq!(partial.labels(), vec!["render", "input"]);

    assert!(SurfaceGrants::from_granted_names(&["InvalidSurface".to_owned()]).is_err());
    Ok(())
}

#[test]
fn remote_protocol_requests_and_replies_roundtrip_cleanly() -> TestResult {
    assert_eq!(MAX_BATCHES_PER_READ, 1024);

    let reqs = [
        Request::Hello {
            device: json!({"kind": "pixel", "width": 640, "height": 360}),
        },
        Request::ReadAfter {
            after: Some(12),
            max: 32,
        },
        Request::PendingAfter { after: Some(12) },
        Request::Submit {
            frame: json!({"type": "input", "data_hex": "7b7d"}),
        },
    ];
    for req in reqs {
        let json_text = serde_json::to_string(&req)?;
        let decoded: Request = serde_json::from_str(&json_text)?;
        assert_eq!(decoded, req);
    }

    let replies = [
        Reply::Welcome {
            granted: vec!["Screen".to_owned(), "Key".to_owned()],
        },
        Reply::Refused {
            reason: "capacity".to_owned(),
        },
        Reply::Batches { batches: vec![] },
        Reply::Pending { pending: 5 },
        Reply::Accepted { position: 42 },
        Reply::Rejected {
            reason: "stale".to_owned(),
        },
    ];
    for rep in replies {
        let json_text = serde_json::to_string(&rep)?;
        let decoded: Reply = serde_json::from_str(&json_text)?;
        assert_eq!(decoded, rep);
    }
    Ok(())
}
