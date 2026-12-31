//! Contract tests pinning the live `id_caps::embed_coupling` surface against
//! `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md` (which currently has zero mentions
//! of `embed_coupling`, `CouplingDirection`, `EmbedChannel`, `EmbedKind`,
//! `EmbedDisclosure`, `ExfiltrationWarning`, `EmbedRefusal`, `EmbedEvaluation`,
//! `unannotated_names`, or `evaluate_embed`).
//!
//! Drift findings captured in `EXPOSITION.md` / `PROPOSED_ISSUES.md`:
//! - `WANTS_PROTOCOL.md` omits the Track G §4.1-4.4 `ViewportOnly` vs
//!   `DataCoupled` embed matrix (`EmbedKind`), directional data channels
//!   (`CouplingDirection`), and tagged disclosure shapes (`EmbedDisclosure` with
//!   `shape = "separate" | "union"`).
//! - `WANTS_PROTOCOL.md` omits `ExfiltrationWarning` triggers when host data
//!   reaches a child with `>= L5FetchImpure` egress (declared `HostToChild` /
//!   `Both` channels or implied shared writable channels such as `clipboard`).
//! - `WANTS_PROTOCOL.md` omits fail-closed top admission (`EmbedRefusal` with
//!   `reason = "unannotated_providers" | "uncertified_scan"`), where waivers
//!   admit unannotated providers without lowering their `UnscopedImpure` level
//!   and uncertified scans cannot be waived by name.

use std::collections::BTreeSet;

use id_caps::composition_purity::{CapabilityProfile, profile_purity_level};
use id_caps::embed_coupling::{
    CouplingDirection, EmbedChannel, EmbedDisclosure, EmbedEvaluation, EmbedKind, EmbedRefusal,
    ExfiltrationWarning, evaluate_embed, unannotated_names,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

fn profile(names: &[&str]) -> CapabilityProfile {
    let set: BTreeSet<String> = names.iter().map(|name| (*name).to_owned()).collect();
    CapabilityProfile::from_names(&PROVIDER_REGISTRY, &set)
}

#[test]
fn embed_coupling_wire_tags_and_direction_helpers_are_pinned() -> Result<(), String> {
    let directions = [
        (CouplingDirection::HostToChild, "host_to_child", true),
        (CouplingDirection::ChildToHost, "child_to_host", false),
        (CouplingDirection::Both, "both", true),
    ];
    for (dir, wire, carries) in directions {
        assert_eq!(dir.carries_host_data(), carries);
        let encoded =
            serde_json::to_string(&dir).map_err(|err| format!("serialize direction: {err}"))?;
        assert_eq!(encoded, format!("\"{wire}\""));
        let decoded: CouplingDirection = serde_json::from_str(&encoded)
            .map_err(|err| format!("deserialize direction: {err}"))?;
        assert_eq!(decoded, dir);
    }
    assert!(CouplingDirection::HostToChild < CouplingDirection::ChildToHost);
    assert!(CouplingDirection::ChildToHost < CouplingDirection::Both);

    for (kind, wire) in [
        (EmbedKind::ViewportOnly, "viewport_only"),
        (EmbedKind::DataCoupled, "data_coupled"),
    ] {
        let encoded =
            serde_json::to_string(&kind).map_err(|err| format!("serialize kind: {err}"))?;
        assert_eq!(encoded, format!("\"{wire}\""));
        let decoded: EmbedKind =
            serde_json::from_str(&encoded).map_err(|err| format!("deserialize kind: {err}"))?;
        assert_eq!(decoded, kind);
    }

    let sep = EmbedDisclosure::Separate {
        host: profile(&["layout.self"]),
        child: profile(&["Ui"]),
    };
    let sep_val = serde_json::to_value(&sep).map_err(|err| format!("to_value sep: {err}"))?;
    assert_eq!(
        sep_val.get("shape").and_then(|v| v.as_str()),
        Some("separate")
    );

    let uni = EmbedDisclosure::Union {
        merged: profile(&["layout.self", "Ui"]),
    };
    let uni_val = serde_json::to_value(&uni).map_err(|err| format!("to_value union: {err}"))?;
    assert_eq!(uni_val.get("shape").and_then(|v| v.as_str()), Some("union"));

    let unann = EmbedRefusal::UnannotatedProviders {
        names: BTreeSet::from(["odd.cap".to_owned()]),
    };
    let unann_val =
        serde_json::to_value(&unann).map_err(|err| format!("to_value refusal: {err}"))?;
    assert_eq!(
        unann_val.get("reason").and_then(|v| v.as_str()),
        Some("unannotated_providers")
    );

    let uncert = EmbedRefusal::UncertifiedScan {
        side: "child".to_owned(),
    };
    let uncert_val =
        serde_json::to_value(&uncert).map_err(|err| format!("to_value refusal: {err}"))?;
    assert_eq!(
        uncert_val.get("reason").and_then(|v| v.as_str()),
        Some("uncertified_scan")
    );
    Ok(())
}

#[test]
fn viewport_only_vs_data_coupled_disclosure_and_exfiltration_warnings() {
    let host = profile(&["layout.self", "embed.slot"]);
    let child = profile(&["http.fetch", "Ui"]);
    let none = BTreeSet::new();

    // Empty channel name is ignored and remains ViewportOnly.
    let empty_chan = [EmbedChannel::new("", CouplingDirection::HostToChild)];
    let vp = evaluate_embed(&host, &child, &empty_chan, &none, &PROVIDER_REGISTRY);
    assert_eq!(vp.kind, EmbedKind::ViewportOnly);
    assert_eq!(vp.host_reducer_level, PurityLevel::L1Pure);
    assert_eq!(vp.child_level, PurityLevel::L5FetchImpure);
    assert_eq!(vp.envelope_level, PurityLevel::L5FetchImpure);
    assert_eq!(
        vp.disclosure,
        EmbedDisclosure::Separate {
            host: host.clone(),
            child: child.clone(),
        }
    );
    assert!(vp.exfiltration_warnings.is_empty());
    assert!(vp.admitted());

    // Declared data-coupled channels join host_reducer_level to envelope_level; only host->child or both warn.
    for (dir, expects_warning) in [
        (CouplingDirection::HostToChild, true),
        (CouplingDirection::ChildToHost, false),
        (CouplingDirection::Both, true),
    ] {
        let chans = [EmbedChannel::new("props.state", dir)];
        let eval = evaluate_embed(&host, &child, &chans, &none, &PROVIDER_REGISTRY);
        assert_eq!(eval.kind, EmbedKind::DataCoupled);
        assert_eq!(eval.host_reducer_level, PurityLevel::L5FetchImpure);
        assert_eq!(eval.envelope_level, PurityLevel::L5FetchImpure);
        assert_eq!(
            eval.disclosure,
            EmbedDisclosure::Union {
                merged: host.upsert(&child),
            }
        );
        if expects_warning {
            assert_eq!(
                eval.exfiltration_warnings,
                vec![ExfiltrationWarning {
                    channel: "props.state".to_owned(),
                    child_level: PurityLevel::L5FetchImpure,
                    egress_capabilities: BTreeSet::from(["http.fetch".to_owned()]),
                }]
            );
        } else {
            assert!(eval.exfiltration_warnings.is_empty());
        }
        assert!(eval.admitted());
    }

    // Implied shared clipboard channel escalates undeclared embed and warns on "clipboard".
    let clip_host = profile(&["clipboard.write"]);
    let clip_child = profile(&["clipboard.read", "http.fetch"]);
    let clip_eval = evaluate_embed(&clip_host, &clip_child, &[], &none, &PROVIDER_REGISTRY);
    assert_eq!(clip_eval.kind, EmbedKind::DataCoupled);
    assert_eq!(clip_eval.host_reducer_level, PurityLevel::L5FetchImpure);
    assert_eq!(clip_eval.exfiltration_warnings.len(), 1);
    assert_eq!(clip_eval.exfiltration_warnings[0].channel, "clipboard");
}

#[test]
fn fail_closed_top_unannotated_waiver_and_uncertified_refusals() {
    let host = profile(&["layout.self"]);
    let child = profile(&["Ui", "unregistered.sensor"]);
    assert_eq!(
        unannotated_names(&child, &PROVIDER_REGISTRY),
        BTreeSet::from(["unregistered.sensor".to_owned()])
    );

    let none = BTreeSet::new();
    let refused = evaluate_embed(&host, &child, &[], &none, &PROVIDER_REGISTRY);
    assert!(!refused.admitted());
    assert_eq!(refused.child_level, PurityLevel::UnscopedImpure);
    assert_eq!(
        refused.unannotated,
        BTreeSet::from(["unregistered.sensor".to_owned()])
    );
    assert_eq!(
        refused.refusals,
        vec![EmbedRefusal::UnannotatedProviders {
            names: BTreeSet::from(["unregistered.sensor".to_owned()]),
        }]
    );

    // Waiving admits the embed, preserves unannotated record, and NEVER lowers UnscopedImpure.
    let waived = BTreeSet::from(["unregistered.sensor".to_owned()]);
    let admitted = evaluate_embed(&host, &child, &[], &waived, &PROVIDER_REGISTRY);
    assert!(admitted.admitted());
    assert_eq!(admitted.child_level, PurityLevel::UnscopedImpure);
    assert_eq!(admitted.envelope_level, PurityLevel::UnscopedImpure);
    assert_eq!(
        admitted.unannotated,
        BTreeSet::from(["unregistered.sensor".to_owned()])
    );

    // Uncertified scans on either side cannot be waived by name.
    let mut bad_host = profile(&["layout.self"]);
    bad_host.certified = false;
    let mut bad_child = profile(&["Ui"]);
    bad_child.certified = false;
    let all_waived = BTreeSet::from([
        "layout.self".to_owned(),
        "Ui".to_owned(),
        "<unknown>".to_owned(),
    ]);
    let both_bad = evaluate_embed(&bad_host, &bad_child, &[], &all_waived, &PROVIDER_REGISTRY);
    assert!(!both_bad.admitted());
    assert_eq!(
        both_bad.refusals,
        vec![
            EmbedRefusal::UncertifiedScan {
                side: "host".to_owned(),
            },
            EmbedRefusal::UncertifiedScan {
                side: "child".to_owned(),
            },
        ]
    );
}

fn arb_sample_profile() -> impl Strategy<Value = CapabilityProfile> {
    (
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(|(pure, kv, fetch, clip, unann)| {
            let mut caps: Vec<&str> = Vec::new();
            if pure {
                caps.push("layout.self");
            }
            if kv {
                caps.push("kv.get");
            }
            if fetch {
                caps.push("http.fetch");
            }
            if clip {
                caps.push("clipboard.read");
            }
            if unann {
                caps.push("mystery.provider");
            }
            profile(&caps)
        })
}

fn arb_direction_opt() -> impl Strategy<Value = Option<CouplingDirection>> {
    prop_oneof![
        Just(None),
        Just(Some(CouplingDirection::HostToChild)),
        Just(Some(CouplingDirection::ChildToHost)),
        Just(Some(CouplingDirection::Both)),
    ]
}

proptest! {
    #[test]
    fn evaluate_embed_lattice_invariants_and_json_roundtrip(
        host in arb_sample_profile(),
        child in arb_sample_profile(),
        dir in arb_direction_opt(),
        waive_mystery in any::<bool>(),
    ) {
        let channels: Vec<EmbedChannel> = dir
            .map(|d| EmbedChannel::new("chan.data", d))
            .into_iter()
            .collect();
        let waived = if waive_mystery {
            BTreeSet::from(["mystery.provider".to_owned()])
        } else {
            BTreeSet::new()
        };

        let eval = evaluate_embed(&host, &child, &channels, &waived, &PROVIDER_REGISTRY);
        prop_assert!(eval.host_reducer_level <= eval.envelope_level);
        prop_assert!(eval.child_level <= eval.envelope_level);
        prop_assert!(profile_purity_level(&host, &PROVIDER_REGISTRY) <= eval.host_reducer_level);
        prop_assert_eq!(eval.admitted(), eval.refusals.is_empty());

        if dir.is_some() {
            prop_assert_eq!(eval.kind, EmbedKind::DataCoupled);
            prop_assert_eq!(eval.host_reducer_level, eval.envelope_level);
            prop_assert!(matches!(eval.disclosure, EmbedDisclosure::Union { .. }), "expected EmbedDisclosure::Union");
        }

        let json = serde_json::to_string(&eval)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        let decoded: EmbedEvaluation = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
        prop_assert_eq!(decoded, eval);
    }
}

// ---- fix-forward r11 content-compare union (published/wants-protocol-drift-20261224-232112-embed-coupling-contract-v2) ----
// Assertions unique to this generation, composed onto the generation
// already on main; main's items above are untouched. Provenance:
// run-2026-12-22-aggregate/compare_cc_r11.json + analyze_cc_r11.json.

#[test]
fn embed_coupling_wire_tags_and_direction_helpers_are_pinned_cc11() -> Result<(), String> {
    let directions = [
        (CouplingDirection::HostToChild, "host_to_child", true),
        (CouplingDirection::ChildToHost, "child_to_host", false),
        (CouplingDirection::Both, "both", true),
    ];
    for (dir, wire, carries) in directions {
        assert_eq!(dir.carries_host_data(), carries);
        let encoded =
            serde_json::to_string(&dir).map_err(|err| format!("serialize direction: {err}"))?;
        assert_eq!(encoded, format!("\"{wire}\""));
        let decoded: CouplingDirection = serde_json::from_str(&encoded)
            .map_err(|err| format!("deserialize direction: {err}"))?;
        assert_eq!(decoded, dir);
    }
    assert!(CouplingDirection::HostToChild < CouplingDirection::ChildToHost);
    assert!(CouplingDirection::ChildToHost < CouplingDirection::Both);

    for (kind, wire) in [
        (EmbedKind::ViewportOnly, "viewport_only"),
        (EmbedKind::DataCoupled, "data_coupled"),
    ] {
        let encoded =
            serde_json::to_string(&kind).map_err(|err| format!("serialize kind: {err}"))?;
        assert_eq!(encoded, format!("\"{wire}\""));
        let decoded: EmbedKind =
            serde_json::from_str(&encoded).map_err(|err| format!("deserialize kind: {err}"))?;
        assert_eq!(decoded, kind);
    }

    let sep = EmbedDisclosure::Separate {
        host: profile(&["layout.self"]),
        child: profile(&["Ui"]),
    };
    let sep_val = serde_json::to_value(&sep).map_err(|err| format!("to_value sep: {err}"))?;
    assert_eq!(
        sep_val.get("shape").and_then(|v| v.as_str()),
        Some("separate")
    );

    let uni = EmbedDisclosure::Union {
        merged: profile(&["layout.self", "Ui"]),
    };
    let uni_val = serde_json::to_value(&uni).map_err(|err| format!("to_value union: {err}"))?;
    assert_eq!(uni_val.get("shape").and_then(|v| v.as_str()), Some("union"));

    let unann = EmbedRefusal::UnannotatedProviders {
        names: BTreeSet::from(["odd.cap".to_owned()]),
    };
    let unann_val =
        serde_json::to_value(&unann).map_err(|err| format!("to_value refusal: {err}"))?;
    assert_eq!(
        unann_val.get("reason").and_then(|v| v.as_str()),
        Some("unannotated_providers")
    );

    let uncert = EmbedRefusal::UncertifiedScan {
        side: "child".to_owned(),
    };
    let uncert_val =
        serde_json::to_value(&uncert).map_err(|err| format!("to_value refusal: {err}"))?;
    assert_eq!(
        uncert_val.get("reason").and_then(|v| v.as_str()),
        Some("uncertified_scan")
    );
    Ok(())
}
