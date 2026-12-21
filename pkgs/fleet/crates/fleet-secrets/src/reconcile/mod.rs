//! Reconciliation library scaffolding (REC programme, #9159).
//!
//! Step 1 (REC-01a) lands [`contract`] — the shared types and
//! ports every later step consumes — plus inert placeholders for
//! the ten implementation modules. Each placeholder names its
//! owning step; later steps fill only their own file. No module
//! here registers a CLI command or a live entrypoint: the library
//! is dormant until separately authorized integration.

pub mod apply;
pub mod contract;
pub mod deletion;
pub mod executor;
pub mod guards;
pub mod history;
pub mod inventory;
pub mod journal;
pub mod planner;
pub mod recovery;
pub mod report;
