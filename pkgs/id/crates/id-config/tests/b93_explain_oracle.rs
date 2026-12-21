#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::explain::{SOURCE_DEFAULT, SOURCE_DOCUMENT, SOURCE_FIXED, explain};
use id_config::{CONFIG_SCHEMA_VERSION, ConfigDocument, resolved_digest};

fn sample_doc() -> String {
    format!(
        r#"{{
  "schema_version": {CONFIG_SCHEMA_VERSION},
  "config_id": "cfg-explain",
  "revision": 2,
  "mode": "hosted-tenant",
  "protocol_versions": ["id/1.0"],
  "ceilings": {{ "max_hops": 6, "max_bytes": 65536, "max_time_ms": 5000, "max_fan_out": 4 }}
}}"#
    )
}

#[test]
fn explain_reports_provenance_sources_and_matches_resolved_digest() {
    let raw = sample_doc();
    let exp = explain(&raw).unwrap();
    let resolved = ConfigDocument::parse(&raw).unwrap().resolve().unwrap();
    assert_eq!(exp.digest, resolved_digest(&resolved).unwrap());

    let cfg_id = exp.entry("config_id").unwrap();
    assert_eq!(cfg_id.source, SOURCE_DOCUMENT);

    let gate = exp.entry("gates.signature_verification").unwrap();
    assert_eq!(gate.source, SOURCE_FIXED);
    assert_eq!(gate.value, "true");

    let fanout_breadth = exp.entry("fanout.peer_breadth").unwrap();
    assert_eq!(fanout_breadth.source, SOURCE_DEFAULT);
}

#[test]
fn explain_display_contains_digest_and_is_deterministic() {
    let raw = sample_doc();
    let e1 = explain(&raw).unwrap();
    let e2 = explain(&raw).unwrap();
    assert_eq!(e1, e2);
    let rendered = e1.to_string();
    assert!(rendered.contains(&format!("digest = sha256:{}", e1.digest)));
}

#[test]
fn explain_refuses_invalid_config_document() {
    assert!(explain("{ \"schema_version\": 999 }").is_err());
}
