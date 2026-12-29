//! A host's public world directory for the Android shell (#32081): the
//! native shell's world list (#15022) on the phone.
//!
//! The `directory` query (#812) is public host metadata: each world's
//! name, whether it is open, and how many are present, plus the host's
//! default world. It needs no capability and never opens a world, so the
//! app can offer the names before the user joins one; joining still
//! takes the capability.
//!
//! - [`read_host_directory`] dials the host on its own stream and reads
//!   the reply, bounded by a deadline.
//! - [`host_directory`] shapes the reply for the app: at most
//!   [`MAX_LISTED_WORLDS`] worlds, in the host's order, dropping any name
//!   that is not one short line of text.

use std::time::Duration;

use anyhow::{Context, Result};
use id_worlds::world_net::WorldClient;
use iroh::{Endpoint, EndpointAddr};
use serde::Serialize;

/// Most worlds the app lists.
pub const MAX_LISTED_WORLDS: usize = 200;

/// Longest world name the app lists, in characters.
const MAX_NAME_CHARS: usize = 64;

/// How long the app waits for a host's directory.
const DIRECTORY_TIMEOUT: Duration = Duration::from_secs(20);

/// One world in a host's directory, as the app lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ListedWorld {
    /// The world's name, as the join names it.
    pub name: String,
    /// Whether the world is loaded on the host now.
    pub open: bool,
    /// How many sessions are in the world.
    pub presence: u64,
    /// Whether this is the host's default world.
    pub default: bool,
}

/// A host's directory as the app lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HostDirectory {
    /// The world a join that names none reaches.
    pub default: String,
    /// The listed worlds, in the host's order.
    pub worlds: Vec<ListedWorld>,
    /// Whether the host listed worlds the app leaves out: past
    /// [`MAX_LISTED_WORLDS`], or with a name that is not one line.
    pub more: bool,
}

/// Shape the host's `worlds` reply for the app.
#[must_use]
pub fn host_directory(default: String, entries: Vec<(String, bool, usize)>) -> HostDirectory {
    let total = entries.len();
    let worlds: Vec<ListedWorld> = entries
        .into_iter()
        .filter(|(name, _, _)| {
            !name.trim().is_empty()
                && name.chars().count() <= MAX_NAME_CHARS
                && !name.chars().any(char::is_control)
        })
        .take(MAX_LISTED_WORLDS)
        .map(|(name, open, presence)| ListedWorld {
            default: name == default,
            name,
            open,
            presence: u64::try_from(presence).unwrap_or(u64::MAX),
        })
        .collect();
    HostDirectory {
        more: worlds.len() < total,
        default,
        worlds,
    }
}

/// Read the public world directory of the host at `addr`.
///
/// # Errors
///
/// When the host cannot be reached before the deadline, refuses the
/// query, or sends a malformed listing.
pub async fn read_host_directory(endpoint: &Endpoint, addr: EndpointAddr) -> Result<HostDirectory> {
    let read = async {
        let mut client = WorldClient::connect(endpoint, addr)
            .await
            .context("connect to world host")?;
        let (default, entries) = client.directory().await?;
        Ok::<_, anyhow::Error>(host_directory(default, entries))
    };
    tokio::time::timeout(DIRECTORY_TIMEOUT, read)
        .await
        .context("timed out waiting for the host's world directory")?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_directory_marks_the_default_and_keeps_the_hosts_order() {
        let directory = host_directory(
            "lobby".to_owned(),
            vec![
                ("annex".to_owned(), false, 0),
                ("lobby".to_owned(), true, 3),
            ],
        );
        assert_eq!(directory.default, "lobby");
        assert!(!directory.more);
        assert_eq!(
            directory.worlds,
            vec![
                ListedWorld {
                    name: "annex".to_owned(),
                    open: false,
                    presence: 0,
                    default: false
                },
                ListedWorld {
                    name: "lobby".to_owned(),
                    open: true,
                    presence: 3,
                    default: true
                },
            ]
        );
    }

    #[test]
    fn names_that_are_not_one_line_are_dropped_and_the_list_is_capped() {
        let mut entries: Vec<(String, bool, usize)> = (0..MAX_LISTED_WORLDS + 5)
            .map(|index| (format!("w{index}"), false, 0))
            .collect();
        entries.insert(0, ("bad\nname".to_owned(), true, 1));
        entries.insert(1, ("x".repeat(MAX_NAME_CHARS + 1), true, 1));
        let directory = host_directory("w0".to_owned(), entries);
        assert_eq!(directory.worlds.len(), MAX_LISTED_WORLDS);
        assert_eq!(directory.worlds[0].name, "w0");
        assert!(directory.worlds[0].default);
        assert!(directory.more);
    }
}
