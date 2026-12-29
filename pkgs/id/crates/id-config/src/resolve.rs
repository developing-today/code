//! Layered mode and scoped behavior resolution (slice 9111-02, #10193).
//!
//! The resolver keeps configuration planes distinct while applying their
//! documented precedence: deployment defaults, the selected mode bundle,
//! tenant, peer, link, storage, and finally operation-scoped behavior. Lower
//! scopes may replace behavior in either direction, but authority and
//! resource ceilings remain hard boundaries.

use std::collections::BTreeMap;

use thiserror::Error;

use crate::{Behavior, CeilingOverride, Ceilings, Mode, ResolvedBehavior, SyncScope};

/// A behavior and optional resource narrowing supplied by one named scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerOverride {
    /// Stable scope name used in provenance and diagnostics.
    pub name: String,
    /// Behavioral values supplied by this scope.
    pub behavior: Behavior,
    /// Optional narrowing of the current resource ceilings.
    pub ceilings: CeilingOverride,
}

/// The ordered inputs to [`resolve`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolutionInput {
    /// Deployment-wide behavioral defaults.
    pub deployment: Behavior,
    /// Named mode bundle applied after deployment defaults.
    pub mode: Mode,
    /// Tenant-scoped behavior, if selected.
    pub tenant: Option<LayerOverride>,
    /// Peer-scoped behavior, if selected.
    pub peer: Option<LayerOverride>,
    /// Link-scoped behavior, if selected.
    pub link: Option<LayerOverride>,
    /// Storage-scoped behavior, if selected.
    pub storage: Option<LayerOverride>,
    /// Operation-scoped behavior, if permitted.
    pub operation: Option<LayerOverride>,
    /// Hard resource ceiling from the validated configuration document.
    pub resource_ceiling: Ceilings,
    /// Sync scopes authorized by the owning tenant/authority plane.
    pub authority_sync_scopes: Vec<SyncScope>,
}

impl ResolutionInput {
    /// Number of optional scope override layers (`tenant`, `peer`, `link`,
    /// `storage`, `operation`) populated in this input.
    #[must_use]
    pub fn active_override_count(&self) -> usize {
        [
            self.tenant.is_some(),
            self.peer.is_some(),
            self.link.is_some(),
            self.storage.is_some(),
            self.operation.is_some(),
        ]
        .into_iter()
        .filter(|present| *present)
        .count()
    }
}

/// The deterministic result of layered resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedLayers {
    /// Fully resolved behavior.
    pub behavior: ResolvedBehavior,
    /// Effective resource ceilings after scope narrowings.
    pub ceilings: Ceilings,
    /// Source of each resolved behavior field.
    pub provenance: BTreeMap<String, String>,
}

impl ResolvedLayers {
    /// Returns the provenance source recorded for `field`, if present.
    #[must_use]
    pub fn source_of(&self, field: &str) -> Option<&str> {
        self.provenance.get(field).map(String::as_str)
    }

    /// Number of resolved behavior fields whose winning source came from an
    /// explicit scope override (`override:*`).
    #[must_use]
    pub fn overridden_field_count(&self) -> usize {
        self.provenance
            .values()
            .filter(|source| source.starts_with("override:"))
            .count()
    }
}

/// Why layered resolution failed.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ResolveError {
    /// A scope name was empty.
    #[error("scope name must not be empty")]
    EmptyScope,
    /// A scope attempted to widen a currently effective ceiling.
    #[error("scope {scope} widens ceiling {field} to {attempted}, above current ceiling {ceiling}")]
    CeilingWidened {
        /// Scope that attempted the widening.
        scope: String,
        /// Ceiling field.
        field: &'static str,
        /// Requested value.
        attempted: u64,
        /// Current effective ceiling.
        ceiling: u64,
    },
    /// A behavior value exceeds the effective resource ceiling.
    #[error("scope {scope} sets {field} to {value}, above ceiling {ceiling}")]
    ResourceExceeded {
        /// Scope supplying the value.
        scope: String,
        /// Behavior field.
        field: &'static str,
        /// Requested value.
        value: u64,
        /// Effective ceiling.
        ceiling: u64,
    },
    /// The final behavior is outside the owning authority plane.
    #[error("scope {scope} sets {field}={value:?} outside the authority ceiling")]
    AuthorityExceeded {
        /// Last scope that supplied the value.
        scope: String,
        /// Behavior field.
        field: &'static str,
        /// Disallowed scope.
        value: SyncScope,
    },
    /// No authority scopes were supplied.
    #[error("authority must allow at least one sync scope")]
    EmptyAuthority,
}

impl ResolveError {
    /// Stable machine-readable error code for structured diagnostics and
    /// metrics.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::EmptyScope => "empty_scope",
            Self::CeilingWidened { .. } => "ceiling_widened",
            Self::ResourceExceeded { .. } => "resource_exceeded",
            Self::AuthorityExceeded { .. } => "authority_exceeded",
            Self::EmptyAuthority => "empty_authority",
        }
    }
}

/// Resolve layered behavior in the fixed precedence order.
///
/// The mode bundle is applied after deployment defaults and before the named
/// scopes. Every scope is applied in the fixed plane order, never by caller
/// insertion order. Authority is checked on the final result because a mode
/// default may be replaced by a later authorized scope; resource ceilings are
/// checked at every layer so an over-ceiling value cannot be hidden by a later
/// narrowing override.
pub fn resolve(input: &ResolutionInput) -> Result<ResolvedLayers, ResolveError> {
    if input.authority_sync_scopes.is_empty() {
        return Err(ResolveError::EmptyAuthority);
    }

    let mut state = State {
        behavior: Mode::SingleNode.defaults(),
        ceilings: input.resource_ceiling,
        provenance: BTreeMap::new(),
    };
    apply_behavior(&mut state, &input.deployment, "deployment")?;
    apply_mode(&mut state, input.mode)?;
    // Mode bundles are inherited defaults, not authority grants. Constrain
    // their default to the narrowest authorized scope; later explicit scope
    // overrides are still checked and rejected if unauthorized.
    if !input
        .authority_sync_scopes
        .contains(&state.behavior.sync_scope)
    {
        state.behavior.sync_scope = if input.authority_sync_scopes.contains(&SyncScope::Metadata) {
            SyncScope::Metadata
        } else {
            input.authority_sync_scopes[0]
        };
        state
            .provenance
            .insert("sync_scope".to_owned(), "authority:default".to_owned());
    }
    for layer in [
        input.tenant.as_ref(),
        input.peer.as_ref(),
        input.link.as_ref(),
        input.storage.as_ref(),
        input.operation.as_ref(),
    ]
    .into_iter()
    .flatten()
    {
        apply_layer(&mut state, layer)?;
    }

    if !input
        .authority_sync_scopes
        .contains(&state.behavior.sync_scope)
    {
        let scope = state
            .provenance
            .get("sync_scope")
            .cloned()
            .unwrap_or_else(|| "unknown".to_owned());
        return Err(ResolveError::AuthorityExceeded {
            scope,
            field: "sync_scope",
            value: state.behavior.sync_scope,
        });
    }

    Ok(ResolvedLayers {
        behavior: state.behavior,
        ceilings: state.ceilings,
        provenance: state.provenance,
    })
}

struct State {
    behavior: ResolvedBehavior,
    ceilings: Ceilings,
    provenance: BTreeMap<String, String>,
}

fn apply_mode(state: &mut State, mode: Mode) -> Result<(), ResolveError> {
    let source = format!("mode:{}", mode.as_str());
    let defaults = mode.defaults();
    state.behavior = defaults;
    for field in ["max_hops", "sync_scope", "tier"] {
        state.provenance.insert(field.to_owned(), source.clone());
    }
    ensure_resource(&state.behavior, &state.ceilings, source)
}

fn apply_layer(state: &mut State, layer: &LayerOverride) -> Result<(), ResolveError> {
    if layer.name.trim().is_empty() {
        return Err(ResolveError::EmptyScope);
    }
    narrow_ceilings(&mut state.ceilings, &layer.ceilings, &layer.name)?;
    apply_behavior(state, &layer.behavior, &format!("override:{}", layer.name))
}

fn apply_behavior(
    state: &mut State,
    behavior: &Behavior,
    source: &str,
) -> Result<(), ResolveError> {
    if let Some(max_hops) = behavior.max_hops {
        state.behavior.max_hops = max_hops;
        state
            .provenance
            .insert("max_hops".to_owned(), source.to_owned());
    }
    if let Some(sync_scope) = behavior.sync_scope {
        state.behavior.sync_scope = sync_scope;
        state
            .provenance
            .insert("sync_scope".to_owned(), source.to_owned());
    }
    if let Some(tier) = behavior.tier {
        state.behavior.tier = tier;
        state
            .provenance
            .insert("tier".to_owned(), source.to_owned());
    }
    ensure_resource(&state.behavior, &state.ceilings, source.to_owned())
}

fn ensure_resource(
    behavior: &ResolvedBehavior,
    ceilings: &Ceilings,
    scope: String,
) -> Result<(), ResolveError> {
    if behavior.max_hops > ceilings.max_hops {
        return Err(ResolveError::ResourceExceeded {
            scope,
            field: "max_hops",
            value: u64::from(behavior.max_hops),
            ceiling: u64::from(ceilings.max_hops),
        });
    }
    Ok(())
}

fn narrow_ceilings(
    current: &mut Ceilings,
    requested: &CeilingOverride,
    scope: &str,
) -> Result<(), ResolveError> {
    check_narrowing(
        scope,
        "max_hops",
        requested.max_hops.map(u64::from),
        u64::from(current.max_hops),
    )?;
    check_narrowing(scope, "max_bytes", requested.max_bytes, current.max_bytes)?;
    check_narrowing(
        scope,
        "max_time_ms",
        requested.max_time_ms,
        current.max_time_ms,
    )?;
    check_narrowing(
        scope,
        "max_fan_out",
        requested.max_fan_out.map(u64::from),
        u64::from(current.max_fan_out),
    )?;
    *current = current.narrowed_by(requested);
    Ok(())
}

fn check_narrowing(
    scope: &str,
    field: &'static str,
    requested: Option<u64>,
    ceiling: u64,
) -> Result<(), ResolveError> {
    if let Some(attempted) = requested {
        if attempted > ceiling {
            return Err(ResolveError::CeilingWidened {
                scope: scope.to_owned(),
                field,
                attempted,
                ceiling,
            });
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn sample_ceilings() -> Ceilings {
        Ceilings {
            max_hops: 4,
            max_bytes: 1_048_576,
            max_time_ms: 5_000,
            max_fan_out: 16,
        }
    }

    fn empty_behavior() -> Behavior {
        Behavior {
            max_hops: None,
            sync_scope: None,
            tier: None,
        }
    }

    #[test]
    fn resolve_error_codes_are_stable_and_distinct() {
        let errors = [
            (ResolveError::EmptyScope, "empty_scope"),
            (
                ResolveError::CeilingWidened {
                    scope: "tenant".to_owned(),
                    field: "max_hops",
                    attempted: 8,
                    ceiling: 4,
                },
                "ceiling_widened",
            ),
            (
                ResolveError::ResourceExceeded {
                    scope: "override:op".to_owned(),
                    field: "max_hops",
                    value: 6,
                    ceiling: 4,
                },
                "resource_exceeded",
            ),
            (
                ResolveError::AuthorityExceeded {
                    scope: "override:op".to_owned(),
                    field: "sync_scope",
                    value: SyncScope::Metadata,
                },
                "authority_exceeded",
            ),
            (ResolveError::EmptyAuthority, "empty_authority"),
        ];
        for (err, expected) in errors {
            assert_eq!(err.code(), expected);
        }
    }

    #[test]
    fn resolution_input_counts_populated_override_layers() {
        let mut input = ResolutionInput {
            deployment: empty_behavior(),
            mode: Mode::SingleNode,
            tenant: None,
            peer: None,
            link: None,
            storage: None,
            operation: None,
            resource_ceiling: sample_ceilings(),
            authority_sync_scopes: vec![SyncScope::Metadata],
        };
        assert_eq!(input.active_override_count(), 0);

        let override_layer = LayerOverride {
            name: "tenant-a".to_owned(),
            behavior: Behavior {
                max_hops: Some(2),
                sync_scope: None,
                tier: None,
            },
            ceilings: CeilingOverride::default(),
        };
        input.tenant = Some(override_layer.clone());
        input.operation = Some(LayerOverride {
            name: "op-fast".to_owned(),
            behavior: empty_behavior(),
            ceilings: CeilingOverride::default(),
        });
        assert_eq!(input.active_override_count(), 2);

        let resolved = resolve(&input).unwrap();
        assert_eq!(resolved.source_of("max_hops"), Some("override:tenant-a"));
        assert_eq!(resolved.source_of("missing_field"), None);
        assert_eq!(resolved.overridden_field_count(), 1);
    }
}
