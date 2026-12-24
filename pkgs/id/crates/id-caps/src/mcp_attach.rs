//! Attach registry for ID's general MCP server (#10405 slice S3, design
//! `doc/2026-11-26T07-55-28Z_design_fleet_mcp_middle_road_10405`, D3).
//!
//! ID's general MCP server exposes the MCP surfaces of worlds named by ID
//! or URI. This module is its attach core, kept pure so the serving layer
//! can be added on top without changing the rules:
//!
//! - **Input.** A list of targets (hashes or namespace paths). Each is
//!   resolved through a [`McpPublicationResolver`]; only targets that
//!   really publish an MCP are staged. A target that publishes none is
//!   reported as `not-mcp` and skipped, never an error for the whole list.
//! - **Staging.** Attach and detach follow the `library_attach` pattern:
//!   checks run at request time, the change lands at the next tick
//!   boundary ([`McpAttachRegistry::begin_tick`]), refusals name the
//!   failed check, and a call that started under an earlier
//!   [`McpTickSnapshot`] keeps that snapshot.
//! - **Origin and removability.** Every entry records its origin
//!   (`config`, `flag`, `admin-runtime`, `fleet-boot`). By default a
//!   `config` entry is not removable at runtime and the others are; both
//!   defaults are configurable per origin ([`RemovabilityPolicy`]).
//! - **Dynamic lists.** A tick whose applied set differs from the previous
//!   one reports `list_changed`, so the server sends exactly one
//!   `notifications/tools/list_changed` per real change (D2).
//!
//! The agent-in-worlds bridge ([`crate::mcp_bridge`]) is a different
//! surface: it keeps its fixed v1 tool list pinned at session start and
//! does not use this registry.

use std::collections::BTreeMap;
use std::fmt;

/// Where an attached entry came from (D3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AttachOrigin {
    /// The server's configuration file.
    Config,
    /// A start-time command-line flag.
    Flag,
    /// An administrator's runtime attach.
    AdminRuntime,
    /// Fleet's boot orchestration (D4).
    FleetBoot,
}

impl AttachOrigin {
    /// The origin's wire name, as listings and refusals print it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Config => "config",
            Self::Flag => "flag",
            Self::AdminRuntime => "admin-runtime",
            Self::FleetBoot => "fleet-boot",
        }
    }
}

impl fmt::Display for AttachOrigin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Which origins' entries may be detached at runtime. The default
/// refuses `config` and allows every other origin (D3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemovabilityPolicy {
    config: bool,
    flag: bool,
    admin_runtime: bool,
    fleet_boot: bool,
}

impl Default for RemovabilityPolicy {
    fn default() -> Self {
        Self {
            config: false,
            flag: true,
            admin_runtime: true,
            fleet_boot: true,
        }
    }
}

impl RemovabilityPolicy {
    /// Whether entries of `origin` may be detached at runtime.
    #[must_use]
    pub const fn removable(&self, origin: AttachOrigin) -> bool {
        match origin {
            AttachOrigin::Config => self.config,
            AttachOrigin::Flag => self.flag,
            AttachOrigin::AdminRuntime => self.admin_runtime,
            AttachOrigin::FleetBoot => self.fleet_boot,
        }
    }

    /// The same policy with `origin`'s removability set to `removable`.
    #[must_use]
    pub const fn with(mut self, origin: AttachOrigin, removable: bool) -> Self {
        match origin {
            AttachOrigin::Config => self.config = removable,
            AttachOrigin::Flag => self.flag = removable,
            AttachOrigin::AdminRuntime => self.admin_runtime = removable,
            AttachOrigin::FleetBoot => self.fleet_boot = removable,
        }
        self
    }
}

/// What resolving one target found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum McpResolution {
    /// The target publishes an MCP. `endpoint` is the resolver's handle
    /// for reaching it; the registry stores it and does not interpret it.
    Mcp {
        /// The resolver's handle for the published MCP.
        endpoint: String,
    },
    /// The target exists and publishes no MCP.
    NotMcp,
    /// The target could not be resolved.
    Unresolved {
        /// Why, as the resolver states it.
        reason: String,
    },
}

/// Resolves an ID or URI to the MCP it publishes, if any. The serving
/// layer supplies the real one (graph lookup); tests supply a fake.
pub trait McpPublicationResolver {
    /// Resolve one target.
    fn resolve(&self, target: &str) -> McpResolution;
}

/// One attached entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpAttachment {
    /// The target as given (hash or namespace path), trimmed.
    pub target: String,
    /// The resolver's handle for the published MCP.
    pub endpoint: String,
    /// Where the entry came from.
    pub origin: AttachOrigin,
}

/// The outcome of one attach request over a list of targets. Every
/// target lands in exactly one list, in input order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AttachReport {
    /// Targets staged for attach at the next tick boundary.
    pub staged: Vec<String>,
    /// Targets already attached (or already staged); left unchanged.
    pub already_attached: Vec<String>,
    /// Targets that publish no MCP, reported as `not-mcp` and skipped.
    pub not_mcp: Vec<String>,
    /// Targets that could not be resolved, with the resolver's reason.
    pub unresolved: Vec<(String, String)>,
    /// Targets refused before resolution (empty after trimming).
    pub invalid: Vec<String>,
}

/// Why a detach was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum McpDetachRefusal {
    /// Nothing is attached (or staged) under that target.
    NotAttached,
    /// The entry's origin is not removable at runtime under the policy.
    NotRemovable {
        /// The entry's origin.
        origin: AttachOrigin,
    },
}

impl fmt::Display for McpDetachRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAttached => write!(f, "no MCP is attached under that target"),
            Self::NotRemovable { origin } => write!(
                f,
                "the entry came from {origin} and {origin} entries are not removable at runtime"
            ),
        }
    }
}

impl std::error::Error for McpDetachRefusal {}

/// The attached set one tick serves. A call that started under a
/// snapshot keeps it, whatever is staged or applied later.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpTickSnapshot {
    /// The tick this snapshot belongs to.
    pub tick: u64,
    /// The attached entries, keyed by target.
    pub entries: BTreeMap<String, McpAttachment>,
    /// Whether the applied set differs from the previous tick's. The
    /// server sends one `list_changed` per snapshot with this set.
    pub list_changed: bool,
}

impl McpTickSnapshot {
    /// The entry attached under `target` in this tick, if any.
    #[must_use]
    pub fn get(&self, target: &str) -> Option<&McpAttachment> {
        self.entries.get(target)
    }
}

#[derive(Clone, Debug)]
enum Staged {
    Attach(McpAttachment),
    Detach,
}

/// The attach registry of one general MCP server.
#[derive(Debug)]
pub struct McpAttachRegistry {
    policy: RemovabilityPolicy,
    applied: BTreeMap<String, McpAttachment>,
    staged: BTreeMap<String, Staged>,
    tick: u64,
}

impl McpAttachRegistry {
    /// An empty registry under `policy`.
    #[must_use]
    pub fn new(policy: RemovabilityPolicy) -> Self {
        Self {
            policy,
            applied: BTreeMap::new(),
            staged: BTreeMap::new(),
            tick: 0,
        }
    }

    /// The entry under `target` as it will be after the next tick,
    /// counting staged changes.
    fn effective(&self, target: &str) -> Option<&McpAttachment> {
        match self.staged.get(target) {
            Some(Staged::Attach(entry)) => Some(entry),
            Some(Staged::Detach) => None,
            None => self.applied.get(target),
        }
    }

    /// Stage an attach for each target in `targets`, resolved now through
    /// `resolver`. A target that publishes no MCP, or cannot be resolved,
    /// is reported and skipped; the rest of the list still attaches.
    pub fn attach<I, S>(
        &mut self,
        targets: I,
        origin: AttachOrigin,
        resolver: &dyn McpPublicationResolver,
    ) -> AttachReport
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut report = AttachReport::default();
        for raw in targets {
            let target = raw.as_ref().trim();
            if target.is_empty() {
                report.invalid.push(raw.as_ref().to_owned());
                continue;
            }
            if self.effective(target).is_some() {
                report.already_attached.push(target.to_owned());
                continue;
            }
            match resolver.resolve(target) {
                McpResolution::Mcp { endpoint } => {
                    let endpoint = endpoint.trim();
                    if endpoint.is_empty() {
                        report
                            .unresolved
                            .push((target.to_owned(), "empty MCP endpoint".to_owned()));
                        continue;
                    }
                    self.staged.insert(
                        target.to_owned(),
                        Staged::Attach(McpAttachment {
                            target: target.to_owned(),
                            endpoint: endpoint.to_owned(),
                            origin,
                        }),
                    );
                    report.staged.push(target.to_owned());
                }
                McpResolution::NotMcp => report.not_mcp.push(target.to_owned()),
                McpResolution::Unresolved { reason } => {
                    report.unresolved.push((target.to_owned(), reason));
                }
            }
        }
        report
    }

    /// Stage a runtime detach of `target`, to land at the next tick
    /// boundary. A staged (not yet applied) attach is withdrawn the same
    /// way.
    ///
    /// # Errors
    ///
    /// [`McpDetachRefusal::NotAttached`] when nothing is attached under
    /// `target`; [`McpDetachRefusal::NotRemovable`] naming the origin when
    /// the policy keeps that origin's entries.
    pub fn detach(&mut self, target: &str) -> Result<(), McpDetachRefusal> {
        let target = target.trim();
        let Some(entry) = self.effective(target) else {
            return Err(McpDetachRefusal::NotAttached);
        };
        if !self.policy.removable(entry.origin) {
            return Err(McpDetachRefusal::NotRemovable {
                origin: entry.origin,
            });
        }
        if self.applied.contains_key(target) {
            self.staged.insert(target.to_owned(), Staged::Detach);
        } else {
            self.staged.remove(target);
        }
        Ok(())
    }

    /// Apply every staged change and open the next tick, returning its
    /// snapshot.
    pub fn begin_tick(&mut self) -> McpTickSnapshot {
        let before = self.applied.clone();
        for (target, change) in std::mem::take(&mut self.staged) {
            match change {
                Staged::Attach(entry) => {
                    self.applied.insert(target, entry);
                }
                Staged::Detach => {
                    self.applied.remove(&target);
                }
            }
        }
        self.tick = self.tick.saturating_add(1);
        McpTickSnapshot {
            tick: self.tick,
            list_changed: self.applied != before,
            entries: self.applied.clone(),
        }
    }

    /// Whether any change is staged for the next tick.
    #[must_use]
    pub fn has_staged(&self) -> bool {
        !self.staged.is_empty()
    }

    /// Whether entries from `origin` may be detached at runtime under
    /// this registry's policy.
    #[must_use]
    pub const fn removable(&self, origin: AttachOrigin) -> bool {
        self.policy.removable(origin)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    struct Fake;

    impl McpPublicationResolver for Fake {
        fn resolve(&self, target: &str) -> McpResolution {
            if let Some(rest) = target.strip_prefix("mcp:") {
                McpResolution::Mcp {
                    endpoint: format!("endpoint-{rest}"),
                }
            } else if target.starts_with("plain:") {
                McpResolution::NotMcp
            } else {
                McpResolution::Unresolved {
                    reason: "unknown target".to_owned(),
                }
            }
        }
    }

    #[test]
    fn id_mcp_attach_skips_non_mcp_entries() {
        let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
        let report = reg.attach(
            ["mcp:a", "plain:b", "mcp:c", "nowhere", "  "],
            AttachOrigin::Flag,
            &Fake,
        );
        assert_eq!(report.staged, vec!["mcp:a", "mcp:c"]);
        assert_eq!(report.not_mcp, vec!["plain:b"]);
        assert_eq!(
            report.unresolved,
            vec![("nowhere".to_owned(), "unknown target".to_owned())]
        );
        assert_eq!(report.invalid, vec!["  "]);

        let snap = reg.begin_tick();
        assert!(snap.list_changed);
        assert_eq!(
            snap.entries.keys().cloned().collect::<Vec<_>>(),
            vec!["mcp:a", "mcp:c"]
        );
        assert_eq!(snap.get("mcp:a").unwrap().endpoint, "endpoint-a");
        assert_eq!(snap.get("mcp:a").unwrap().origin, AttachOrigin::Flag);
        assert!(snap.get("plain:b").is_none());
    }

    #[test]
    fn id_mcp_config_entry_not_removable_by_default() {
        let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
        reg.attach(["mcp:cfg"], AttachOrigin::Config, &Fake);
        reg.attach(["mcp:rt"], AttachOrigin::AdminRuntime, &Fake);
        reg.begin_tick();

        let refused = reg.detach("mcp:cfg").unwrap_err();
        assert_eq!(
            refused,
            McpDetachRefusal::NotRemovable {
                origin: AttachOrigin::Config
            }
        );
        assert!(refused.to_string().contains("config"));
        assert!(reg.detach("mcp:rt").is_ok());
        let snap = reg.begin_tick();
        assert!(snap.get("mcp:cfg").is_some());
        assert!(snap.get("mcp:rt").is_none());

        // Configurable per origin.
        let mut open =
            McpAttachRegistry::new(RemovabilityPolicy::default().with(AttachOrigin::Config, true));
        open.attach(["mcp:cfg"], AttachOrigin::Config, &Fake);
        open.begin_tick();
        assert!(open.detach("mcp:cfg").is_ok());
    }

    #[test]
    fn detach_lands_at_the_tick_boundary_and_in_flight_snapshot_is_kept() {
        let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
        reg.attach(["mcp:a"], AttachOrigin::FleetBoot, &Fake);
        let in_flight = reg.begin_tick();
        reg.detach("mcp:a").unwrap();
        assert!(reg.has_staged());
        assert!(in_flight.get("mcp:a").is_some());
        let next = reg.begin_tick();
        assert!(next.get("mcp:a").is_none());
        assert!(next.list_changed);
        assert!(in_flight.get("mcp:a").is_some());
    }

    #[test]
    fn list_changed_only_on_a_real_change() {
        let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
        reg.attach(["mcp:a"], AttachOrigin::Flag, &Fake);
        assert!(reg.begin_tick().list_changed);
        // A repeat attach changes nothing.
        let report = reg.attach(["mcp:a"], AttachOrigin::AdminRuntime, &Fake);
        assert_eq!(report.already_attached, vec!["mcp:a"]);
        assert!(!reg.begin_tick().list_changed);
        // Attach then withdraw within one tick: no change.
        reg.attach(["mcp:b"], AttachOrigin::AdminRuntime, &Fake);
        reg.detach("mcp:b").unwrap();
        assert!(!reg.has_staged());
        assert!(!reg.begin_tick().list_changed);
    }

    #[test]
    fn detach_of_unknown_target_is_refused() {
        let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
        assert_eq!(
            reg.detach("mcp:none").unwrap_err(),
            McpDetachRefusal::NotAttached
        );
    }

    #[test]
    fn empty_or_whitespace_endpoint_is_rejected_and_not_staged() {
        struct BlankEndpoint;
        impl McpPublicationResolver for BlankEndpoint {
            fn resolve(&self, _target: &str) -> McpResolution {
                McpResolution::Mcp {
                    endpoint: "   ".to_owned(),
                }
            }
        }

        let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
        let report = reg.attach(["mcp:blank"], AttachOrigin::AdminRuntime, &BlankEndpoint);
        assert!(report.staged.is_empty());
        assert_eq!(
            report.unresolved,
            vec![("mcp:blank".to_owned(), "empty MCP endpoint".to_owned())]
        );
        assert!(!reg.has_staged());
        let snap = reg.begin_tick();
        assert!(!snap.list_changed);
        assert!(snap.get("mcp:blank").is_none());
    }

    #[test]
    fn runtime_attach_cannot_overwrite_non_removable_config_entry() {
        let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
        reg.attach(["mcp:cfg"], AttachOrigin::Config, &Fake);
        reg.begin_tick();

        let report = reg.attach(["mcp:cfg"], AttachOrigin::AdminRuntime, &Fake);
        assert_eq!(report.already_attached, vec!["mcp:cfg"]);
        assert!(report.staged.is_empty());
        assert_eq!(
            reg.detach("mcp:cfg").unwrap_err(),
            McpDetachRefusal::NotRemovable {
                origin: AttachOrigin::Config
            }
        );
    }

    #[test]
    fn begin_tick_saturates_at_u64_max() {
        let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
        reg.tick = u64::MAX;
        let snap = reg.begin_tick();
        assert_eq!(snap.tick, u64::MAX);
    }
}
