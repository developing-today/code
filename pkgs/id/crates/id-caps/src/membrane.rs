//! Membrane revocation for cross-boundary capabilities (#21479,
//! IDEA-0545).
//!
//! When a capability crosses a boundary — into an embedded sub-world
//! ([`CompositionMode::Embed`]), into an integrated library
//! ([`CompositionMode::Integrate`]), or out to an external agent/MCP
//! bridge — the receiving side holds a *derived* handle, and it may
//! derive further handles from it. E-style membranes make revocation
//! match that shape: every derived handle remembers the handle it was
//! derived from, and revoking any handle invalidates, in one atomic
//! operation, that handle and every handle transitively derived from
//! it. Closing a pane, ejecting a participant, or revoking a world
//! grant then has a single obvious implementation: revoke the handle
//! that was handed across the boundary, and the whole subtree dies
//! with it.
//!
//! This module is the pure revocation model: a [`Membrane`] owns the
//! derivation graph and the revoked set. It performs no I/O and
//! holds no capabilities itself; a caller mints the root handle for a
//! grant, derives one handle per crossing, and consults
//! [`Membrane::check`] (or [`Membrane::is_live`]) before exercising a
//! handle. Revocation is monotone — a revoked handle never comes
//! back — and derivation from a revoked handle is refused, so a dead
//! subtree cannot regrow.
//!
//! Oracle: the membrane semantics stated above — revocation is
//! transitive over the derivation graph, atomic (the whole subtree
//! changes state together), and irreversible.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::composition_purity::CompositionMode;

/// Identifies one handle inside a [`Membrane`]. Handles are minted
/// only by the membrane, in order, starting at `0` for the first root.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HandleId(pub u64);

impl HandleId {
    /// Numeric identifier assigned to this handle in mint order.
    #[must_use]
    pub const fn as_u64(self) -> u64 {
        self.0
    }
}

/// The boundary a derived handle crossed when it was minted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Boundary {
    /// Into an embedded sub-world (`CompositionMode::Embed`).
    Embed,
    /// Into an integrated library (`CompositionMode::Integrate`).
    Integrate,
    /// Out to an external agent or MCP bridge.
    ExternalBridge,
}

impl Boundary {
    /// Stable machine-readable boundary name (`"embed"`, `"integrate"`, or `"external_bridge"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Embed => "embed",
            Self::Integrate => "integrate",
            Self::ExternalBridge => "external_bridge",
        }
    }

    /// Whether this boundary stays within the host process (`Embed` or `Integrate`).
    #[must_use]
    pub const fn is_in_process(self) -> bool {
        matches!(self, Self::Embed | Self::Integrate)
    }

    /// Whether this boundary crosses out to an external agent or MCP bridge.
    #[must_use]
    pub const fn is_external(self) -> bool {
        matches!(self, Self::ExternalBridge)
    }
}

impl From<CompositionMode> for Boundary {
    fn from(mode: CompositionMode) -> Self {
        match mode {
            CompositionMode::Embed => Self::Embed,
            CompositionMode::Integrate => Self::Integrate,
        }
    }
}

/// One handle in the derivation graph.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Handle {
    /// The handle this one was derived from; `None` for a root.
    parent: Option<HandleId>,
    /// The boundary the derivation crossed; `None` for a root.
    boundary: Option<Boundary>,
    /// The capability this handle carries, as a catalog-style name.
    capability: String,
}

/// Why an operation on a [`Membrane`] was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MembraneError {
    /// The named handle was never minted by this membrane.
    UnknownHandle(HandleId),
    /// The handle (or an ancestor it was derived through) has been
    /// revoked; a revoked handle cannot be exercised or derived from.
    Revoked(HandleId),
}

impl fmt::Display for MembraneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownHandle(id) => write!(f, "handle {} was never minted", id.0),
            Self::Revoked(id) => write!(f, "handle {} has been revoked", id.0),
        }
    }
}

impl MembraneError {
    /// The handle ID referenced by this error.
    #[must_use]
    pub const fn handle_id(&self) -> HandleId {
        match self {
            Self::UnknownHandle(id) | Self::Revoked(id) => *id,
        }
    }

    /// Stable machine-readable error code (`"unknown_handle"` or `"revoked"`).
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::UnknownHandle(_) => "unknown_handle",
            Self::Revoked(_) => "revoked",
        }
    }
}

impl std::error::Error for MembraneError {}

/// A membrane: the derivation graph of every handle handed across a
/// boundary from one root grant, plus the revoked set.
///
/// Invariant: a handle is live iff it was minted and no handle on the
/// path from its root to it (inclusive) has been revoked. The revoked
/// set only grows.
#[derive(Clone, Debug, Default)]
pub struct Membrane {
    handles: BTreeMap<HandleId, Handle>,
    revoked: BTreeSet<HandleId>,
    next: u64,
}

impl Membrane {
    /// An empty membrane with no handles.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn mint(
        &mut self,
        parent: Option<HandleId>,
        boundary: Option<Boundary>,
        capability: &str,
    ) -> HandleId {
        let id = HandleId(self.next);
        self.next += 1;
        self.handles.insert(
            id,
            Handle {
                parent,
                boundary,
                capability: capability.to_owned(),
            },
        );
        id
    }

    /// Mint the root handle for a grant of `capability`. A root has
    /// no parent; revoking it revokes everything derived from it.
    pub fn grant(&mut self, capability: &str) -> HandleId {
        self.mint(None, None, capability)
    }

    /// Derive a sub-handle for `capability` crossing `boundary` from
    /// `parent`. Refused when `parent` is unknown or revoked: a dead
    /// subtree cannot regrow.
    pub fn derive(
        &mut self,
        parent: HandleId,
        boundary: Boundary,
        capability: &str,
    ) -> Result<HandleId, MembraneError> {
        self.check(parent)?;
        Ok(self.mint(Some(parent), Some(boundary), capability))
    }

    /// Revoke `id` and every handle transitively derived from it, in
    /// one operation. Returns the full set invalidated by this call
    /// (empty when `id` was already revoked). Refused only when `id`
    /// was never minted.
    pub fn revoke(&mut self, id: HandleId) -> Result<BTreeSet<HandleId>, MembraneError> {
        if !self.handles.contains_key(&id) {
            return Err(MembraneError::UnknownHandle(id));
        }
        let mut invalidated = BTreeSet::new();
        let mut frontier = vec![id];
        while let Some(current) = frontier.pop() {
            if !self.revoked.insert(current) {
                continue;
            }
            invalidated.insert(current);
            for (child, handle) in &self.handles {
                if handle.parent == Some(current) {
                    frontier.push(*child);
                }
            }
        }
        Ok(invalidated)
    }

    /// Whether `id` may be exercised now: minted, and neither it nor
    /// any ancestor on its derivation path has been revoked.
    #[must_use]
    pub fn is_live(&self, id: HandleId) -> bool {
        self.check(id).is_ok()
    }

    /// The gate a caller runs before exercising a handle: `Ok(())`
    /// iff [`Membrane::is_live`], otherwise the named refusal.
    pub fn check(&self, id: HandleId) -> Result<(), MembraneError> {
        let mut current = Some(id);
        while let Some(at) = current {
            let handle = self
                .handles
                .get(&at)
                .ok_or(MembraneError::UnknownHandle(id))?;
            if self.revoked.contains(&at) {
                return Err(MembraneError::Revoked(at));
            }
            current = handle.parent;
        }
        Ok(())
    }

    /// The capability a handle carries, or `None` when the handle was
    /// never minted. Revoked handles still report their capability:
    /// liveness is [`Membrane::check`]'s question, not this one's.
    #[must_use]
    pub fn capability(&self, id: HandleId) -> Option<&str> {
        self.handles
            .get(&id)
            .map(|handle| handle.capability.as_str())
    }

    /// The boundary a handle crossed when it was derived, or `None`
    /// for a root (and for a handle never minted).
    #[must_use]
    pub fn boundary(&self, id: HandleId) -> Option<Boundary> {
        self.handles.get(&id).and_then(|handle| handle.boundary)
    }

    /// Every live handle in the membrane, in mint order.
    #[must_use]
    pub fn live_handles(&self) -> BTreeSet<HandleId> {
        self.handles
            .keys()
            .copied()
            .filter(|id| self.is_live(*id))
            .collect()
    }

    /// Total number of minted handles (live and revoked) in this membrane.
    #[must_use]
    pub fn len(&self) -> usize {
        self.handles.len()
    }

    /// Whether no handles have been minted in this membrane yet.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.handles.is_empty()
    }

    /// Number of currently live handles in this membrane.
    #[must_use]
    pub fn live_count(&self) -> usize {
        self.handles
            .keys()
            .filter(|id| self.is_live(**id))
            .count()
    }

    /// Number of revoked handles recorded in this membrane.
    #[must_use]
    pub fn revoked_count(&self) -> usize {
        self.revoked.len()
    }

    /// The parent handle `id` was derived from, or `None` for roots and unknown handles.
    #[must_use]
    pub fn parent(&self, id: HandleId) -> Option<HandleId> {
        self.handles.get(&id).and_then(|handle| handle.parent)
    }

    /// Whether `id` is a minted root handle (no parent).
    #[must_use]
    pub fn is_root(&self, id: HandleId) -> bool {
        self.handles
            .get(&id)
            .is_some_and(|handle| handle.parent.is_none())
    }

    /// Derivation depth of `id` (`0` for a root, `1` for a direct child, etc.),
    /// or `None` if `id` was never minted.
    #[must_use]
    pub fn depth(&self, id: HandleId) -> Option<usize> {
        let mut current = self.handles.get(&id)?;
        let mut hops = 0;
        while let Some(parent_id) = current.parent {
            hops += 1;
            current = self.handles.get(&parent_id)?;
        }
        Some(hops)
    }

    /// Direct children derived from `id`, in mint order.
    #[must_use]
    pub fn children(&self, id: HandleId) -> BTreeSet<HandleId> {
        self.handles
            .iter()
            .filter_map(|(child, handle)| (handle.parent == Some(id)).then_some(*child))
            .collect()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn ids(items: &[u64]) -> BTreeSet<HandleId> {
        items.iter().map(|item| HandleId(*item)).collect()
    }

    /// A grant, an embedded pane handle, a bridge handle derived
    /// from the pane, and an independent second root.
    fn world() -> (Membrane, HandleId, HandleId, HandleId, HandleId) {
        let mut membrane = Membrane::new();
        let root = membrane.grant("world.enter");
        let pane = membrane
            .derive(root, Boundary::Embed, "world.enter")
            .unwrap();
        let bridge = membrane
            .derive(pane, Boundary::ExternalBridge, "chat.say")
            .unwrap();
        let other = membrane.grant("layout.self");
        (membrane, root, pane, bridge, other)
    }

    #[test]
    fn revoking_a_middle_handle_kills_its_whole_subtree_only() {
        let (mut membrane, root, pane, bridge, other) = world();
        let invalidated = membrane.revoke(pane).unwrap();
        assert_eq!(invalidated, ids(&[pane.0, bridge.0]));
        assert!(membrane.is_live(root));
        assert!(!membrane.is_live(pane));
        assert!(!membrane.is_live(bridge));
        assert!(membrane.is_live(other));
        // Revocation recorded the whole subtree, so the bridge
        // handle itself is the first revoked handle its check meets.
        assert_eq!(membrane.check(bridge), Err(MembraneError::Revoked(bridge)));
    }

    #[test]
    fn revoking_the_root_kills_every_derived_handle() {
        let (mut membrane, root, pane, bridge, other) = world();
        let invalidated = membrane.revoke(root).unwrap();
        assert_eq!(invalidated, ids(&[root.0, pane.0, bridge.0]));
        assert_eq!(membrane.live_handles(), ids(&[other.0]));
    }

    #[test]
    fn revocation_is_atomic_and_irreversible() {
        let (mut membrane, root, pane, bridge, _) = world();
        membrane.revoke(root).unwrap();
        // A second revoke of the same root invalidates nothing new,
        // and no operation revives a revoked handle.
        assert!(membrane.revoke(root).unwrap().is_empty());
        assert_eq!(
            membrane.derive(bridge, Boundary::Embed, "world.enter"),
            Err(MembraneError::Revoked(bridge))
        );
        assert!(!membrane.is_live(pane));
    }

    #[test]
    fn branching_derivations_all_die_with_their_common_ancestor() {
        let mut membrane = Membrane::new();
        let root = membrane.grant("world.enter");
        let left = membrane.derive(root, Boundary::Embed, "a").unwrap();
        let right = membrane.derive(root, Boundary::Integrate, "b").unwrap();
        let leaf = membrane
            .derive(left, Boundary::ExternalBridge, "c")
            .unwrap();
        membrane.revoke(root).unwrap();
        assert_eq!(membrane.live_handles(), BTreeSet::new());
        assert!(!membrane.is_live(left) && !membrane.is_live(right) && !membrane.is_live(leaf));
    }

    #[test]
    fn unknown_handles_are_refused_not_silently_dead() {
        let mut membrane = Membrane::new();
        let ghost = HandleId(99);
        assert_eq!(
            membrane.check(ghost),
            Err(MembraneError::UnknownHandle(ghost))
        );
        assert_eq!(
            membrane.revoke(ghost),
            Err(MembraneError::UnknownHandle(ghost))
        );
        assert!(!membrane.is_live(ghost));
        assert_eq!(membrane.capability(ghost), None);
    }

    #[test]
    fn boundaries_and_capabilities_are_recorded_per_handle() {
        let (membrane, root, pane, bridge, _) = world();
        assert_eq!(membrane.boundary(root), None);
        assert_eq!(membrane.boundary(pane), Some(Boundary::Embed));
        assert_eq!(membrane.boundary(bridge), Some(Boundary::ExternalBridge));
        assert_eq!(membrane.capability(bridge), Some("chat.say"));
        // CompositionMode converts into the two in-process boundaries.
        assert_eq!(
            Boundary::from(CompositionMode::Integrate),
            Boundary::Integrate
        );
    }

    #[test]
    fn introspection_helpers_expose_graph_shape_and_counts() {
        let empty = Membrane::new();
        assert!(empty.is_empty());
        assert_eq!(empty.len(), 0);
        assert_eq!(empty.live_count(), 0);
        assert_eq!(empty.revoked_count(), 0);

        let (mut membrane, root, pane, bridge, other) = world();
        assert!(!membrane.is_empty());
        assert_eq!(membrane.len(), 4);
        assert_eq!(membrane.live_count(), 4);
        assert_eq!(membrane.revoked_count(), 0);
        assert_eq!(root.as_u64(), 0);

        assert!(membrane.is_root(root));
        assert!(!membrane.is_root(pane));
        assert!(!membrane.is_root(HandleId(99)));
        assert_eq!(membrane.parent(root), None);
        assert_eq!(membrane.parent(pane), Some(root));
        assert_eq!(membrane.parent(bridge), Some(pane));
        assert_eq!(membrane.depth(root), Some(0));
        assert_eq!(membrane.depth(pane), Some(1));
        assert_eq!(membrane.depth(bridge), Some(2));
        assert_eq!(membrane.depth(HandleId(99)), None);
        assert_eq!(membrane.children(root), ids(&[pane.0]));
        assert_eq!(membrane.children(pane), ids(&[bridge.0]));
        assert!(membrane.children(other).is_empty());

        assert_eq!(Boundary::Embed.as_str(), "embed");
        assert!(Boundary::Embed.is_in_process());
        assert!(!Boundary::Embed.is_external());
        assert_eq!(Boundary::Integrate.as_str(), "integrate");
        assert!(Boundary::Integrate.is_in_process());
        assert_eq!(Boundary::ExternalBridge.as_str(), "external_bridge");
        assert!(Boundary::ExternalBridge.is_external());

        assert!(membrane.revoke(pane).is_ok());
        assert_eq!(membrane.live_count(), 2);
        assert_eq!(membrane.revoked_count(), 2);

        let err = MembraneError::Revoked(bridge);
        assert_eq!(err.handle_id(), bridge);
        assert_eq!(err.code(), "revoked");
        let unknown = MembraneError::UnknownHandle(HandleId(77));
        assert_eq!(unknown.handle_id(), HandleId(77));
        assert_eq!(unknown.code(), "unknown_handle");
    }
}
