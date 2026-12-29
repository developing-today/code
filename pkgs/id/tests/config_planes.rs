//! Plane composition, slice 9111-03 (#10194; #9111 record §2, §3.2–§3.5,
//! §7.4).
//!
//! Oracle, stated before the code: invalid combinations cannot infer peer
//! trust from link kind, or authorization from storage or tier selection.
//! Concretely:
//!
//! - authorization is the #9141 class ceiling (fully trusted: every
//!   operation; send only: no `sync.accept`; accept signed from: no
//!   `sync.send`; unknown: nothing), with `relay` needing both
//!   `fully_trusted` and `relay_granted`, and then the entry's own grant;
//!   nothing else moves it;
//! - the carrying link kind is a function of the link plane alone;
//! - an operation goes ahead only when it is both authorized and carried;
//! - a peer entry whose class contradicts its grants is rejected whatever
//!   the other planes say;
//! - a policy outside its `valid_from` / `expires_at` window, and a peer
//!   with no entry, are denied.
//!
//! The verifier is an exhaustive matrix: every class, every operation
//! subset and both `relay_granted` values, crossed with every link-flag
//! combination, both storage sync-participation settings, two tier sets,
//! two namespace registries and all three modes.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_config::{
    ConfigDocument, ConfigError, Denial, LinkKind, PeerClass, PeerOperation, Plane, ResolvedConfig,
    authorize, carrier, class_allows,
};
use serde_json::{Value, json};

const CLASSES: [(&str, PeerClass); 4] = [
    ("fully_trusted", PeerClass::FullyTrusted),
    ("send_only", PeerClass::SendOnly),
    ("accept_signed_from", PeerClass::AcceptSignedFrom),
    ("unknown", PeerClass::Unknown),
];

const OPERATIONS: [(&str, PeerOperation); 5] = [
    ("sync.accept", PeerOperation::SyncAccept),
    ("sync.send", PeerOperation::SyncSend),
    ("query.out", PeerOperation::QueryOut),
    ("query.answer", PeerOperation::QueryAnswer),
    ("relay", PeerOperation::Relay),
];

const MODES: [&str; 3] = ["single-node", "hosted-tenant", "federated-relay"];

/// 2026-06-01T00:00:00Z, inside every window used below.
const NOW: i64 = 1_780_272_000;

fn base(mode: &str) -> Value {
    json!({
        "schema_version": 1,
        "config_id": "cfg-planes",
        "revision": 1,
        "mode": mode,
        "protocol_versions": ["id/2.0"],
        "ceilings": {
            "max_hops": 5,
            "max_bytes": 1_048_576,
            "max_time_ms": 30_000,
            "max_fan_out": 16
        }
    })
}

fn load(value: &Value) -> Result<ResolvedConfig, ConfigError> {
    ConfigDocument::parse(&value.to_string())?.resolve()
}

/// The #9141 ceiling, written out as a table rather than derived from the
/// code under test.
const fn ceiling(class: PeerClass, operation: PeerOperation) -> bool {
    use PeerOperation::{QueryAnswer, QueryOut, SyncAccept, SyncSend};
    match class {
        PeerClass::FullyTrusted => true,
        PeerClass::SendOnly => matches!(operation, SyncSend | QueryOut | QueryAnswer),
        PeerClass::AcceptSignedFrom => matches!(operation, SyncAccept | QueryOut | QueryAnswer),
        PeerClass::Unknown => false,
    }
}

/// Whether a written entry is consistent, by the record's rules.
fn consistent(class: PeerClass, granted: &[PeerOperation], relay_granted: bool) -> bool {
    if relay_granted && class != PeerClass::FullyTrusted {
        return false;
    }
    if granted.contains(&PeerOperation::Relay) && !relay_granted {
        return false;
    }
    granted.iter().all(|&op| ceiling(class, op))
}

/// The expected authorization for a consistent entry.
fn expected(
    class: PeerClass,
    granted: &[PeerOperation],
    relay_granted: bool,
    operation: PeerOperation,
) -> Result<(), Denial> {
    if class == PeerClass::Unknown {
        return Err(Denial::UnknownClass);
    }
    if operation == PeerOperation::Relay {
        if class != PeerClass::FullyTrusted {
            return Err(Denial::ClassForbids);
        }
        if !relay_granted {
            return Err(Denial::RelayNotGranted);
        }
    } else if !ceiling(class, operation) {
        return Err(Denial::ClassForbids);
    }
    if granted.contains(&operation) {
        Ok(())
    } else {
        Err(Denial::NotConfigured)
    }
}

/// The expected carrier, from the link flags alone.
fn expected_carrier(
    (sync, query, send_only): (bool, bool, bool),
    operation: PeerOperation,
) -> Option<LinkKind> {
    match operation {
        PeerOperation::SyncAccept => sync.then_some(LinkKind::Sync),
        PeerOperation::SyncSend => {
            if sync {
                Some(LinkKind::Sync)
            } else {
                send_only.then_some(LinkKind::SendOnly)
            }
        }
        PeerOperation::QueryOut | PeerOperation::QueryAnswer | PeerOperation::Relay => {
            query.then_some(LinkKind::Query)
        }
    }
}

struct Entry {
    peer_id: String,
    class: PeerClass,
    granted: Vec<PeerOperation>,
    relay_granted: bool,
    json: Value,
}

/// Every class × operation subset × relay grant, as written entries.
fn all_entries() -> Vec<Entry> {
    let mut entries = Vec::new();
    for (class_name, class) in CLASSES {
        for mask in 0u32..(1 << OPERATIONS.len()) {
            for relay_granted in [false, true] {
                let chosen: Vec<_> = OPERATIONS
                    .iter()
                    .enumerate()
                    .filter(|(bit, _)| mask & (1 << bit) != 0)
                    .map(|(_, op)| *op)
                    .collect();
                let peer_id = format!("peer-{class_name}-{mask}-{relay_granted}");
                let json = json!({
                    "peer_id": peer_id,
                    "class": class_name,
                    "operations": chosen.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
                    "relay_granted": relay_granted,
                    "policy_version": 1
                });
                entries.push(Entry {
                    peer_id,
                    class,
                    granted: chosen.iter().map(|(_, op)| *op).collect(),
                    relay_granted,
                    json,
                });
            }
        }
    }
    entries
}

struct Variant {
    mode: &'static str,
    links: (bool, bool, bool),
    storage_full: bool,
    archive_tier: bool,
    server_registry: bool,
}

fn variants() -> Vec<Variant> {
    let mut out = Vec::new();
    for mode in MODES {
        for flags in 0u8..8 {
            for storage_full in [false, true] {
                for archive_tier in [false, true] {
                    for server_registry in [false, true] {
                        out.push(Variant {
                            mode,
                            links: (flags & 1 != 0, flags & 2 != 0, flags & 4 != 0),
                            storage_full,
                            archive_tier,
                            server_registry,
                        });
                    }
                }
            }
        }
    }
    out
}

fn document(variant: &Variant, peers: &[&Value]) -> Value {
    let mut doc = base(variant.mode);
    let (sync, query, send_only) = variant.links;
    doc["links"] = json!({
        "sync": { "enabled": sync },
        "query": { "enabled": query },
        "send_only": { "enabled": send_only }
    });
    let participation = if variant.storage_full { "full" } else { "none" };
    doc["storage"] = json!({
        "local_store": { "sync_participation": participation },
        "event_log": { "sync_participation": participation }
    });
    if variant.archive_tier {
        doc["tiers"] = json!({ "archive": { "placement": "local", "retention": "30d" } });
    }
    if variant.server_registry {
        doc["namespaces"] = json!({ "registry": "server:planes-node" });
    }
    doc["peers"] = Value::Array(peers.iter().map(|peer| (*peer).clone()).collect());
    doc
}

#[test]
fn authorization_is_the_peer_plane_alone_and_carriage_the_link_plane_alone() {
    let entries = all_entries();
    let valid: Vec<&Entry> = entries
        .iter()
        .filter(|e| consistent(e.class, &e.granted, e.relay_granted))
        .collect();
    assert!(valid.len() > 20, "the matrix must hold real cases");
    let peers: Vec<&Value> = valid.iter().map(|e| &e.json).collect();

    let mut checked = 0usize;
    for variant in variants() {
        let resolved = load(&document(&variant, &peers))
            .unwrap_or_else(|err| panic!("{}: {err:?}", variant.mode));
        for entry in &valid {
            for (name, operation) in OPERATIONS {
                let decision = resolved.decide(&entry.peer_id, operation, NOW);
                let want = expected(entry.class, &entry.granted, entry.relay_granted, operation);
                assert_eq!(
                    decision.authorization,
                    want,
                    "{} {name} under mode {} links {:?} storage_full {} archive {} server {}",
                    entry.peer_id,
                    variant.mode,
                    variant.links,
                    variant.storage_full,
                    variant.archive_tier,
                    variant.server_registry
                );
                assert_eq!(
                    decision.carrier,
                    expected_carrier(variant.links, operation),
                    "{name} carrier under links {:?}",
                    variant.links
                );
                assert_eq!(
                    decision.allowed(),
                    want.is_ok() && decision.carrier.is_some(),
                    "{} {name}: the decision is the conjunction",
                    entry.peer_id
                );
                checked += 1;
            }
        }
    }
    assert_eq!(checked, valid.len() * OPERATIONS.len() * variants().len());
}

#[test]
fn an_enabled_link_never_grants_trust() {
    let entries = all_entries();
    let unknown = entries
        .iter()
        .find(|e| e.class == PeerClass::Unknown && e.granted.is_empty() && !e.relay_granted)
        .unwrap();
    let all_on = Variant {
        mode: "federated-relay",
        links: (true, true, true),
        storage_full: true,
        archive_tier: true,
        server_registry: true,
    };
    let resolved = load(&document(&all_on, &[&unknown.json])).unwrap();
    for (name, operation) in OPERATIONS {
        let decision = resolved.decide(&unknown.peer_id, operation, NOW);
        assert_eq!(decision.authorization, Err(Denial::UnknownClass), "{name}");
        assert!(decision.carrier.is_some(), "{name} has a carrier");
        assert!(!decision.allowed(), "{name}: a carrier is not trust");
    }
}

#[test]
fn a_contradictory_entry_is_rejected_whatever_the_other_planes_say() {
    let entries = all_entries();
    let invalid: Vec<&Entry> = entries
        .iter()
        .filter(|e| !consistent(e.class, &e.granted, e.relay_granted))
        .collect();
    assert!(!invalid.is_empty());
    let mut checked = 0usize;
    for variant in variants() {
        // The full plane cross for every invalid entry is large; every
        // mode and every link setting with storage and the other planes at
        // both extremes covers what could plausibly mask the rule.
        if variant.storage_full != variant.archive_tier
            || variant.archive_tier != variant.server_registry
        {
            continue;
        }
        for entry in &invalid {
            match load(&document(&variant, &[&entry.json])) {
                Err(ConfigError::PeerClassConflict { peer_id, .. }) => {
                    assert_eq!(peer_id, entry.peer_id);
                }
                other => panic!(
                    "{} under mode {} links {:?}: {other:?}",
                    entry.peer_id, variant.mode, variant.links
                ),
            }
            checked += 1;
        }
    }
    assert_eq!(checked, invalid.len() * MODES.len() * 8 * 2);
}

#[test]
fn the_class_ceiling_matches_the_9141_matrix() {
    for (_, class) in CLASSES {
        for (name, operation) in OPERATIONS {
            assert_eq!(
                class_allows(class, operation),
                ceiling(class, operation),
                "{class:?} {name}"
            );
        }
    }
}

#[test]
fn a_policy_outside_its_window_and_an_absent_peer_are_denied() {
    let doc = {
        let mut doc = base("federated-relay");
        doc["links"] = json!({ "sync": { "enabled": true } });
        doc["peers"] = json!([{
            "peer_id": "windowed",
            "class": "fully_trusted",
            "operations": ["sync.accept"],
            "policy_version": 1,
            "valid_from": "2026-01-01T00:00:00Z",
            "expires_at": "2027-01-01T00:00:00Z"
        }]);
        doc
    };
    let resolved = load(&doc).unwrap();
    let from = 1_767_225_600; // 2026-01-01T00:00:00Z
    let until = 1_798_761_600; // 2027-01-01T00:00:00Z
    let at = |now| resolved.decide("windowed", PeerOperation::SyncAccept, now);

    assert_eq!(at(from - 1).authorization, Err(Denial::NotYetValid));
    assert!(at(from).allowed(), "valid_from is inclusive");
    assert!(at(NOW).allowed());
    assert!(at(until - 1).allowed());
    assert_eq!(
        at(until).authorization,
        Err(Denial::Expired),
        "expires_at is exclusive"
    );
    assert_eq!(
        authorize(&resolved.peers, "nobody", PeerOperation::SyncAccept, NOW),
        Err(Denial::UnknownPeer)
    );
    assert_eq!(
        resolved
            .decide("nobody", PeerOperation::SyncAccept, NOW)
            .carrier,
        Some(LinkKind::Sync),
        "the link plane answers even for a peer it knows nothing about"
    );
}

// Oracle: the half-open interval [0.100, 0.900) and integer-second API
// values denote exact instants, never the containing one-second bucket.
#[test]
fn fractional_peer_boundaries_are_exact() {
    let mut doc = base("federated-relay");
    doc["links"] = json!({ "sync": { "enabled": true } });
    doc["peers"] = json!([{
        "peer_id": "fractional", "class": "fully_trusted",
        "operations": ["sync.accept"], "policy_version": 1,
        "valid_from": "1970-01-01T00:00:00.100Z",
        "expires_at": "1970-01-01T01:30:00.900+01:30"
    }]);
    let resolved = load(&doc).unwrap();
    let at = |now| resolved.decide_nanos("fractional", PeerOperation::SyncAccept, now);
    assert_eq!(at(99_999_999).authorization, Err(Denial::NotYetValid));
    assert!(at(100_000_000).allowed());
    assert!(at(899_999_999).allowed());
    assert_eq!(at(900_000_000).authorization, Err(Denial::Expired));

    // A sub-nanosecond boundary must not be rounded onto a representable tick.
    doc["peers"][0]["valid_from"] = json!("1969-12-31T23:59:59.9999999999Z");
    doc["peers"][0]["expires_at"] = json!("1970-01-01T00:00:00.0000000001Z");
    let tiny = load(&doc).unwrap();
    assert_eq!(
        tiny.decide_nanos("fractional", PeerOperation::SyncAccept, -1)
            .authorization,
        Err(Denial::NotYetValid)
    );
    assert!(
        tiny.decide_nanos("fractional", PeerOperation::SyncAccept, 0)
            .allowed()
    );
    assert_eq!(
        tiny.decide_nanos("fractional", PeerOperation::SyncAccept, 1)
            .authorization,
        Err(Denial::Expired)
    );
    doc["peers"][0]["valid_from"] = json!("1970-01-01T00:00:00.100Z");

    // Single bounds must also retain their meaning in the legacy API.
    doc["peers"][0]
        .as_object_mut()
        .unwrap()
        .remove("expires_at");
    let from_only = load(&doc).unwrap();
    assert_eq!(
        from_only
            .decide("fractional", PeerOperation::SyncAccept, 0)
            .authorization,
        Err(Denial::NotYetValid)
    );
    assert!(
        from_only
            .decide("fractional", PeerOperation::SyncAccept, 1)
            .allowed()
    );
    doc["peers"][0]
        .as_object_mut()
        .unwrap()
        .remove("valid_from");
    doc["peers"][0]["expires_at"] = json!("1970-01-01T00:00:00.900Z");
    let until_only = load(&doc).unwrap();
    assert!(
        until_only
            .decide("fractional", PeerOperation::SyncAccept, 0)
            .allowed()
    );
    assert_eq!(
        until_only
            .decide("fractional", PeerOperation::SyncAccept, 1)
            .authorization,
        Err(Denial::Expired)
    );
}

proptest::proptest! {
    // Oracle: integer nanosecond interval arithmetic is independent of the
    // decimal parser. Equivalent offsets and trailing zeroes do not change it.
    #[test]
    fn fractional_windows_match_integer_interval_model(
        from in 0u32..1_000_000_000,
        until in 0u32..1_000_000_000,
        now in -1_000_000_000i128..2_000_000_000,
    ) {
        let mut doc = base("federated-relay");
        doc["links"] = json!({ "sync": { "enabled": true } });
        doc["peers"] = json!([{
            "peer_id": "fractional", "class": "fully_trusted",
            "operations": ["sync.accept"], "policy_version": 1,
            "valid_from": format!("1970-01-01T00:00:00.{from:09}00Z"),
            "expires_at": format!("1970-01-01T01:00:00.{until:09}+01:00")
        }]);
        let result = load(&doc);
        if until <= from {
            proptest::prop_assert!(matches!(result, Err(ConfigError::EmptyPeerWindow(_))));
        } else {
            let resolved = result.unwrap();
            let expected = if now < i128::from(from) {
                Err(Denial::NotYetValid)
            } else if now >= i128::from(until) {
                Err(Denial::Expired)
            } else { Ok(()) };
            proptest::prop_assert_eq!(resolved.decide_nanos("fractional", PeerOperation::SyncAccept, now).authorization, expected);
        }
    }
}

#[test]
fn control_is_always_on_and_carries_no_peer_operation() {
    let resolved = load(&base("single-node")).unwrap();
    assert!(LinkKind::Control.enabled_in(&resolved.links));
    for kind in [LinkKind::Sync, LinkKind::Query, LinkKind::SendOnly] {
        assert!(!kind.enabled_in(&resolved.links), "{kind:?} defaults off");
    }
    for (name, operation) in OPERATIONS {
        assert!(
            !LinkKind::carriers(operation).contains(&LinkKind::Control),
            "{name}"
        );
        assert_eq!(carrier(&resolved.links, operation), None, "{name}");
    }
}

#[test]
fn every_plane_names_its_own_document_section() {
    for plane in Plane::ALL {
        assert_eq!(Plane::of_section(plane.section()), Some(plane));
    }
    let sections: std::collections::BTreeSet<_> = Plane::ALL.iter().map(|p| p.section()).collect();
    assert_eq!(sections.len(), Plane::ALL.len(), "sections are distinct");
    for other in [
        "behavior",
        "ceilings",
        "extensions",
        "gates",
        "protocol_versions",
    ] {
        assert_eq!(Plane::of_section(other), None, "{other} is not a plane");
    }
}
