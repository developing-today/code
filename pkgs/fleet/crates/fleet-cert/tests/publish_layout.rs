//! Frozen distribution layout (#9163).
//! Oracles: frozen URL contract, RFC 7468 PEM media type, DER bytes
//! must equal the PEM-decoded certificate, manifest indexes every
//! emitted object by SHA-256 and is explicit while unsigned.

use fleet_cert::engine;
use fleet_cert::graph::CrossSigningMode;
use fleet_cert::model::RootCreateRequest;
use fleet_cert::publish_layout::{build_layout, manifest_signing_payload};
use fleet_cert::timeparse::Rfc3339;
use std::path::PathBuf;

fn ts(s: &str) -> Rfc3339 {
    Rfc3339::parse(s).unwrap()
}

#[test]
fn layout_emits_der_cps_and_manifest() {
    let dir = std::env::temp_dir().join(format!("fleet-pki-layout-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let bundle: PathBuf = dir.join("roots");
    engine::create_root_set(
        &RootCreateRequest {
            set_name: None,
            base_domain: None,
            organization: "DEVELOPING.TODAY LLC".into(),
            country: "US".into(),
            algorithms: vec![fleet_cert::algorithm::AlgorithmId::Ed25519],
            generation: 1,
            partition: "A".into(),
            cross_signing: CrossSigningMode::Both,
            not_before: ts("2027-01-02T00:00:00Z"),
            not_after: ts("2050-07-07T12:00:00Z"),
            cross_not_after: None,
            allow_legacy_root_strength: false,
            private_store: None,
        },
        &bundle,
    )
    .unwrap();

    let layout = build_layout(&bundle, "pki.developing.today").unwrap();
    let get = |p: &str| layout.iter().find(|a| a.path == p);
    // DER at ca/*.crt + PEM twin with RFC 7468 type
    let crt = layout
        .iter()
        .find(|a| a.path.starts_with("ca/") && a.path.ends_with(".crt"))
        .expect("ca/<issuer-id>.crt DER emitted");
    assert_eq!(crt.media_type, "application/pkix-cert");
    assert_eq!(crt.content[0], 0x30, "DER SEQUENCE, not PEM text");
    let pem = get(&crt.path.replace(".crt", ".pem")).expect("PEM twin");
    assert_eq!(pem.media_type, "application/x-pem-file");
    let decoded =
        fleet_cert::bundle::pem_decode_all(std::str::from_utf8(&pem.content).unwrap()).unwrap();
    assert_eq!(decoded[0].1, crt.content, "DER == PEM-decoded cert");
    // roots/ + bundles/ + cps + manifest
    assert!(
        layout.iter().any(|a| a.path.starts_with("roots/")),
        "roots/"
    );
    assert!(
        layout.iter().any(|a| a.path.starts_with("bundles/")),
        "bundles/"
    );
    let cps = get("cps").expect("/cps");
    assert_eq!(cps.media_type, "text/plain");
    assert!(String::from_utf8_lossy(&cps.content).contains("DEVELOPING.TODAY LLC"));
    let manifest: serde_json::Value =
        serde_json::from_slice(manifest_signing_payload(&layout).unwrap()).unwrap();
    assert_eq!(manifest["organization"], "DEVELOPING.TODAY LLC");
    assert_eq!(manifest["root_not_after"], "2050-07-07T12:00:00Z");
    assert_eq!(manifest["signature"]["status"], "unsigned-pending-ceremony");
    assert_eq!(manifest["ocsp_url"], "http://pki.developing.today/ocsp");
    for art in manifest["artifacts"].as_array().unwrap() {
        let a = get(art["path"].as_str().unwrap()).unwrap();
        assert_eq!(art["sha256"], a.sha256);
    }
    // Deterministic: rebuild is byte-identical (republish = no-op).
    let again = build_layout(&bundle, "pki.developing.today").unwrap();
    assert_eq!(layout.len(), again.len());
    for (x, y) in layout.iter().zip(&again) {
        assert_eq!(x.content, y.content);
    }
    let _ = std::fs::remove_dir_all(&dir);
}
