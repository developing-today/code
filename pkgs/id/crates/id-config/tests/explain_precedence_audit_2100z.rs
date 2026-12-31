//! Integration tests for `id_config::explain` operator pre-activation audit and provenance.
//!
//! Refs #9111, #10178.

use id_config::explain::{SOURCE_DEFAULT, SOURCE_DOCUMENT, SOURCE_FIXED, explain};
use id_config::{ConfigDocument, FIXED_GATE_IDS, resolved_digest};

#[test]
fn explain_matches_resolved_digest_and_classifies_all_provenance_layers() {
    let raw = r#"{
        "schema_version": 1,
        "config_id": "ops-audit",
        "revision": 4,
        "mode": "hosted-tenant",
        "protocol_versions": ["id/2", "id/1"],
        "ceilings": {
            "max_hops": 4,
            "max_bytes": 8192,
            "max_time_ms": 10000,
            "max_fan_out": 8
        },
        "behavior": {
            "tier": "hot"
        },
        "overrides": [
            {
                "scope": "tenant-alpha",
                "ceilings": {"max_hops": 2},
                "behavior": {"max_hops": 2}
            }
        ],
        "fanout": {
            "deadline_ms": 1000,
            "per_peer_timeout_ms": 2500
        }
    }"#;

    let exp_res = explain(raw);
    assert!(exp_res.is_ok());
    let Ok(exp) = exp_res else {
        return;
    };
    assert!(!exp.is_empty());
    assert!(exp.len() > FIXED_GATE_IDS.len());

    let doc_res = ConfigDocument::parse(raw).and_then(|d| d.resolve());
    assert!(doc_res.is_ok());
    if let Ok(resolved) = doc_res {
        let dig = resolved_digest(&resolved);
        assert_eq!(dig.ok().as_deref(), Some(exp.digest.as_str()));
    }

    // Fixed gates are always reported as SOURCE_FIXED.
    // Runtime adjudication (lane C r2): on current main, explain also
    // reports the compiled-in control link (links.control.enabled) as
    // SOURCE_FIXED, so the fixed set is the five gates plus that entry.
    let fixed_entries = exp.entries_by_source(SOURCE_FIXED);
    assert_eq!(fixed_entries.len(), FIXED_GATE_IDS.len() + 1);
    for entry in &fixed_entries {
        assert!(entry.is_fixed());
        assert_eq!(entry.value, "true");
    }
    for gate in FIXED_GATE_IDS {
        let path = format!("gates.{}", gate.replace('-', "_"));
        assert!(
            fixed_entries.iter().any(|e| e.path == path),
            "fixed gate {path} must be reported"
        );
    }
    assert!(
        fixed_entries
            .iter()
            .any(|e| e.path == "links.control.enabled"),
        "the compiled-in control link must be reported fixed"
    );

    // Document-set behavior field is attributed to SOURCE_DOCUMENT.
    let tier = exp.entry("behavior.tier");
    assert!(tier.is_some());
    if let Some(entry) = tier {
        assert_eq!(entry.source, SOURCE_DOCUMENT);
        assert_eq!(entry.value, "\"hot\"");
    }

    // Scoped override narrows ceiling and overrides behavior.max_hops.
    let hops_ceiling = exp.entry("ceilings.max_hops");
    assert!(hops_ceiling.is_some_and(|e| e.is_overridden() && e.value == "2"));
    let hops_behavior = exp.entry("behavior.max_hops");
    assert!(hops_behavior.is_some_and(|e| e.is_overridden() && e.value == "2"));

    // Fanout per_peer_timeout_ms (2500) clamped to deadline_ms (1000).
    let clamped = exp.entry("fanout.per_peer_timeout_ms");
    assert!(clamped.is_some_and(|e| e.is_clamped() && e.value == "1000"));

    // Unset fanout.peer_breadth comes from SOURCE_DEFAULT.
    let breadth = exp.entry("fanout.peer_breadth");
    assert!(breadth.is_some_and(|e| e.is_default() && e.source == SOURCE_DEFAULT));

    // Display rendering is deterministic and embeds the digest.
    let rendered_a = exp.to_string();
    let rendered_b = exp.to_string();
    assert_eq!(rendered_a, rendered_b);
    assert!(rendered_a.contains(&exp.digest));
}

#[test]
fn explain_rejects_invalid_documents_fail_closed() {
    let disabled_gate = r#"{
        "schema_version": 1,
        "config_id": "bad-gate",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 2, "max_bytes": 1024, "max_time_ms": 5000, "max_fan_out": 2},
        "gates": {"replay_protection": false}
    }"#;
    assert!(explain(disabled_gate).is_err());
}
