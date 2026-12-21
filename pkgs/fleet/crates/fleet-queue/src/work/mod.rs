//! Work-item domain models for the PM orchestration design
//! (developing-today/code#9196): pure, persistence-free models that
//! the queue/work surfaces consume. Each submodule owns one design
//! slice's contract and its tests; slices land independently as
//! their design gates clear.

pub mod activity;
pub mod authority;
pub mod completion;
pub mod context;
pub mod contracts;
pub mod degraded;
pub mod distribution;
pub mod journal;
pub mod lifecycle;
pub mod operations;
pub mod priority;
pub mod relations;
pub mod relations_import;
pub mod routing;
pub mod selection;
pub mod source_keys;
// The replica's consumer is the queue client (#8583: the laptop CLI
// holds the local replica), so it builds with the client surface as
// well as the broker surface that originally carried it.
#[cfg(any(feature = "client", feature = "queue-broker"))]
pub mod sqlite_replica;
