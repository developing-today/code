//! Opt-in capability profile for a Postgres record store (ID/Atlas 9110-10,
//! issue #10175).
//!
//! This crate declares the stable port contract a Postgres adapter must meet.
//! It does not connect to a database or claim configuration-dependent
//! durability. The root `id` package exposes it only through the explicit
//! `postgres-profile` feature so default builds do not select Postgres.

use id_core::port::{
    CapabilityId, PORT_CONTRACT_VERSION, Port, PortDescriptor, PortKind, PortLimits,
    RecordStorePort, SemanticGuarantees,
};

/// A commit spanning multiple records in one Postgres database transaction.
pub const TXN_MULTI_RECORD: CapabilityId = CapabilityId("store.txn.multi-record");
/// A commit spanning all namespaces in the selected Postgres database.
pub const TXN_WHOLE_DATABASE: CapabilityId = CapabilityId("store.txn.whole-database");

/// Conservative description of one explicitly selected Postgres record store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostgresProfile {
    descriptor: PortDescriptor,
}

impl PostgresProfile {
    /// Build a profile for a deployment-owned resource and authorization scope.
    ///
    /// `resource_id` is an opaque stable name, not a connection string. The
    /// profile deliberately does not encode credentials or network addresses.
    #[must_use]
    pub fn new(resource_id: impl Into<String>, scope: impl Into<String>) -> Self {
        Self {
            descriptor: PortDescriptor {
                kind: PortKind::RecordStore,
                contract_version: PORT_CONTRACT_VERSION,
                resource_id: resource_id.into(),
                scope: scope.into(),
                required_capabilities: Vec::new(),
                optional_capabilities: vec![
                    CapabilityId::SCAN,
                    TXN_MULTI_RECORD,
                    TXN_WHOLE_DATABASE,
                ],
                guarantees: SemanticGuarantees {
                    // Durability depends on the selected server's synchronous
                    // commit and storage configuration, so this profile makes
                    // no unconditional durability claim.
                    durable: false,
                    atomic_commit: true,
                    ..SemanticGuarantees::default()
                },
                limits: PortLimits::default(),
            },
        }
    }
}

impl Port for PostgresProfile {
    fn descriptor(&self) -> &PortDescriptor {
        &self.descriptor
    }
}

impl RecordStorePort for PostgresProfile {}
