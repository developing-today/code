//! `id registry`: browse, search and show one world over registry lists.
//!
//! Local copies of registry lists (#18468; v2 public registry design
//! §9). The rows and attribution are the shared registry view's, the
//! same the endpoint serves.

use std::path::PathBuf;

use clap::{Args, Subcommand};
use id_sync::announcement::Occupancy;

/// Arguments for `id registry`.
#[derive(Args, Debug)]
pub struct RegistryArgs {
    /// A signed registry list file, or a directory of them. Repeat for
    /// several; the order given is the attribution order on every row.
    #[arg(long = "list", value_name = "PATH", required = true)]
    pub lists: Vec<PathBuf>,
    /// Serve only lists signed by this registry key (hex). Repeat for
    /// several; leave out to serve every list that verifies against its
    /// own key.
    #[arg(long = "registry-key", value_name = "HEX")]
    pub registry_keys: Vec<String>,
    /// Print the registry view as JSON instead of lines.
    #[arg(long, global = true)]
    pub json: bool,
    /// What to show.
    #[command(subcommand)]
    pub command: RegistryCommand,
}

/// Subcommands for `id registry`.
#[derive(Subcommand, Debug)]
pub enum RegistryCommand {
    /// Every live, listed world, by name then `world_id`.
    Browse {
        /// `has_room`, `near_full` or `full`.
        #[arg(long, value_parser = parse_occupancy)]
        occupancy: Option<Occupancy>,
    },
    /// Worlds whose name or description contains the text.
    Search {
        /// Case-insensitive text matched against name and description.
        #[arg(default_value = "")]
        q: String,
        /// An exact tag. Tags are unsigned hints: a match says what a
        /// registry holds, never what the world is.
        #[arg(long)]
        tag: Option<String>,
        /// `has_room`, `near_full` or `full`.
        #[arg(long, value_parser = parse_occupancy)]
        occupancy: Option<Occupancy>,
    },
    /// One world, by its `world_id` or a unique prefix of it, with every
    /// list's standing and policy.
    Detail {
        /// The `world_id` in hex, or a unique prefix.
        world: String,
    },
}

/// Parses `has_room`, `near_full` or `full`.
///
/// # Errors
///
/// Any other text.
pub fn parse_occupancy(text: &str) -> Result<Occupancy, String> {
    match text.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "has_room" => Ok(Occupancy::HasRoom),
        "near_full" => Ok(Occupancy::NearFull),
        "full" => Ok(Occupancy::Full),
        other => Err(format!(
            "{other:?} is not an occupancy: use has_room, near_full or full"
        )),
    }
}
