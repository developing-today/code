#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs
)]

use id_web::presentation::Pages;
use id_web::runs::{
    APP_ENV, APP_MANIFEST_PATH, ClientAnnouncement, ClientKind, DEFAULT_RUN_TIMEOUT,
    DEFAULT_STREAM_CAP, ManifestCapabilities, RUNS_PATH, RunManifest, RunRequest, StdinMode,
    StdinSpec, load_app, validate,
};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

#[test]
fn runs_constants_and_client_kind_labels() {
    assert_eq!(RUNS_PATH, "/v1/runs");
    assert_eq!(APP_MANIFEST_PATH, "/v1/apps/{app}/manifest");
    assert_eq!(APP_ENV, "ID_RUN_APP");
    assert_eq!(DEFAULT_RUN_TIMEOUT, Duration::from_secs(300));
    assert_eq!(DEFAULT_STREAM_CAP, 8 * 1024 * 1024);

    assert_eq!(ClientKind::Web.as_str(), "web");
    assert_eq!(ClientKind::Wasi.as_str(), "wasi");
    assert_eq!(ClientKind::Cli.as_str(), "cli");
    assert_eq!(ClientKind::Other.as_str(), "other");
}

#[test]
fn runs_validate_and_load_app_capability_contract() {
    let mut map = BTreeMap::new();
    map.insert(
        "demo".to_owned(),
        RunManifest {
            app: "demo".to_owned(),
            version: "1.0.0".to_owned(),
            client_side: Vec::new(),
            capabilities: ManifestCapabilities {
                required: vec!["notes.read".to_owned()],
                optional: vec!["notes.write".to_owned()],
            },
            pages: Pages::default(),
            transport: None,
            root: None,
        },
    );
    let apps = Arc::new(map);

    let req = RunRequest {
        app: Some("demo".to_owned()),
        argv: vec!["--help".to_owned()],
        env: BTreeMap::new(),
        stdin: StdinSpec {
            mode: StdinMode::Body,
            data: Some("hi".to_owned()),
            data_base64: None,
        },
        client: Some(ClientAnnouncement {
            kind: ClientKind::Web,
            features: Vec::new(),
        }),
        capabilities: vec!["notes.read".to_owned()],
        session: None,
    };

    let stdin_bytes = validate(&req).expect("valid request");
    assert_eq!(stdin_bytes, Some(b"hi".to_vec()));

    let grant = load_app(&apps, &req)
        .expect("app grant succeeds")
        .expect("app grant present");
    assert_eq!(grant.app, "demo");
    assert_eq!(grant.client_kind, ClientKind::Web);
    assert_eq!(grant.granted, vec!["notes.read".to_owned()]);
}
