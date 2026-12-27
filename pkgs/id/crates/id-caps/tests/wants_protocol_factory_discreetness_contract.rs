//! Contract tests pinning the live `id_caps::factory_discreetness` surface
//! against `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md` (which currently has zero
//! mentions of `factory_discreetness`, `DiscreetnessProof`,
//! `DiscreetnessRefusal`, `verify_factory_discreetness`,
//! `SenseKeyProjection`, `SenseKeyRefusal`, or `sense_key_projection`).
//!
//! Drift findings captured in `EXPOSITION.md` / `PROPOSED_ISSUES.md`:
//! - `WANTS_PROTOCOL.md` omits the KeyKOS-style Factory Discreetness pre-flight
//!   proof (`verify_factory_discreetness`) and its strict refusal precedence:
//!   `UncertifiedScan` -> `UndeclaredUse` -> `ExfiltrationReachable`
//!   (`ExternalIo` union `CrossAppBridge`) -> `StateWriteReachable`.
//! - `WANTS_PROTOCOL.md` omits Sense-Key read-only attenuation
//!   (`sense_key_projection`), which projects `used_pure` union `AmbientRead`
//!   capabilities and fails closed on any other `ImpurityKind` or unclassified
//!   `used_impure` entry.

use std::collections::BTreeSet;

use id_caps::factory_discreetness::{
    DiscreetnessProof, DiscreetnessRefusal, SenseKeyProjection, SenseKeyRefusal,
    sense_key_projection, verify_factory_discreetness,
};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::WANTS_VERSION;
use id_caps::world_caps::ImpurityKind;
use proptest::prelude::*;

fn names(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

fn build_scan(used: &[&str], certified: bool, partial: bool) -> Result<UsedCaps, String> {
    let scope = if partial { "partial" } else { "whole-world" };
    let record = serde_json::json!({
        "v": WANTS_VERSION,
        "subject": "worlds/factory-discreetness-contract",
        "used": used,
        "certified": certified,
        "entry_points": ["main.init", "main.wants"],
        "scope": scope,
        "unreachable_refs": [],
    });
    let text = serde_json::to_string(&record)
        .map_err(|err| format!("serialize UsedCaps record failed: {err}"))?;
    let (_subject, parsed) = UsedCaps::parse_record(&text)
        .map_err(|err| format!("UsedCaps::parse_record failed: {err}"))?;
    Ok(parsed)
}

#[test]
fn discreet_closure_with_pure_and_ambient_reads_succeeds_and_records_sets() -> Result<(), String> {
    let used = build_scan(
        &["layout.self", "fs.sandbox.read", "layout.inspect.page"],
        true,
        false,
    )?;
    let declared = names(&[
        "layout.self",
        "fs.sandbox.read",
        "layout.inspect.page",
        "kv.set",
    ]);

    let proof = verify_factory_discreetness(&used, &declared)
        .map_err(|err| format!("expected discreetness proof, got refusal: {err}"))?;

    assert_eq!(
        proof,
        DiscreetnessProof {
            used: names(&["layout.self", "fs.sandbox.read", "layout.inspect.page"]),
            declared,
            ambient_reads: names(&["fs.sandbox.read", "layout.inspect.page"]),
        }
    );
    Ok(())
}

#[test]
fn discreetness_refusal_precedence_and_display_are_pinned() -> Result<(), String> {
    // 1. Uncertified or partial scan fails closed FIRST, even when undeclared + exfiltration + state write exist.
    let uncertified = build_scan(&["exec.python", "kv.set"], false, false)?;
    let err_uncert = verify_factory_discreetness(&uncertified, &BTreeSet::new());
    assert_eq!(err_uncert, Err(DiscreetnessRefusal::UncertifiedScan));
    assert!(format!("{}", DiscreetnessRefusal::UncertifiedScan).contains("certified"));

    let partial = build_scan(&["layout.self"], false, true)?;
    assert_eq!(
        verify_factory_discreetness(&partial, &names(&["layout.self"])),
        Err(DiscreetnessRefusal::UncertifiedScan)
    );

    let unknown_dynamic = build_scan(&["layout.self", "<unknown>"], false, false)?;
    assert_eq!(
        verify_factory_discreetness(&unknown_dynamic, &names(&["layout.self", "<unknown>"])),
        Err(DiscreetnessRefusal::UncertifiedScan)
    );

    // 2. UndeclaredUse beats ExfiltrationReachable and StateWriteReachable.
    let undeclared_scan = build_scan(&["layout.self", "exec.python", "kv.set"], true, false)?;
    let err_undeclared = verify_factory_discreetness(&undeclared_scan, &names(&["layout.self"]));
    assert_eq!(
        err_undeclared,
        Err(DiscreetnessRefusal::UndeclaredUse {
            undeclared: names(&["exec.python", "kv.set"]),
        })
    );
    if let Err(refusal) = err_undeclared {
        let msg = format!("{refusal}");
        assert!(msg.contains("exec.python") && msg.contains("kv.set"));
    }

    // 3. ExfiltrationReachable (ExternalIo union CrossAppBridge) beats StateWriteReachable.
    let exfil_and_write = build_scan(
        &["layout.self", "exec.python", "portal.send", "kv.set"],
        true,
        false,
    )?;
    let err_exfil = verify_factory_discreetness(
        &exfil_and_write,
        &names(&["layout.self", "exec.python", "portal.send", "kv.set"]),
    );
    assert_eq!(
        err_exfil,
        Err(DiscreetnessRefusal::ExfiltrationReachable {
            capabilities: names(&["exec.python", "portal.send"]),
        })
    );
    if let Err(refusal) = err_exfil {
        let msg = format!("{refusal}");
        assert!(msg.contains("exec.python") && msg.contains("portal.send"));
    }

    // 4. StateWriteReachable fails closed when no exfiltration is present.
    let write_only = build_scan(&["layout.self", "kv.set", "chat.say"], true, false)?;
    let err_write = verify_factory_discreetness(
        &write_only,
        &names(&["layout.self", "kv.set", "chat.say"]),
    );
    assert_eq!(
        err_write,
        Err(DiscreetnessRefusal::StateWriteReachable {
            capabilities: names(&["kv.set", "chat.say"]),
        })
    );
    if let Err(refusal) = err_write {
        let msg = format!("{refusal}");
        assert!(msg.contains("kv.set") && msg.contains("chat.say"));
    }
    Ok(())
}

#[test]
fn sense_key_projection_projects_read_only_and_refuses_non_ambient_impurities()
-> Result<(), String> {
    let ok_scan = build_scan(
        &["layout.self", "fs.sandbox.read", "layout.inspect.page"],
        true,
        false,
    )?;
    let projection = sense_key_projection(&ok_scan.partition_by_purity())
        .map_err(|err| format!("expected sense-key projection, got refusal: {err}"))?;
    assert_eq!(
        projection,
        SenseKeyProjection {
            read_only: names(&["layout.self", "fs.sandbox.read", "layout.inspect.page"]),
        }
    );

    for (cap, expected_kind) in [
        ("chat.say", ImpurityKind::StateWrite),
        ("exec.python", ImpurityKind::ExternalIo),
        ("ipc.call", ImpurityKind::CrossAppBridge),
    ] {
        let bad_scan = build_scan(&["layout.self", cap], true, false)?;
        let refusal = sense_key_projection(&bad_scan.partition_by_purity());
        assert_eq!(
            refusal,
            Err(SenseKeyRefusal {
                capability: cap.to_owned(),
                kind: expected_kind,
            })
        );
        if let Err(err) = refusal {
            let msg = format!("{err}");
            assert!(msg.contains(cap));
            assert!(msg.contains("sense key"));
        }
    }

    // Forged partition with an unclassified entry in `used_impure` must fail closed as Unknown.
    let mut forged = build_scan(&["layout.self"], true, false)?.partition_by_purity();
    forged.used_impure.insert("unclassified.cap".to_owned());
    assert_eq!(
        sense_key_projection(&forged),
        Err(SenseKeyRefusal {
            capability: "unclassified.cap".to_owned(),
            kind: ImpurityKind::Unknown,
        })
    );
    Ok(())
}

proptest! {
    #[test]
    fn factory_discreetness_and_sense_key_decision_table(
        include_pure in any::<bool>(),
        include_ambient in any::<bool>(),
        include_state_write in any::<bool>(),
        include_external_io in any::<bool>(),
        include_bridge in any::<bool>(),
        scan_mode in 0_u8..3,
        declare_all in any::<bool>(),
    ) {
        let (certified, partial) = match scan_mode {
            0 => (true, false),
            1 => (false, false),
            _ => (false, true),
        };
        let mut caps: Vec<&str> = Vec::new();
        if include_pure {
            caps.push("layout.self");
        }
        if include_ambient {
            caps.push("fs.sandbox.read");
        }
        if include_state_write {
            caps.push("kv.set");
        }
        if include_external_io {
            caps.push("exec.python");
        }
        if include_bridge {
            caps.push("portal.send");
        }

        let scan = build_scan(&caps, certified, partial)
            .map_err(|err| TestCaseError::fail(err))?;
        let declared = if declare_all {
            names(&caps)
        } else {
            BTreeSet::new()
        };

        let discreet_res = verify_factory_discreetness(&scan, &declared);
        if !certified || partial {
            prop_assert_eq!(discreet_res, Err(DiscreetnessRefusal::UncertifiedScan));
        } else if !declare_all && !caps.is_empty() {
            prop_assert_eq!(
                discreet_res,
                Err(DiscreetnessRefusal::UndeclaredUse {
                    undeclared: names(&caps),
                })
            );
        } else if include_external_io || include_bridge {
            let mut expected_exfil = BTreeSet::new();
            if include_external_io {
                expected_exfil.insert("exec.python".to_owned());
            }
            if include_bridge {
                expected_exfil.insert("portal.send".to_owned());
            }
            prop_assert_eq!(
                discreet_res,
                Err(DiscreetnessRefusal::ExfiltrationReachable {
                    capabilities: expected_exfil,
                })
            );
        } else if include_state_write {
            prop_assert_eq!(
                discreet_res,
                Err(DiscreetnessRefusal::StateWriteReachable {
                    capabilities: names(&["kv.set"]),
                })
            );
        } else {
            let mut expected_ambient = BTreeSet::new();
            if include_ambient {
                expected_ambient.insert("fs.sandbox.read".to_owned());
            }
            prop_assert_eq!(
                discreet_res,
                Ok(DiscreetnessProof {
                    used: names(&caps),
                    declared,
                    ambient_reads: expected_ambient,
                })
            );
        }

        let sense_res = sense_key_projection(&scan.partition_by_purity());
        if include_state_write || include_external_io || include_bridge {
            prop_assert!(sense_res.is_err());
        } else {
            prop_assert_eq!(
                sense_res,
                Ok(SenseKeyProjection {
                    read_only: names(&caps),
                })
            );
        }
    }
}
