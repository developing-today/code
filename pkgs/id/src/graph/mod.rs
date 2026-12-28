//! Portable local graph host for the main ID binary and native apps.
//!
//! A store represents one caller-authorized scope. A graph plan can add
//! descriptors within it, but cannot select a store, read a file or fetch
//! bytes. Only the host supplies paths to the separate transfer methods.

mod cli;
pub mod document;
pub mod federation;
mod fork;
mod names;
pub mod pack;
mod path;
mod peer;
mod roster;
mod storage;
mod transport;

pub use cli::{dispatch, run, run_eval};
pub use id_core::portable_graph::path::PathQuery;
pub use id_core::portable_graph::{self, Objects, plan, query, syntax};
pub use storage::GraphStore;
