//! Portable local graph host for the main ID binary and native apps.
//!
//! A store represents one caller-authorized scope. A graph plan can add
//! descriptors within it, but cannot select a store, read a file or fetch
//! bytes. Only the host supplies paths to the separate transfer methods.

mod cli;
pub mod pack;
mod storage;

pub use cli::{run, run_eval};
pub use id_core::portable_graph::{self, Objects, plan, query, syntax};
pub use storage::GraphStore;
