//! The link plane of the config document: `links`.
//!
//! Fifth part of slice 9111-03 in the #9111 record: §3.3 (link kinds and
//! their per-kind defaults), with the object merge rule of §6.3 (an absent
//! key or an explicit `null` takes the built-in default), §6.4 (unknown
//! keys fail closed, the `control` link included) and §6.5 step 4 (each
//! adapter named in `links` is advertised by this build).
//!
//! A link kind is a transport capability whose wire contract is fixed by
//! its protocol; config only chooses the per-kind defaults. Who may use a
//! link is not here: that is the peer's class and operations
//! (`peers[]`), which no link setting can widen.
//!
//! - `sync` carries signed events and objects. Keys: `enabled`,
//!   `adapter`, `sync_scope`, `retention_class`.
//! - `query` carries read-only queries and signed answers. Keys:
//!   `enabled`, `timeout_ms` (a direct query's timeout; fan-out timing
//!   stays in `fanout`).
//! - `send_only` is outbound-only delivery. Keys: `enabled`, `adapter`,
//!   `retention_class`.
//! - `control` carries emergency peer disable and key revocation. It is
//!   always on and has no keys (record §5.3): `{}` is accepted and any key
//!   in it rejects the document.
//!
//! Defaults (record §3.1: "sync and query disabled"; §4: `single-node`
//! has "`links` all off"): every configurable kind is off, on the `iroh`
//! adapter, with the `default` retention class; `sync_scope` unset means
//! the resolved `behavior.sync_scope` applies; the query timeout is the
//! fan-out per-peer timeout. This build advertises only `iroh`.

use serde::{Deserialize, Serialize};

use crate::{ConfigError, PER_PEER_TIMEOUT_MS_LIMIT, SyncScope};

/// The link adapters this build advertises (record §6.5 step 4).
pub const ADVERTISED_LINK_ADAPTERS: &[&str] = &["iroh"];

/// The default link adapter.
pub const DEFAULT_LINK_ADAPTER: &str = "iroh";

/// The default retention class on a link.
pub const DEFAULT_LINK_RETENTION_CLASS: &str = "default";

/// `links.sync` as written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SyncLink {
    /// Whether sync links are on. Default false.
    #[serde(default)]
    pub enabled: Option<bool>,
    /// The adapter. Default `iroh`.
    #[serde(default)]
    pub adapter: Option<String>,
    /// How much a sync link carries. Default: `behavior.sync_scope`.
    #[serde(default)]
    pub sync_scope: Option<SyncScope>,
    /// The retention class. Default `default`.
    #[serde(default)]
    pub retention_class: Option<String>,
}

/// `links.query` as written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueryLink {
    /// Whether query links are on. Default false.
    #[serde(default)]
    pub enabled: Option<bool>,
    /// A direct query's timeout in milliseconds, within
    /// `1 ..= PER_PEER_TIMEOUT_MS_LIMIT`. Default: the resolved
    /// `fanout.per_peer_timeout_ms`.
    #[serde(default)]
    pub timeout_ms: Option<u64>,
}

/// `links.send_only` as written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SendOnlyLink {
    /// Whether send-only links are on. Default false.
    #[serde(default)]
    pub enabled: Option<bool>,
    /// The adapter. Default `iroh`.
    #[serde(default)]
    pub adapter: Option<String>,
    /// The retention class. Default `default`.
    #[serde(default)]
    pub retention_class: Option<String>,
}

/// `links.control`: always on, no keys. Braced so that `{}` parses and
/// any key inside it rejects the document (record §6.4).
#[allow(clippy::empty_structs_with_brackets)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControlLink {}

/// The `links` section as written (record §3.3).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Links {
    /// Sync link defaults.
    #[serde(default)]
    pub sync: Option<SyncLink>,
    /// Query link defaults.
    #[serde(default)]
    pub query: Option<QueryLink>,
    /// Send-only link defaults.
    #[serde(default)]
    pub send_only: Option<SendOnlyLink>,
    /// The control link. Accepted only as `{}` or `null`.
    #[serde(default)]
    pub control: Option<ControlLink>,
}

/// Effective `links.sync`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedSyncLink {
    /// Whether sync links are on.
    pub enabled: bool,
    /// The adapter.
    pub adapter: String,
    /// The sync scope, or `None` when `behavior.sync_scope` applies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync_scope: Option<SyncScope>,
    /// The retention class.
    pub retention_class: String,
}

/// Effective `links.query`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedQueryLink {
    /// Whether query links are on.
    pub enabled: bool,
    /// A direct query's timeout in milliseconds, or `None` when the
    /// fan-out per-peer timeout applies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
}

impl ResolvedQueryLink {
    /// Returns the configured direct query timeout, falling back to
    /// `fanout_per_peer_timeout_ms` when unset.
    #[must_use]
    pub const fn effective_timeout_ms(&self, fanout_per_peer_timeout_ms: u64) -> u64 {
        match self.timeout_ms {
            Some(ms) => ms,
            None => fanout_per_peer_timeout_ms,
        }
    }
}

/// Effective `links.send_only`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedSendOnlyLink {
    /// Whether send-only links are on.
    pub enabled: bool,
    /// The adapter.
    pub adapter: String,
    /// The retention class.
    pub retention_class: String,
}

/// The effective link plane. The control link is always on and is not
/// listed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedLinks {
    /// Sync link defaults.
    pub sync: ResolvedSyncLink,
    /// Query link defaults.
    pub query: ResolvedQueryLink,
    /// Send-only link defaults.
    pub send_only: ResolvedSendOnlyLink,
}

impl Default for ResolvedLinks {
    fn default() -> Self {
        Links::default().resolved()
    }
}

impl ResolvedLinks {
    /// Whether this is the built-in default, which the canonical encoding
    /// omits so a document without `links` keeps its digest.
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Returns the number of configurable link kinds (`sync`, `query`,
    /// `send_only`) currently enabled.
    #[must_use]
    pub const fn enabled_count(&self) -> usize {
        (self.sync.enabled as usize)
            + (self.query.enabled as usize)
            + (self.send_only.enabled as usize)
    }

    /// Returns `true` when at least one configurable link kind is enabled.
    #[must_use]
    pub const fn any_enabled(&self) -> bool {
        self.sync.enabled || self.query.enabled || self.send_only.enabled
    }

    /// Returns the enabled configurable link kinds in canonical order
    /// (`"sync"`, `"query"`, `"send_only"`).
    #[must_use]
    pub fn enabled_kinds(&self) -> Vec<&'static str> {
        let mut kinds = Vec::with_capacity(3);
        if self.sync.enabled {
            kinds.push("sync");
        }
        if self.query.enabled {
            kinds.push("query");
        }
        if self.send_only.enabled {
            kinds.push("send_only");
        }
        kinds
    }
}

fn adapter_or_default(adapter: Option<&String>) -> String {
    adapter.map_or_else(|| DEFAULT_LINK_ADAPTER.to_owned(), Clone::clone)
}

fn retention_or_default(retention: Option<&String>) -> String {
    retention.map_or_else(|| DEFAULT_LINK_RETENTION_CLASS.to_owned(), Clone::clone)
}

impl Links {
    /// The effective defaults: every absent key takes its default.
    #[must_use]
    pub fn resolved(&self) -> ResolvedLinks {
        let sync = self.sync.clone().unwrap_or_default();
        let query = self.query.clone().unwrap_or_default();
        let send_only = self.send_only.clone().unwrap_or_default();
        ResolvedLinks {
            sync: ResolvedSyncLink {
                enabled: sync.enabled.unwrap_or(false),
                adapter: adapter_or_default(sync.adapter.as_ref()),
                sync_scope: sync.sync_scope,
                retention_class: retention_or_default(sync.retention_class.as_ref()),
            },
            query: ResolvedQueryLink {
                enabled: query.enabled.unwrap_or(false),
                timeout_ms: query.timeout_ms,
            },
            send_only: ResolvedSendOnlyLink {
                enabled: send_only.enabled.unwrap_or(false),
                adapter: adapter_or_default(send_only.adapter.as_ref()),
                retention_class: retention_or_default(send_only.retention_class.as_ref()),
            },
        }
    }

    /// Check each adapter against what this build advertises, each
    /// retention class, and the query timeout's range.
    pub(crate) fn validate(&self) -> Result<(), ConfigError> {
        let resolved = self.resolved();
        for (link, adapter, retention) in [
            (
                "sync",
                &resolved.sync.adapter,
                &resolved.sync.retention_class,
            ),
            (
                "send_only",
                &resolved.send_only.adapter,
                &resolved.send_only.retention_class,
            ),
        ] {
            if !ADVERTISED_LINK_ADAPTERS.contains(&adapter.as_str()) {
                return Err(ConfigError::UnadvertisedLinkAdapter {
                    link,
                    adapter: adapter.clone(),
                });
            }
            if retention.trim().is_empty() {
                return Err(ConfigError::EmptyLinkRetentionClass(link));
            }
        }
        if let Some(timeout) = resolved.query.timeout_ms
            && (timeout == 0 || timeout > PER_PEER_TIMEOUT_MS_LIMIT)
        {
            return Err(ConfigError::OutOfRange {
                field: "links.query.timeout_ms",
                value: timeout,
                limit: PER_PEER_TIMEOUT_MS_LIMIT,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_links_are_disabled_and_valid() {
        let links = Links::default();
        assert!(links.validate().is_ok());
        let resolved = links.resolved();
        assert!(resolved.is_default());
        assert!(!resolved.any_enabled());
        assert_eq!(resolved.enabled_count(), 0);
        assert!(resolved.enabled_kinds().is_empty());
        assert_eq!(resolved.query.effective_timeout_ms(2_500), 2_500);
    }

    #[test]
    fn enabled_links_observability_and_query_timeout_override() {
        let links = Links {
            sync: Some(SyncLink {
                enabled: Some(true),
                ..SyncLink::default()
            }),
            query: Some(QueryLink {
                enabled: Some(true),
                timeout_ms: Some(750),
            }),
            send_only: Some(SendOnlyLink {
                enabled: Some(false),
                ..SendOnlyLink::default()
            }),
            control: Some(ControlLink {}),
        };
        assert!(links.validate().is_ok());
        let resolved = links.resolved();
        assert!(!resolved.is_default());
        assert!(resolved.any_enabled());
        assert_eq!(resolved.enabled_count(), 2);
        assert_eq!(resolved.enabled_kinds(), vec!["sync", "query"]);
        assert_eq!(resolved.query.effective_timeout_ms(2_500), 750);
    }

    #[test]
    fn validate_rejects_unadvertised_adapter_empty_retention_and_bad_timeout() {
        let bad_adapter = Links {
            sync: Some(SyncLink {
                adapter: Some("nats".to_owned()),
                ..SyncLink::default()
            }),
            ..Links::default()
        };
        assert!(bad_adapter.validate().is_err());

        let empty_retention = Links {
            send_only: Some(SendOnlyLink {
                retention_class: Some("   ".to_owned()),
                ..SendOnlyLink::default()
            }),
            ..Links::default()
        };
        assert!(empty_retention.validate().is_err());

        let zero_timeout = Links {
            query: Some(QueryLink {
                enabled: Some(true),
                timeout_ms: Some(0),
            }),
            ..Links::default()
        };
        assert!(zero_timeout.validate().is_err());

        let huge_timeout = Links {
            query: Some(QueryLink {
                enabled: Some(true),
                timeout_ms: Some(PER_PEER_TIMEOUT_MS_LIMIT + 1),
            }),
            ..Links::default()
        };
        assert!(huge_timeout.validate().is_err());
    }
}
