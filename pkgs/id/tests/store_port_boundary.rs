//! Store port boundary test for ID/Atlas slice 9110-01 (issue #9418).
//!
//! Oracle: **invariant** — the architecture boundary names blob, record,
//! event, world, and sync seams separately, and fixtures reject flattening.
//! Verifier: the seam-map classification table in `pkgs/id/ARCHITECTURE.md`
//! (section "Store Port Boundaries") plus the compile-time trait ownership
//! assignments below.
//!
//! Each mapped port has one concrete type family and authority. Multiple
//! ports may share an owning crate. The local [`StorePort`] trait is
//! implemented once per port, for that port's own type only, so assigning a
//! second port's kind or
//! authority to a type is a compile error at the `impl` site, and the
//! runtime classification validator rejects any table that flattens two
//! ports into one kind.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::port::Port;
use std::any::{Any, TypeId};
use std::collections::BTreeSet;
use std::path::PathBuf;

use id_store::port::Port;

/// One row of the seam-map classification: a single port, owned by a
/// single crate, holding a single authority.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PortEntry {
    kind: &'static str,
    owner_crate: &'static str,
    authority: &'static str,
}

/// Compile-time ownership assignment: a type may carry exactly one port.
trait StorePort {
    /// The port kind this type owns, including the separate record seam.
    const ENTRY: PortEntry;
}

// Blob port: content-addressed bytes, owned by `id-store`.
impl StorePort for id_store::store::StoreType {
    const ENTRY: PortEntry = PortEntry {
        kind: "blob",
        owner_crate: "id-store",
        authority: "content-addressed blob bytes and name-to-hash tags",
    };
}

// Event port: the signed event log, owned by `id-events`.
impl StorePort for id_events::event_store::EventStore {
    const ENTRY: PortEntry = PortEntry {
        kind: "event",
        owner_crate: "id-events",
        authority: "signed event log: chains, heads, fork proofs, waiting pool",
    };
}

// World port: durable world state, owned by `id-worlds`. The fsynced
// journal is the world store's durable record; modules live beside it.
impl StorePort for id_worlds::world_store::FileJournal {
    const ENTRY: PortEntry = PortEntry {
        kind: "world",
        owner_crate: "id-worlds",
        authority: "durable world state: journal replay and installed modules",
    };
}

// Sync port: delivery only, owned by `id-sync`. The envelope outbox is
// sync's durable seam; it holds pending deliveries, never store authority.
impl StorePort for id_sync::envelope_outbox::Outbox {
    const ENTRY: PortEntry = PortEntry {
        kind: "sync",
        owner_crate: "id-sync",
        authority: "pending envelope delivery only; no stored-data authority",
    };
}

// Record port: capability declarations for transaction scope, commit
// ambiguity and retry rules. This profile does not implement record IO.
impl StorePort for id_store::port_adapter::StoreProfile {
    const ENTRY: PortEntry = PortEntry {
        kind: "record",
        owner_crate: "id-store",
        authority: "record-store capability declarations: transaction scope, commit ambiguity, retry rules",
    };
}

// Message-stream port: ordered messages and per-consumer acknowledgement,
// modeled in memory by the NATS-shaped contract adapter.
impl StorePort for id_transport_nats::NatsStream {
    const ENTRY: PortEntry = PortEntry {
        kind: "message-stream",
        owner_crate: "id-transport-nats",
        authority: "ordered message delivery and per-consumer acknowledgement",
    };
}

// Request/response transport: the authenticated Iroh meta protocol handler.
impl StorePort for id_sync::protocol::MetaProtocol {
    const ENTRY: PortEntry = PortEntry {
        kind: "transport",
        owner_crate: "id-sync",
        authority: "authenticated request/response dispatch and scoped failures; no storage ownership",
    };
}

/// The classification the architecture document must agree with.
fn classification() -> Vec<PortEntry> {
    vec![
        id_store::store::StoreType::ENTRY,
        id_events::event_store::EventStore::ENTRY,
        id_worlds::world_store::FileJournal::ENTRY,
        id_sync::envelope_outbox::Outbox::ENTRY,
        id_store::port_adapter::StoreProfile::ENTRY,
        id_transport_nats::NatsStream::ENTRY,
        id_sync::protocol::MetaProtocol::ENTRY,
    ]
}

/// Why a classification table is not a valid port boundary map.
#[derive(Debug, PartialEq, Eq)]
enum FlatteningError {
    /// Two rows claim the same port kind: the ports were flattened.
    DuplicateKind(&'static str),
    /// Two rows claim the same authority: one store was made to own
    /// another store's decisions.
    DuplicateAuthority(&'static str),
    /// A required port is missing from the table.
    MissingKind(&'static str),
}

/// Validate a classification table against the boundary invariant:
/// each required kind exactly once, each with its own
/// authority.
fn validate_classification(entries: &[PortEntry]) -> Result<(), FlatteningError> {
    let mut kinds = BTreeSet::new();
    let mut authorities = BTreeSet::new();
    for entry in entries {
        if !kinds.insert(entry.kind) {
            return Err(FlatteningError::DuplicateKind(entry.kind));
        }
        if !authorities.insert(entry.authority) {
            return Err(FlatteningError::DuplicateAuthority(entry.authority));
        }
    }
    for required in [
        "blob",
        "event",
        "world",
        "sync",
        "record",
        "message-stream",
        "transport",
    ] {
        if !kinds.contains(required) {
            return Err(FlatteningError::MissingKind(required));
        }
    }
    Ok(())
}

fn assert_distinct_types<A: Any, B: Any>() {
    assert_ne!(
        TypeId::of::<A>(),
        TypeId::of::<B>(),
        "port owner types must be distinct types, not one flattened store type"
    );
}

#[test]
fn each_port_is_a_distinct_type_with_a_distinct_owner() {
    // Compile-time ownership: the four `StorePort` impls above only
    // compile because each port kind is claimed by its own type. The
    // runtime assertions pin the resulting classification.
    assert_distinct_types::<id_store::store::StoreType, id_events::event_store::EventStore>();
    assert_distinct_types::<id_store::store::StoreType, id_worlds::world_store::FileJournal>();
    assert_distinct_types::<id_store::store::StoreType, id_sync::envelope_outbox::Outbox>();
    assert_distinct_types::<id_events::event_store::EventStore, id_worlds::world_store::FileJournal>(
    );
    assert_distinct_types::<id_events::event_store::EventStore, id_sync::envelope_outbox::Outbox>();
    assert_distinct_types::<id_worlds::world_store::FileJournal, id_sync::envelope_outbox::Outbox>(
    );
    assert_distinct_types::<id_store::port_adapter::StoreProfile, id_store::store::StoreType>();
    assert_distinct_types::<id_store::port_adapter::StoreProfile, id_events::event_store::EventStore>(
    );
    assert_distinct_types::<
        id_store::port_adapter::StoreProfile,
        id_worlds::world_store::FileJournal,
    >();
    assert_distinct_types::<id_store::port_adapter::StoreProfile, id_sync::envelope_outbox::Outbox>(
    );
    assert_distinct_types::<id_transport_nats::NatsStream, id_store::store::StoreType>();
    assert_distinct_types::<id_transport_nats::NatsStream, id_sync::envelope_outbox::Outbox>();
    assert_distinct_types::<id_transport_nats::NatsStream, id_store::port_adapter::StoreProfile>();
    assert_distinct_types::<id_sync::protocol::MetaProtocol, id_store::store::StoreType>();
    assert_distinct_types::<id_sync::protocol::MetaProtocol, id_transport_nats::NatsStream>();

    let entries = classification();
    assert_eq!(entries.len(), 7);
    validate_classification(&entries).expect("the real classification is not flattened");
}

#[test]
fn record_capability_seam_has_its_own_authority() {
    // Oracle: the public record capability seam is classified independently
    // of blob bytes, signed events, world replay and pending sync delivery.
    fn assert_record_port<T: id_core::port::RecordStorePort>() {}
    assert_record_port::<id_store::port_adapter::StoreProfile>();
    let entries = classification();
    let record = entries
        .iter()
        .find(|entry| entry.kind == "record")
        .expect("the public record capability seam must be mapped");
    assert_eq!(record.owner_crate, "id-store");
    assert_eq!(
        record.authority,
        "record-store capability declarations: transaction scope, commit ambiguity, retry rules"
    );
    validate_classification(&entries).expect("record authority must stay separate");

    for profile in [
        id_store::port_adapter::redb_profile(),
        id_store::port_adapter::turso_profile(),
    ] {
        assert_eq!(
            profile.descriptor().kind,
            id_core::port::PortKind::RecordStore
        );
        for capability in [
            id_core::port::CapabilityId::RANGE_READ,
            id_core::port::CapabilityId::ORDERED_STREAM,
        ] {
            assert_eq!(
                profile.negotiate(&id_core::port::OperationRequest {
                    required_capabilities: vec![capability],
                    protocol_version: id_core::port::PORT_CONTRACT_VERSION,
                }),
                Err(id_core::port::PortError::UnsupportedCapability {
                    capability,
                    port: id_core::port::PortKind::RecordStore,
                })
            );
        }
    }
}

#[test]
fn message_stream_keeps_its_ordering_authority_separate() {
    // Oracle: NatsStream implements only the message-stream contract. Its
    // ordered delivery is supported, while blob reads and atomic outbox
    // semantics are explicitly rejected instead of being emulated.
    fn assert_message_stream<T: id_core::port::MessageStreamPort>() {}
    assert_message_stream::<id_transport_nats::NatsStream>();

    let stream = id_transport_nats::NatsStream::new(
        id_transport_nats::StreamConfig::new("orders", "orders.>"),
        "tenant:test",
    );
    assert_eq!(
        stream.descriptor().kind,
        id_core::port::PortKind::MessageStream
    );
    assert_eq!(
        stream.negotiate(&id_core::port::OperationRequest {
            required_capabilities: vec![id_core::port::CapabilityId::ORDERED_STREAM],
            protocol_version: id_core::port::PORT_CONTRACT_VERSION,
        }),
        Ok(id_core::port::NegotiatedProfile {
            kind: id_core::port::PortKind::MessageStream,
            contract_version: id_core::port::PORT_CONTRACT_VERSION,
            granted: vec![id_core::port::CapabilityId::ORDERED_STREAM],
        })
    );
    for capability in [
        id_core::port::CapabilityId::RANGE_READ,
        id_core::port::CapabilityId::ATOMIC_OUTBOX,
    ] {
        assert_eq!(
            stream.negotiate(&id_core::port::OperationRequest {
                required_capabilities: vec![capability],
                protocol_version: id_core::port::PORT_CONTRACT_VERSION,
            }),
            Err(id_core::port::PortError::UnsupportedCapability {
                capability,
                port: id_core::port::PortKind::MessageStream,
            })
        );
    }
    let entry = id_transport_nats::NatsStream::ENTRY;
    assert_eq!(entry.kind, "message-stream");
    assert_eq!(entry.owner_crate, "id-transport-nats");
    assert_eq!(
        entry.authority,
        "ordered message delivery and per-consumer acknowledgement"
    );
}

#[test]
fn mixed_port_capabilities_are_refused_without_a_partial_grant() {
    use id_core::port::{
        CapabilityId, NegotiatedProfile, OperationRequest, PORT_CONTRACT_VERSION, PortError,
        PortKind,
    };

    let redb = id_store::port_adapter::redb_profile();
    let turso = id_store::port_adapter::turso_profile();
    let stream = id_transport_nats::NatsStream::new(
        id_transport_nats::StreamConfig::new("orders", "orders.>"),
        "tenant:test",
    );
    let cases: [(&dyn Port, PortKind, CapabilityId, CapabilityId); 3] = [
        (
            &redb,
            PortKind::RecordStore,
            CapabilityId::SCAN,
            CapabilityId::ORDERED_STREAM,
        ),
        (
            &turso,
            PortKind::RecordStore,
            CapabilityId::SCAN,
            CapabilityId::ORDERED_STREAM,
        ),
        (
            &stream,
            PortKind::MessageStream,
            CapabilityId::ORDERED_STREAM,
            CapabilityId::SCAN,
        ),
    ];
    for (adapter, kind, own, foreign) in cases {
        assert_eq!(adapter.descriptor().kind, kind);
        for required_capabilities in [vec![own, foreign], vec![foreign, own]] {
            assert_eq!(
                adapter.negotiate(&OperationRequest {
                    required_capabilities,
                    protocol_version: PORT_CONTRACT_VERSION,
                }),
                Err(PortError::UnsupportedCapability {
                    capability: foreign,
                    port: kind
                }),
            );
        }

        // The supported portion of the rejected request never becomes a
        // grant. A separate compatible request works and grants only itself.
        assert_eq!(
            adapter.negotiate(&OperationRequest {
                required_capabilities: vec![own],
                protocol_version: PORT_CONTRACT_VERSION,
            }),
            Ok(NegotiatedProfile {
                kind,
                contract_version: PORT_CONTRACT_VERSION,
                granted: vec![own],
            }),
        );
        // Empty discovery is not an implicit grant of advertised capabilities.
        assert_eq!(
            adapter.negotiate(&OperationRequest {
                required_capabilities: vec![],
                protocol_version: PORT_CONTRACT_VERSION,
            }),
            Ok(NegotiatedProfile {
                kind,
                contract_version: PORT_CONTRACT_VERSION,
                granted: vec![],
            }),
        );

        // Reject an incompatible contract before interpreting any capabilities.
        for requested in [PORT_CONTRACT_VERSION - 1, PORT_CONTRACT_VERSION + 1] {
            for required_capabilities in [vec![], vec![own], vec![own, foreign], vec![foreign, own]]
            {
                assert_eq!(
                    adapter.negotiate(&OperationRequest {
                        required_capabilities,
                        protocol_version: requested,
                    }),
                    Err(PortError::VersionMismatch {
                        declared: PORT_CONTRACT_VERSION,
                        requested,
                    }),
                );
            }
        }
    }
}

#[test]
fn fixture_rejects_flattening_all_stores_into_one() {
    // The flattening fixture: one generic "store" kind claiming every
    // port, the failure mode the port contract forbids ("store
    // abstraction" merging blob/event/world/sync authority).
    let flattened = vec![
        PortEntry {
            kind: "store",
            ..id_store::store::StoreType::ENTRY
        },
        PortEntry {
            kind: "store",
            ..id_events::event_store::EventStore::ENTRY
        },
        PortEntry {
            kind: "store",
            ..id_worlds::world_store::FileJournal::ENTRY
        },
        PortEntry {
            kind: "store",
            ..id_sync::envelope_outbox::Outbox::ENTRY
        },
        PortEntry {
            kind: "store",
            ..id_store::port_adapter::StoreProfile::ENTRY
        },
        PortEntry {
            kind: "store",
            ..id_transport_nats::NatsStream::ENTRY
        },
        PortEntry {
            kind: "store",
            ..id_sync::protocol::MetaProtocol::ENTRY
        },
    ];
    assert_eq!(
        validate_classification(&flattened),
        Err(FlatteningError::DuplicateKind("store")),
        "a fixture that flattens the mapped ports into one store kind must be rejected"
    );

    // Flattening by authority instead of by kind is rejected too: neither
    // the event log nor record capability profile may claim blob authority.
    let mut merged_authority = classification();
    merged_authority[1].authority = merged_authority[0].authority;
    assert_eq!(
        validate_classification(&merged_authority),
        Err(FlatteningError::DuplicateAuthority(
            "content-addressed blob bytes and name-to-hash tags"
        ))
    );
    let mut record_claims_blob = classification();
    record_claims_blob[4].authority = record_claims_blob[0].authority;
    assert_eq!(
        validate_classification(&record_claims_blob),
        Err(FlatteningError::DuplicateAuthority(
            "content-addressed blob bytes and name-to-hash tags"
        ))
    );

    // Dropping a port (treating sync as part of the blob store, so it
    // never appears) is a missing-kind rejection, not a silent pass.
    let missing_sync = &classification()[..3];
    assert_eq!(
        validate_classification(missing_sync),
        Err(FlatteningError::MissingKind("sync"))
    );
}

fn documented_port_row_matches(table: &str, expected: PortEntry) -> bool {
    let mut rows = table.lines().filter_map(|line| {
        let row = line.trim().strip_prefix('|')?.strip_suffix('|')?;
        let mut cells = row.split('|').map(str::trim);
        let kind = cells.next()?;
        let owner = cells.next()?;
        let _types = cells.next()?;
        let _storage = cells.next()?;
        let authority = cells.next()?;
        (kind == expected.kind && cells.next().is_none()).then_some((owner, authority))
    });
    let owner_token = format!("`{}`", expected.owner_crate);
    rows.next().is_some_and(|(owner, authority)| {
        owner.contains(&owner_token) && authority == expected.authority && rows.next().is_none()
    })
}

#[test]
fn flattened_documentation_rows_cannot_pass_on_words_elsewhere() {
    let entries = classification();
    let blob = entries[0];
    let event = entries[1];
    let row = |entry: PortEntry, authority: &str| {
        format!(
            "| {} | `{}` | type | storage | {authority} |",
            entry.kind, entry.owner_crate
        )
    };
    let valid = format!(
        "{}\n{}",
        row(blob, blob.authority),
        row(event, event.authority)
    );
    assert!(documented_port_row_matches(&valid, blob));
    assert!(documented_port_row_matches(&valid, event));

    let swapped = format!(
        "{}\n{}",
        row(blob, event.authority),
        row(event, blob.authority)
    );
    assert!(!documented_port_row_matches(&swapped, blob));
    assert!(!documented_port_row_matches(&swapped, event));

    let duplicated = format!("{valid}\n{}", row(blob, blob.authority));
    assert!(!documented_port_row_matches(&duplicated, blob));
}

#[test]
fn architecture_doc_names_each_store_separately() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let doc = std::fs::read_to_string(manifest_dir.join("ARCHITECTURE.md"))
        .expect("pkgs/id/ARCHITECTURE.md must exist (consumer-owned file of 9110-01)");
    let (_, section) = doc
        .split_once("## Store Port Boundaries\n")
        .expect("ARCHITECTURE.md must carry the Store Port Boundaries section (9110-01)");
    let section = section.split("\n## ").next().expect("boundary section");
    let (_, table) = section
        .split_once("### Seam-map classification\n")
        .expect("boundary section must contain the seam-map classification");
    let table = table
        .split("\n### ")
        .next()
        .expect("classification section");
    for entry in classification() {
        assert!(
            documented_port_row_matches(table, entry),
            "expected exactly one {} row with owner {} and authority {}",
            entry.kind,
            entry.owner_crate,
            entry.authority
        );
    }
    for seam in [
        "StoreType",
        "StoreProfile",
        "EventStore",
        "FileJournal",
        "Outbox",
        "MetaProtocol",
        "consumer-owned",
        "compatibility adapter",
    ] {
        assert!(
            section.contains(seam),
            "boundary section must mention {seam}"
        );
    }
    assert!(
        section.contains("does not merge"),
        "boundary section must state that a store abstraction does not merge the ports"
    );
}

#[test]
fn research_evidence_sources_exist() {
    // The evidence files the slice's seam map is built from (issue
    // #9418): if one moves, the map and this test must be revisited.
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for rel in [
        "crates/id-store/src/store.rs",
        "crates/id-store/src/port_adapter.rs",
        "crates/id-events/src/event_store/mod.rs",
        "crates/id-worlds/src/world_store.rs",
        "crates/id-sync/src/envelope_outbox.rs",
        "crates/id-transport-nats/src/lib.rs",
        "crates/id-sync/src/protocol.rs",
    ] {
        assert!(
            manifest_dir.join(rel).exists(),
            "seam-map evidence source {rel} must exist"
        );
    }
}

#[test]
fn research_inventory_tracks_the_boundary_contract_and_its_test() {
    // Oracle: the IDEA-0014 record in the research inventory names both
    // the architecture contract and this executable boundary check.
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let inventory = std::fs::read_to_string(manifest_dir.join("book/research/idea-inventory.toml"))
        .expect("the ID research idea inventory must exist");
    let entry_start = inventory
        .find("id = \"IDEA-0014\"")
        .expect("IDEA-0014 must remain in the research inventory");
    let entry_end = inventory[entry_start..]
        .find("\n[[idea]]")
        .map(|offset| entry_start + offset)
        .unwrap_or(inventory.len());
    let entry = &inventory[entry_start..entry_end];

    assert!(
        entry.contains("Store port boundaries: separate ports per store kind, no flattening"),
        "IDEA-0014 must keep its port-boundary title"
    );
    assert!(
        entry.contains("pkgs/id/ARCHITECTURE.md"),
        "IDEA-0014 must point to its architecture contract"
    );
    assert!(
        entry.contains("pkgs/id/tests/store_port_boundary.rs"),
        "IDEA-0014 must point to the executable test that guards the contract"
    );
}

#[test]
fn research_inventory_tracks_the_browser_record_io_and_its_conformance_test() {
    // Oracle: the IDEA-0014 source inventory names the concrete record
    // operations adapter and the test that exercises those operations.
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let inventory = std::fs::read_to_string(manifest_dir.join("book/research/idea-inventory.toml"))
        .expect("the ID research idea inventory must exist");
    let entry_start = inventory
        .find("id = \"IDEA-0014\"")
        .expect("IDEA-0014 must remain in the research inventory");
    let entry_end = inventory[entry_start..]
        .find("\n[[idea]]")
        .map(|offset| entry_start + offset)
        .unwrap_or(inventory.len());
    let entry = &inventory[entry_start..entry_end];

    for source in [
        "pkgs/id/browser/src/indexeddb_store.ts",
        "pkgs/id/browser/test/indexeddb_conformance.test.ts",
    ] {
        assert!(
            entry.contains(source),
            "IDEA-0014 must cite concrete record IO evidence: {source}"
        );
    }
}

#[test]
fn record_atomic_commit_and_stream_ordering_do_not_grant_delivery_guarantees() {
    use id_core::port::{
        CapabilityId, OperationRequest, PORT_CONTRACT_VERSION, PortError, PortKind,
    };
    let redb = id_store::port_adapter::redb_profile();
    let turso = id_store::port_adapter::turso_profile();
    let stream = id_transport_nats::NatsStream::new(
        id_transport_nats::StreamConfig::new("orders", "orders.>"),
        "tenant:test",
    );

    assert!(redb.descriptor().guarantees.atomic_commit);
    assert!(turso.descriptor().guarantees.atomic_commit);
    assert!(stream.descriptor().guarantees.ordered);
    for (port, expected_kind) in [
        (&redb as &dyn Port, PortKind::RecordStore),
        (&turso as &dyn Port, PortKind::RecordStore),
        (&stream as &dyn Port, PortKind::MessageStream),
    ] {
        let descriptor = port.descriptor();
        assert_eq!(descriptor.kind, expected_kind);
        assert!(!descriptor.guarantees.atomic_outbox);
        assert!(!descriptor.guarantees.exactly_once);
        assert_eq!(
            port.negotiate(&OperationRequest {
                required_capabilities: vec![CapabilityId::ATOMIC_OUTBOX],
                protocol_version: PORT_CONTRACT_VERSION,
            }),
            Err(PortError::UnsupportedCapability {
                capability: CapabilityId::ATOMIC_OUTBOX,
                port: expected_kind,
            }),
        );
    }
}
