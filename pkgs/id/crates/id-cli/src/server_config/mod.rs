//! Server config (Phase 2, P2.9): who may create groups, what the server provisions at startup, and
//! each object's primary alias.
//!
//! The config is a TOML file. Every table is optional. An empty file is valid: anyone may create a
//! group, and nothing is provisioned.
//!
//! ```toml
//! [create]                       # absent: anyone may create a group
//! users = ["ann"]                # these users may create
//! groups = ["staff"]             # members of these groups may create
//! min_role = "write"             # the least role a member of a listed group may have
//!
//! [[users]]
//! key = "ann"                    # a local name, unique within the config
//! id = "<64 hex digits>"         # the user's Ed25519 public key
//! alias = "Ann"                  # optional primary alias
//!
//! [[groups]]
//! key = "staff"
//! name = "Staff"
//! creator = "ann"                # a user, who becomes the group's Admin
//! alias = "staff"                # optional primary alias
//!
//! [[groups.members]]
//! user = "bo"
//! role = "write"                 # pull, read, write, manage, or admin
//!
//! [policy]                       # absent: the code defaults apply
//! freshness_window_seconds = 300 # the server-level freshness window (N23)
//! pull_policy = "open"           # who may pull a world's events: "open" or "members" (P6.5)
//!                                # (the operator block list is not config: it lives in the
//!                                #  event store's `blocks` table, #2245, and gates read it
//!                                #  from there via `id_events::event_store::BlockList`)
//!
//! [budgets]                        # absent: the #2247/#2262 code defaults apply
//! app_inbound_bytes_per_second = 33554432    # 32 MiB/s app-wide inbound
//! app_inbound_bytes_per_hour = 21474836480   # 20 GiB/h app-wide inbound
//! app_outbound_bytes_per_second = 67108864   # 64 MiB/s app-wide outbound
//! app_outbound_bytes_per_hour = 42949672960  # 40 GiB/h app-wide outbound
//! per_peer_bytes_per_hour = 104857600        # 100 MiB/h per peer
//! per_peer_burst_bytes_per_minute = 8388608  # 8 MiB/min per-peer burst window
//! per_world_bytes_per_hour = 104857600       # 100 MiB/h across peers in one world
//! per_world_burst_bytes_per_minute = 8388608 # 8 MiB/min across peers in one world
//! per_ip_bytes_per_hour = 262144000          # 250 MiB/h per directly observed IP
//!
//! [[budgets.counterparty]]         # an override row for one specific peer;
//! peer = "ann"                     # a declared user key, or a 64-hex public key
//! bytes_per_window = 1048576       # 1 MiB per window for this peer only
//! window_seconds = 86400           # the override window (here: a day)
//! messages_per_window = 1000       # optional message cap inside the window
//!
//! [residency]                      # optional; see `boundaries` for this table
//! [[boundaries]]                   # optional; see `boundaries` for these entries (#8851)
//! ```
//!
//! [`ServerConfig::parse`] checks the whole file and translates every key to its ID, so a bad file
//! fails at startup. [`Provisioned::apply`] creates what the config names through the same paths a
//! user action takes, and a second run creates nothing.

mod boundaries;
mod parse;
pub mod provision;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Duration;

use p2panda_core::Hash;

use id_directory::seitan::Freshness;
use id_events::groups::{Key, Projection, Role};
use id_events::pull_policy::PullPolicy;

/// Re-exported so `crate::server_config::Object` keeps working: the type now lives in
/// [`crate::aliases`] so alias display builds without the `world` feature.
pub use crate::aliases::Object;
pub use boundaries::{Boundaries, BoundaryInputs, ScopesInPlay};
pub use parse::ConfigError;
pub use provision::{ProvisionError, Provisioned, Report};

/// The server config, checked, with every key translated to its ID.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerConfig {
    users: Vec<UserSpec>,
    groups: Vec<GroupSpec>,
    create: CreateRule,
    policy: PolicySpec,
    /// The #2247 rolling-window abuse budgets. Defaults apply when
    /// the file has no `[budgets]` table.
    budgets: id_core::abuse::BudgetPolicy,
    /// Storage retention settings. Missing `[storage]` keeps blob GC disabled.
    storage: StoragePolicy,
    /// The `[[boundaries]]` declarations in force and the `[residency]` policy (#8851).
    boundaries: Boundaries,
    /// Every local key, for users and groups alike. Keys are unique within the config.
    names: BTreeMap<String, Object>,
    /// The primary alias of each object that has one.
    aliases: BTreeMap<Object, String>,
}

/// A user the config creates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserSpec {
    /// The local key.
    pub key: String,
    /// The user's public key.
    pub id: Key,
}

/// A group the config creates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupSpec {
    /// The local key.
    pub key: String,
    /// The official name the group starts with. An Admin may change it later.
    pub name: String,
    /// The group's ID, which is the ID of its create event.
    pub id: Hash,
    /// The user who creates the group and is its Admin.
    pub creator: Key,
    /// The other members, in the order the config lists them, with their roles.
    pub members: Vec<(Key, Role)>,
}

/// The server's serving policy: the operator-set knobs of the freshness window (N23) and the
/// pull policy (P6.5). Both have code defaults, so a config that sets neither behaves exactly
/// as before: a five-minute window and open pull.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PolicySpec {
    /// The server-level freshness window. `None` keeps [`id_directory::seitan::DEFAULT_WINDOW`].
    pub freshness_window: Option<Duration>,
    /// Who may pull a world's events from this server.
    pub pull_policy: PullPolicy,
}

/// Optional disk cap for untagged fetched blobs kept for re-serving.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StoragePolicy {
    /// Maximum bytes retained in the fetched-blob LRU. `None` disables GC.
    pub fetched_blob_cache_bytes: Option<u64>,
}

/// Who may create a group. Anyone may by default. A config may list who may.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CreateRule {
    /// Anyone may create a group.
    Anyone,
    /// Only the listed users, and members of the listed groups at or above `floor`.
    Listed {
        /// Users who may create.
        users: BTreeSet<Key>,
        /// Groups whose members may create.
        groups: BTreeSet<Hash>,
        /// The least role a member of a listed group may have. Unset in the file means any member.
        floor: Role,
    },
}

impl CreateRule {
    /// Whether `creator` may create a group, given the groups as they stand now. An inactive group
    /// grants nothing.
    #[must_use]
    pub fn allows(&self, creator: &Key, groups: &Projection) -> bool {
        match self {
            Self::Anyone => true,
            Self::Listed {
                users,
                groups: listed,
                floor,
            } => {
                users.contains(creator)
                    || listed.iter().any(|id| {
                        groups.group(id).is_some_and(|view| {
                            view.is_active()
                                && view.members.get(creator).is_some_and(|role| role >= floor)
                        })
                    })
            }
        }
    }
}

impl ServerConfig {
    /// Parses and checks a config. Every refusal names the key it is about.
    ///
    /// # Errors
    ///
    /// Fails on invalid TOML or an unknown field, a key declared twice, a reference to an unknown
    /// key, a malformed user ID, an unknown role, an empty name, alias, or `[create]`, and a group
    /// that lists its creator or a member twice.
    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        parse::parse(text)
    }

    /// Reads and parses the config at `path`.
    ///
    /// # Errors
    ///
    /// Fails if the file cannot be read, or on any error from [`ServerConfig::parse`].
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let text = std::fs::read_to_string(path)
            .map_err(|error| ConfigError::Read(format!("{}: {error}", path.display())))?;
        Self::parse(&text)
    }

    /// The users the config creates, in file order.
    #[must_use]
    pub fn users(&self) -> &[UserSpec] {
        &self.users
    }

    /// The groups the config creates, in file order. A group may only admit a creator from groups
    /// listed before it.
    #[must_use]
    pub fn groups(&self) -> &[GroupSpec] {
        &self.groups
    }

    /// Who may create a group.
    #[must_use]
    pub const fn create_rule(&self) -> &CreateRule {
        &self.create
    }

    /// The server's serving policy, as the `[policy]` table set it (or the code defaults).
    #[must_use]
    pub const fn policy(&self) -> PolicySpec {
        self.policy
    }

    /// The freshness settings this server applies: the configured window at the server
    /// level, with the world and inviter levels unset, so a more specific setting made
    /// elsewhere still wins and the code default still applies when nothing is set.
    #[must_use]
    pub fn freshness(&self) -> Freshness {
        Freshness {
            server: self.policy.freshness_window,
            world: None,
            inviter: None,
        }
    }

    /// Who may pull a world's events from this server, as configured.
    #[must_use]
    pub const fn pull_policy(&self) -> PullPolicy {
        self.policy.pull_policy
    }

    /// The #2247 rolling-window abuse budgets this server applies:
    /// the `[budgets]` table's values, with the code defaults for
    /// anything it does not set. Per-counterparty override rows are
    /// already resolved to endpoint IDs.
    #[must_use]
    pub const fn budgets(&self) -> &id_core::abuse::BudgetPolicy {
        &self.budgets
    }

    /// Storage retention settings as configured (or unset).
    #[must_use]
    pub const fn storage(&self) -> StoragePolicy {
        self.storage
    }

    /// The boundary declarations in force and the residency policy (#8851). A config with
    /// neither table declares no boundary, so every surface check is the no-op allow.
    #[must_use]
    pub const fn boundaries(&self) -> &Boundaries {
        &self.boundaries
    }

    /// The public key a user key names.
    #[must_use]
    pub fn user_id(&self, key: &str) -> Option<Key> {
        match self.names.get(key)? {
            Object::User(id) => Some(*id),
            Object::Group(_) => None,
        }
    }

    /// The ID a group key names.
    #[must_use]
    pub fn group_id(&self, key: &str) -> Option<Hash> {
        match self.names.get(key)? {
            Object::Group(id) => Some(*id),
            Object::User(_) => None,
        }
    }

    /// The primary alias the config sets for an object, if any. The alias display is P5.7.
    #[must_use]
    pub fn primary_alias(&self, object: &Object) -> Option<&str> {
        self.aliases.get(object).map(String::as_str)
    }
}
