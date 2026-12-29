//! Defensive offline-replay verification tests for `id_caps::factory_discreetness`.
//!
//! Covers discreetness proof construction for pure + ambient-read closures,
//! strict check-ordering precedence (`UncertifiedScan` > `UndeclaredUse` >
//! `ExfiltrationReachable` > `StateWriteReachable`), analyzer-sealed
//! certification enforcement (`#25003`), unioning of `ExternalIo` and
//! `CrossAppBridge` under `ExfiltrationReachable`, and `sense_key_projection`
//! read-only attenuation and fail-closed refusals.
//!
//! Refs #21477.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::factory_discreetness::{
    DiscreetnessRefusal, SenseKeyRefusal, sense_key_projection, verify_factory_discreetness,
};
use id_caps::used_caps::{PurityPartition, UsedCaps};
use id_caps::world_caps::{ImpurityKind, PurityLevel, WANTS_VERSION};

fn names(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

/// Restores a persisted analyzer-certified `UsedCaps` record via the public
/// `UsedCaps::parse_record` boundary (works under default crate features).
fn certified_record(used: &[&str]) -> UsedCaps {
    let used_json: Vec<String> = used.iter().map(|s| format!("\"{s}\"")).collect();
    let text = format!(
        "{{\"v\":{},\"subject\":\"worlds/test-factory\",\"used\":[{}],\"certified\":true,\"entry_points\":[\"main.init\",\"main.wants\"],\"scope\":\"whole-world\"}}",
        WANTS_VERSION,
        used_json.join(",")
    );
    let (_subject, record) = UsedCaps::parse_record(&text).expect("valid certified record");
    assert!(record.certified());
    assert!(!record.partial());
    record
}

fn uncertified_record(used: &[&str], partial: bool) -> UsedCaps {
    UsedCaps::new(
        names(used),
        false,
        names(&["main.init"]),
        partial,
        BTreeSet::new(),
    )
    .expect("valid uncertified record")
}

#[test]
fn pure_and_ambient_read_closure_succeeds_even_with_extra_declared_caps() {
    let used = certified_record(&["layout.self", "fs.sandbox.read"]);
    let declared = names(&["layout.self", "fs.sandbox.read", "embed.slot"]);

    let proof = verify_factory_discreetness(&used, &declared)
        .expect("pure + ambient-read closure must be discreet");
    assert_eq!(proof.used, names(&["layout.self", "fs.sandbox.read"]));
    assert_eq!(proof.declared, declared);
    assert_eq!(proof.ambient_reads, names(&["fs.sandbox.read"]));
}

#[test]
fn uncertified_and_partial_scans_fail_closed_before_declaration_or_impurity_checks() {
    // Public `UsedCaps::new` refuses `certified = true` outright (#25003).
    assert!(
        UsedCaps::new(
            names(&["layout.self"]),
            true,
            names(&["main.init"]),
            false,
            BTreeSet::new(),
        )
        .is_err()
    );

    // Even when `exec.python` is undeclared and impure, an uncertified scan fails
    // closed with `UncertifiedScan` first.
    let uncertified = uncertified_record(&["layout.self", "exec.python"], false);
    assert_eq!(
        verify_factory_discreetness(&uncertified, &names(&["layout.self"])),
        Err(DiscreetnessRefusal::UncertifiedScan)
    );

    // A partial-scope scan with `<unknown>` also fails closed as `UncertifiedScan`.
    let partial_unknown = uncertified_record(&["layout.self", "<unknown>"], true);
    assert_eq!(
        verify_factory_discreetness(&partial_unknown, &names(&["layout.self", "<unknown>"])),
        Err(DiscreetnessRefusal::UncertifiedScan)
    );
}

#[test]
fn undeclared_use_precedes_exfiltration_and_state_write_refusals() {
    let used = certified_record(&["layout.self", "exec.python", "kv.set"]);
    let declared = names(&["layout.self"]);

    assert_eq!(
        verify_factory_discreetness(&used, &declared),
        Err(DiscreetnessRefusal::UndeclaredUse {
            undeclared: names(&["exec.python", "kv.set"]),
        })
    );
}

#[test]
fn exfiltration_unions_external_io_and_cross_app_bridge_and_precedes_state_write() {
    let used = certified_record(&["layout.self", "exec.python", "portal.send", "kv.set"]);
    let declared = names(&["layout.self", "exec.python", "portal.send", "kv.set"]);

    // ExfiltrationReachable runs before StateWriteReachable and collects both
    // ExternalIo (`exec.python`) and CrossAppBridge (`portal.send`).
    assert_eq!(
        verify_factory_discreetness(&used, &declared),
        Err(DiscreetnessRefusal::ExfiltrationReachable {
            capabilities: names(&["exec.python", "portal.send"]),
        })
    );

    // Without exfiltration capabilities, StateWriteReachable is reported.
    let write_only = certified_record(&["layout.self", "kv.set"]);
    assert_eq!(
        verify_factory_discreetness(&write_only, &names(&["layout.self", "kv.set"])),
        Err(DiscreetnessRefusal::StateWriteReachable {
            capabilities: names(&["kv.set"]),
        })
    );
}

#[test]
fn sense_key_projection_preserves_pure_and_ambient_read_capabilities() {
    let used = certified_record(&["layout.self", "fs.sandbox.read", "layout.inspect.page"]);
    let partition = used.partition_by_purity();

    let projection = sense_key_projection(&partition)
        .expect("pure and ambient-read capabilities must project onto a sense key");
    assert_eq!(
        projection.read_only,
        names(&["layout.self", "fs.sandbox.read", "layout.inspect.page"])
    );
}

#[test]
fn sense_key_projection_refuses_non_read_only_and_unclassified_impurities() {
    // StateWrite refused.
    let write_cap = certified_record(&["chat.say"]);
    assert_eq!(
        sense_key_projection(&write_cap.partition_by_purity()),
        Err(SenseKeyRefusal {
            capability: "chat.say".to_owned(),
            kind: ImpurityKind::StateWrite,
        })
    );

    // CrossAppBridge refused.
    let bridge_cap = certified_record(&["ipc.call"]);
    assert_eq!(
        sense_key_projection(&bridge_cap.partition_by_purity()),
        Err(SenseKeyRefusal {
            capability: "ipc.call".to_owned(),
            kind: ImpurityKind::CrossAppBridge,
        })
    );

    // ExternalIo refused.
    let ext_cap = certified_record(&["exec.python"]);
    assert_eq!(
        sense_key_projection(&ext_cap.partition_by_purity()),
        Err(SenseKeyRefusal {
            capability: "exec.python".to_owned(),
            kind: ImpurityKind::ExternalIo,
        })
    );

    // Inconsistent partition with `used_impure` entry omitted from `impurities`
    // fails closed with `ImpurityKind::Unknown`.
    let inconsistent = PurityPartition {
        used_pure: names(&["layout.self"]),
        used_impure: names(&["unclassified.cap"]),
        impurities: BTreeMap::new(),
        certified: true,
        certified_pure: false,
        derived_level: PurityLevel::UnscopedImpure,
    };
    assert_eq!(
        sense_key_projection(&inconsistent),
        Err(SenseKeyRefusal {
            capability: "unclassified.cap".to_owned(),
            kind: ImpurityKind::Unknown,
        })
    );
}
