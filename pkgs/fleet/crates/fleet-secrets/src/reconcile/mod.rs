//! Reconciliation library scaffolding (REC-01), owned by REC step 1
//! (#18363). Inert: no CLI registration, no production mutation path,
//! no live provider. Later steps fill only their owned placeholder
//! module and its test; contract revisions are a separate
//! prerequisite change, never parallel edits to
//! [`contract`]/[`crate::model`]/[`crate::provider`].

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
