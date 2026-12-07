//! Structural purity and composition algebra for `Embed` (containment) vs
//! `Integrate` (upsert union).
//!
//! Two distinct composition relationships exist when one app hosts or imports
//! another:
//!
//! - **Embedding ([`CompositionMode::Embed`], $A \triangleright B$):**
//!   Containment and isolation. The outer host app (for example a pure Layout
//!   meta-app) holds only opaque `{ slot_id, session_id, app_id, rect }`
//!   handles and never invokes code or reads state inside the child app.
//!   The outer app preserves its own structural purity
//!   ($\Pi_{\text{self}}(A \triangleright B) = \Pi(A)$), the child retains its
//!   own isolated capability sandbox ($\Pi_{\text{child}}(B) = \Pi(B)$), and
//!   any attempted direct cross-boundary call fails closed with
//!   [`ISOLATION_BOUNDARY_VIOLATION`].
//! - **Integrating ([`CompositionMode::Integrate`], $A \bowtie B$):**
//!   Direct communication or library integration. Pure and impure capabilities
//!   from both sides upsert into one single merged profile
//!   ($P_{\text{pure}} = P_{\text{pure}}(A) \cup P_{\text{pure}}(B)$,
//!   $P_{\text{impure}} = P_{\text{impure}}(A) \cup P_{\text{impure}}(B)$),
//!   marking the integrated composition impure whenever either side is impure
//!   or uncertified, gating imports through [`crate::library_gate::check_import`],
//!   and disclosing the unified class set through [`crate::cap_diff::message_set`].

use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::cap_diff::{self, CapDiff};
use crate::library_gate::{self, GateInputs, GateOutcome, GateVerdict};
use crate::library_resolution::ResolutionRecord;
use crate::used_caps::UsedCaps;
use crate::world_caps::{
    CapError, CapLedger, ProviderRegistry, PurityClass, PurityLevel, UNKNOWN_CAP_USAGE_KEY,
    is_sensor_cap,
};

/// Wire reason code emitted whenever an app attempts a direct cross-boundary
/// call across an [`CompositionMode::Embed`] isolation boundary.
pub const ISOLATION_BOUNDARY_VIOLATION: &str = "isolation_boundary_violation";

/// How two apps or an app and a library are composed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompositionMode {
    /// Containment / isolation ($A \triangleright B$): outer app holds opaque
    /// handles only; purity and permission sandboxes stay strictly separate.
    Embed,
    /// Upsert union ($A \bowtie B$): both sides communicate directly and merge
    /// their pure and impure capabilities into one unified permission set.
    Integrate,
}

/// Partitioned capability profile for an app, component, or composed unit.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityProfile {
    /// Capabilities classified as [`PurityClass::Pure`].
    pub pure: BTreeSet<String>,
    /// Capabilities classified as [`PurityClass::Impure`] (including any
    /// unregistered or dynamically computed names, which fail closed here).
    pub impure: BTreeSet<String>,
    /// Whether the underlying static scan was whole-world certified without
    /// dynamic/unknown capability construction.
    pub certified: bool,
}

impl CapabilityProfile {
    /// Construct an empty, certified-pure capability profile.
    #[must_use]
    pub const fn empty_pure() -> Self {
        Self {
            pure: BTreeSet::new(),
            impure: BTreeSet::new(),
            certified: true,
        }
    }

    /// Classify a set of capability names against `registry`.
    ///
    /// Wildcard `"*"` is expanded over all non-sensor registered entries so a
    /// wildcard grant can never appear pure; unregistered names and
    /// `<unknown>` fail closed into `impure` (and `<unknown>` also clears
    /// `certified`).
    #[must_use]
    pub fn from_names(registry: &ProviderRegistry, names: &BTreeSet<String>) -> Self {
        let mut pure = BTreeSet::new();
        let mut impure = BTreeSet::new();
        let mut certified = true;

        if names.contains("*") {
            let mut expanded_any = false;
            for entry in registry.entries() {
                if !is_sensor_cap(entry.name) {
                    expanded_any = true;
                    match entry.purity() {
                        PurityClass::Pure => {
                            pure.insert(entry.name.to_owned());
                        }
                        PurityClass::Impure(_) => {
                            impure.insert(entry.name.to_owned());
                        }
                    }
                }
            }
            if !expanded_any {
                impure.insert("*".to_owned());
            }
        }

        for name in names {
            if name == "*" {
                continue;
            }
            if name == UNKNOWN_CAP_USAGE_KEY {
                certified = false;
            }
            match registry.purity_for_name(name) {
                PurityClass::Pure => {
                    pure.insert(name.clone());
                }
                PurityClass::Impure(_) => {
                    impure.insert(name.clone());
                }
            }
        }

        Self {
            pure,
            impure,
            certified,
        }
    }

    /// Build a profile directly from a derived [`UsedCaps`] record, preserving
    /// its certification bit.
    #[must_use]
    pub fn from_used_caps(registry: &ProviderRegistry, used: &UsedCaps) -> Self {
        let partition = used.partition_by_purity_with(registry);
        Self {
            pure: partition.used_pure,
            impure: partition.used_impure,
            certified: partition.certified,
        }
    }

    /// Union of pure and impure capability names in this profile.
    #[must_use]
    pub fn all(&self) -> BTreeSet<String> {
        self.pure.union(&self.impure).cloned().collect()
    }

    /// Structural purity predicate: certified AND zero impure capabilities.
    #[must_use]
    pub fn is_pure(&self) -> bool {
        self.certified && self.impure.is_empty()
    }

    /// Upsert-union two capability profiles into one unified profile.
    ///
    /// Both `pure` and `impure` sets merge via set union, and `certified` holds
    /// only when both inputs are certified.
    #[must_use]
    pub fn upsert(&self, other: &Self) -> Self {
        Self {
            pure: self.pure.union(&other.pure).cloned().collect(),
            impure: self.impure.union(&other.impure).cloned().collect(),
            certified: self.certified && other.certified,
        }
    }

    /// Compute the maximal user-meaningful disclosure class set for this
    /// profile via [`cap_diff::message_set`].
    #[must_use]
    pub fn message_set(
        &self,
        registry: &ProviderRegistry,
        optional: &BTreeSet<String>,
    ) -> BTreeSet<&'static str> {
        cap_diff::message_set(registry, &self.all(), optional)
    }
}

/// Effective capability profiles, IPC gate, and disclosure sets resulting from
/// composing a `parent` and `child` under a [`CompositionMode`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompositionOutcome {
    /// Composition mode evaluated.
    pub mode: CompositionMode,
    /// Effective capability profile of the parent side after composition.
    pub parent_effective: CapabilityProfile,
    /// Effective capability profile of the child side after composition.
    pub child_effective: CapabilityProfile,
    /// Unified profile when `mode` is [`CompositionMode::Integrate`], or
    /// `None` under [`CompositionMode::Embed`].
    pub unified: Option<CapabilityProfile>,
    /// Whether direct cross-boundary IPC / invocation between parent and child
    /// is permitted (`false` for `Embed`, `true` for `Integrate`).
    pub allow_direct_ipc: bool,
    /// Disclosure message set for the parent side.
    pub parent_disclosure: BTreeSet<&'static str>,
    /// Disclosure message set for the child side.
    pub child_disclosure: BTreeSet<&'static str>,
    /// Unified disclosure message set when integrated, or `None` when embedded.
    pub unified_disclosure: Option<BTreeSet<&'static str>>,
}

/// Evaluate composition of `parent` and `child` under `mode`.
#[must_use]
pub fn evaluate(
    mode: CompositionMode,
    parent: &CapabilityProfile,
    child: &CapabilityProfile,
    registry: &ProviderRegistry,
) -> CompositionOutcome {
    let empty_optional = BTreeSet::new();
    match mode {
        CompositionMode::Embed => CompositionOutcome {
            mode,
            parent_effective: parent.clone(),
            child_effective: child.clone(),
            unified: None,
            allow_direct_ipc: false,
            parent_disclosure: parent.message_set(registry, &empty_optional),
            child_disclosure: child.message_set(registry, &empty_optional),
            unified_disclosure: None,
        },
        CompositionMode::Integrate => {
            let merged = parent.upsert(child);
            let disclosure = merged.message_set(registry, &empty_optional);
            CompositionOutcome {
                mode,
                parent_effective: merged.clone(),
                child_effective: merged.clone(),
                unified: Some(merged),
                allow_direct_ipc: true,
                parent_disclosure: disclosure.clone(),
                child_disclosure: disclosure.clone(),
                unified_disclosure: Some(disclosure),
            }
        }
    }
}

/// Refusal emitted when an app attempts to call directly across an
/// [`CompositionMode::Embed`] isolation boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrossBoundaryRefusal {
    /// Always [`ISOLATION_BOUNDARY_VIOLATION`].
    pub code: &'static str,
    /// App attempting the cross-boundary call.
    pub source_app: String,
    /// Target app on the other side of the isolation boundary.
    pub target_app: String,
    /// Capability or operation name attempted across the boundary.
    pub capability: String,
    /// Human-readable audit detail explaining why the call was refused.
    pub detail: String,
}

impl CrossBoundaryRefusal {
    /// Convert this refusal into the wire [`CapError`] (`cap_denied` with
    /// reason `isolation_boundary_violation`).
    #[must_use]
    pub fn to_cap_error(&self) -> CapError {
        CapError::isolation_boundary_violation()
    }
}

impl fmt::Display for CrossBoundaryRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: {} -> {} ({}) — {}",
            self.code, self.source_app, self.target_app, self.capability, self.detail
        )
    }
}

/// Enforce the cross-boundary IPC isolation invariant.
///
/// Under [`CompositionMode::Embed`], ANY direct call between `source_app` and
/// `target_app` is refused with [`ISOLATION_BOUNDARY_VIOLATION`]. Under
/// [`CompositionMode::Integrate`], direct calls are permitted (subject to the
/// unified ledger's normal capability checks).
pub fn check_cross_boundary_call(
    mode: CompositionMode,
    source_app: &str,
    target_app: &str,
    capability: &str,
) -> Result<(), CrossBoundaryRefusal> {
    match mode {
        CompositionMode::Embed => Err(CrossBoundaryRefusal {
            code: ISOLATION_BOUNDARY_VIOLATION,
            source_app: source_app.to_owned(),
            target_app: target_app.to_owned(),
            capability: capability.to_owned(),
            detail: format!(
                "direct call from {source_app:?} to {target_app:?} via {capability:?} is forbidden across an embed containment boundary"
            ),
        }),
        CompositionMode::Integrate => Ok(()),
    }
}

/// Reason an integrated library/component import was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IntegratedImportRefusal {
    /// Rejected by [`crate::library_gate::check_import`] (subset, version pin,
    /// declaration mismatch, unknown requirement, provenance, or resolution).
    Gate(Box<GateVerdict>),
    /// The caller requires a pure parent composition, but integrating the
    /// child introduced impure or uncertified capabilities.
    PurityViolation {
        /// Impure capability names present in the unified profile.
        impure_caps: BTreeSet<String>,
        /// Whether the unified profile remained certified.
        certified: bool,
    },
}

/// Combined verdict from gating an integrated import with both
/// [`crate::library_gate::check_import`] and [`evaluate`] (`Integrate`), plus
/// unified [`CapDiff`] disclosure when a baseline is supplied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntegratedImportVerdict {
    /// True iff both the import gate and purity policy accepted the import.
    pub accepted: bool,
    /// First refusal reason, or `None` when `accepted` is true.
    pub refusal: Option<IntegratedImportRefusal>,
    /// Integrated composition outcome, present whenever resolution & gate
    /// succeeded.
    pub outcome: Option<CompositionOutcome>,
    /// Unified capability diff against `baseline`, when a baseline was
    /// supplied and the gate accepted.
    pub diff: Option<CapDiff>,
}

/// Gate an integrated library/component import (`CompositionMode::Integrate`).
///
/// Runs [`library_gate::check_import`] first, refusing immediately if any
/// transitive-requirement, discovered-used, declaration, or provenance check
/// fails. When the gate accepts, upserts `parent_profile` with the child's
/// transitive requirements and discovered-used capabilities, optionally enforces
/// `require_pure_parent`, and computes the unified [`CapDiff`] against
/// `baseline` when provided.
#[must_use]
pub fn check_integrated_import(
    record: &ResolutionRecord,
    catalog: &ProviderRegistry,
    inputs: &GateInputs,
    parent_profile: &CapabilityProfile,
    baseline: Option<&BTreeSet<&str>>,
    require_pure_parent: bool,
) -> IntegratedImportVerdict {
    let gate = library_gate::check_import(record, catalog, inputs);
    if gate.outcome != GateOutcome::Accepted {
        return IntegratedImportVerdict {
            accepted: false,
            refusal: Some(IntegratedImportRefusal::Gate(Box::new(gate))),
            outcome: None,
            diff: None,
        };
    }

    let mut child_names: BTreeSet<String> = record
        .transitive_requirements
        .iter()
        .map(|req| req.name.clone())
        .collect();
    child_names.extend(inputs.discovered_used.iter().cloned());
    let child_profile = CapabilityProfile::from_names(catalog, &child_names);

    let outcome = evaluate(
        CompositionMode::Integrate,
        parent_profile,
        &child_profile,
        catalog,
    );
    let diff = baseline.and_then(|base| {
        outcome
            .unified_disclosure
            .as_ref()
            .map(|disclosure| cap_diff::compare(base, disclosure))
    });

    if require_pure_parent && !outcome.parent_effective.is_pure() {
        let impure_caps = outcome.parent_effective.impure.clone();
        let certified = outcome.parent_effective.certified;
        return IntegratedImportVerdict {
            accepted: false,
            refusal: Some(IntegratedImportRefusal::PurityViolation {
                impure_caps,
                certified,
            }),
            outcome: Some(outcome),
            diff,
        };
    }

    IntegratedImportVerdict {
        accepted: true,
        refusal: None,
        outcome: Some(outcome),
        diff,
    }
}

/// Runtime capability ledgers provisioned for a parent-child composition.
#[derive(Clone, Debug)]
pub enum CompositionLedgers {
    /// Two strictly isolated ledgers for [`CompositionMode::Embed`].
    Isolated {
        /// Outer host app's ledger (never acquires child's grants).
        parent: CapLedger,
        /// Embedded child app's ledger (never acquires parent's grants).
        child: CapLedger,
    },
    /// One unified ledger for [`CompositionMode::Integrate`] holding the
    /// upsert union of parent and child grants under the ceiling.
    Unified(CapLedger),
}

/// Build the runtime [`CapLedger`] topology for a composition under `ceiling`.
///
/// Both ledgers use `grant_on_use = false` so composition never silently mints
/// new durable authority.
#[must_use]
pub fn build_ledgers(
    mode: CompositionMode,
    parent_grants: &BTreeSet<String>,
    child_grants: &BTreeSet<String>,
    ceiling: &BTreeSet<String>,
) -> CompositionLedgers {
    match mode {
        CompositionMode::Embed => {
            let mut parent = CapLedger::new(parent_grants.clone(), false);
            parent.set_allowed(ceiling.clone());
            let mut child = CapLedger::new(child_grants.clone(), false);
            child.set_allowed(ceiling.clone());
            CompositionLedgers::Isolated { parent, child }
        }
        CompositionMode::Integrate => {
            let unified_grants: BTreeSet<String> =
                parent_grants.union(child_grants).cloned().collect();
            let mut ledger = CapLedger::new(unified_grants, false);
            ledger.set_allowed(ceiling.clone());
            CompositionLedgers::Unified(ledger)
        }
    }
}

/// Non-interference breach detected across an [`CompositionMode::Embed`]
/// boundary (Track G Theorem 2, `IDEA-0451` / `IDEA-0615`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmbedBreach {
    /// B1: Parent and child share a writable side-channel (explicitly named or
    /// inferred via overlapping clipboard access), collapsing containment into
    /// full integration.
    SharedWritableChannel {
        /// Identifier of the shared writable channel.
        channel: String,
    },
    /// B2: Parent holds Tier 1–3 ambient layout introspection capabilities
    /// (`layout.inspect.{page,pages,background}`), observing state outside its
    /// own slot and raising `self_level` to at least
    /// [`PurityLevel::L4GraphContained`].
    LayoutIntrospectionEscalation {
        /// Introspection capabilities held by the parent.
        capabilities: BTreeSet<String>,
    },
    /// B3: Parent holds cross-slot payload/bridge capabilities (`ipc.call`,
    /// `ipc.subscribe`, `layout.integrate`, `portal.send`), collapsing
    /// containment into full integration.
    CrossSlotPayloadProxy {
        /// Cross-app bridge capabilities held by the parent.
        capabilities: BTreeSet<String>,
    },
}

/// Dual-vector purity result for a composed world (`IDEA-0451` / `IDEA-0615`).
///
/// Always satisfies the lattice invariant `self_level <= envelope_level`:
/// - `self_level` is the purity level of the host/outer world itself.
/// - `envelope_level` is the least upper bound across the host and all
///   contained/integrated children.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldPurityVector {
    /// Composition mode requested.
    pub mode: CompositionMode,
    /// Host/self purity level after breach evaluation.
    pub self_level: PurityLevel,
    /// Combined envelope purity level (`>= self_level`).
    pub envelope_level: PurityLevel,
    /// Effective capability profile of the host/self side.
    pub self_profile: CapabilityProfile,
    /// Combined capability profile across the envelope.
    pub envelope_profile: CapabilityProfile,
    /// Ordered list of non-interference breaches detected under `Embed`.
    pub breaches: Vec<EmbedBreach>,
    /// True when a B1 or B3 breach escalated an `Embed` into `Integrate`
    /// semantics (`self_level == envelope_level`).
    pub escalated_to_integrate: bool,
}

/// Compute the minimum [`PurityLevel`] of a [`CapabilityProfile`] against
/// `registry`.
///
/// Uncertified profiles fail closed to [`PurityLevel::UnscopedImpure`].
#[must_use]
pub fn profile_purity_level(
    profile: &CapabilityProfile,
    registry: &ProviderRegistry,
) -> PurityLevel {
    if !profile.certified {
        return PurityLevel::UnscopedImpure;
    }
    let mut level = PurityLevel::L1Pure;
    for cap in profile.pure.iter().chain(profile.impure.iter()) {
        level = level.join(registry.min_purity_level_for_name(cap));
    }
    level
}

/// Evaluate dual-vector world purity (`self_level`, `envelope_level`) for
/// `parent` and `child` under `mode`, checking B1/B2/B3 non-interference
/// breaches when embedding.
///
/// - Under [`CompositionMode::Integrate`], `self_level == envelope_level ==
///   parent_level.join(child_level)` (Theorem 1).
/// - Under [`CompositionMode::Embed`] with zero breaches, `self_level ==
///   parent_level` and `envelope_level == parent_level.join(child_level)`
///   (Theorem 2: e.g. `L1Pure` layout hosting `L5FetchImpure` child yields
///   `(L1Pure, L5FetchImpure)`).
/// - B1 (`SharedWritableChannel`) or B3 (`CrossSlotPayloadProxy`) escalates
///   the embed to full integration (`escalated_to_integrate = true`).
/// - B2 (`LayoutIntrospectionEscalation`) alone lifts `self_level` to at least
///   [`PurityLevel::L4GraphContained`].
#[must_use]
pub fn evaluate_dual_vector(
    mode: CompositionMode,
    parent: &CapabilityProfile,
    child: &CapabilityProfile,
    shared_writable_channels: &BTreeSet<String>,
    registry: &ProviderRegistry,
) -> WorldPurityVector {
    let parent_level = profile_purity_level(parent, registry);
    let child_level = profile_purity_level(child, registry);
    let envelope_profile = parent.upsert(child);

    match mode {
        CompositionMode::Integrate => {
            let joined = parent_level.join(child_level);
            WorldPurityVector {
                mode,
                self_level: joined,
                envelope_level: joined,
                self_profile: envelope_profile.clone(),
                envelope_profile,
                breaches: Vec::new(),
                escalated_to_integrate: false,
            }
        }
        CompositionMode::Embed => {
            let mut breaches = Vec::new();
            let mut has_b1_or_b3 = false;
            let mut has_b2 = false;

            // B1: explicit shared writable channels.
            for channel in shared_writable_channels {
                if !channel.is_empty() {
                    has_b1_or_b3 = true;
                    breaches.push(EmbedBreach::SharedWritableChannel {
                        channel: channel.clone(),
                    });
                }
            }

            // B1: implicit shared writable clipboard channel across parent & child.
            let parent_all = parent.all();
            let child_all = child.all();
            let clipboard_shared = (parent_all.contains("clipboard.write")
                && (child_all.contains("clipboard.read") || child_all.contains("clipboard.write")))
                || (child_all.contains("clipboard.write")
                    && (parent_all.contains("clipboard.read")
                        || parent_all.contains("clipboard.write")));
            if clipboard_shared && !shared_writable_channels.contains("clipboard") {
                has_b1_or_b3 = true;
                breaches.push(EmbedBreach::SharedWritableChannel {
                    channel: "clipboard".to_owned(),
                });
            }

            // B2: parent Tier 1-3 layout introspection escalation.
            let b2_caps: BTreeSet<String> = [
                "layout.inspect.page",
                "layout.inspect.pages",
                "layout.inspect.background",
            ]
            .into_iter()
            .filter(|cap| parent_all.contains(*cap))
            .map(ToOwned::to_owned)
            .collect();
            if !b2_caps.is_empty() {
                has_b2 = true;
                breaches.push(EmbedBreach::LayoutIntrospectionEscalation {
                    capabilities: b2_caps,
                });
            }

            // B3: parent cross-slot payload proxy / direct bridge caps.
            let b3_caps: BTreeSet<String> = [
                "ipc.call",
                "ipc.subscribe",
                "layout.integrate",
                "portal.send",
            ]
            .into_iter()
            .filter(|cap| parent_all.contains(*cap))
            .map(ToOwned::to_owned)
            .collect();
            if !b3_caps.is_empty() {
                has_b1_or_b3 = true;
                breaches.push(EmbedBreach::CrossSlotPayloadProxy {
                    capabilities: b3_caps,
                });
            }

            if has_b1_or_b3 {
                let joined = parent_level.join(child_level);
                WorldPurityVector {
                    mode,
                    self_level: joined,
                    envelope_level: joined,
                    self_profile: envelope_profile.clone(),
                    envelope_profile,
                    breaches,
                    escalated_to_integrate: true,
                }
            } else if has_b2 {
                let self_level = parent_level.join(PurityLevel::L4GraphContained);
                let envelope_level = self_level.join(child_level);
                WorldPurityVector {
                    mode,
                    self_level,
                    envelope_level,
                    self_profile: parent.clone(),
                    envelope_profile,
                    breaches,
                    escalated_to_integrate: false,
                }
            } else {
                let envelope_level = parent_level.join(child_level);
                WorldPurityVector {
                    mode,
                    self_level: parent_level,
                    envelope_level,
                    self_profile: parent.clone(),
                    envelope_profile,
                    breaches,
                    escalated_to_integrate: false,
                }
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::cap_class::{
        CLASS_DEVICE_SCREEN, CLASS_EXEC_PYTHON, CLASS_LAYOUT_BACKGROUND, CLASS_NET_OUT,
        CLASS_UNKNOWN,
    };
    use crate::library_manifest::{LibraryManifest, PlatformRequirement};
    use crate::library_resolution::{
        CheckedSurface, ClosureEntry, ImportSource, ResolutionOutcome,
    };
    use crate::world_caps::{Decision, PROVIDER_REGISTRY, catalog_names};

    fn set(items: &[&str]) -> BTreeSet<String> {
        items.iter().copied().map(ToOwned::to_owned).collect()
    }

    fn class_set<'a>(items: &[&'a str]) -> BTreeSet<&'a str> {
        items.iter().copied().collect()
    }

    fn sample_resolution(reqs: &[&str]) -> ResolutionRecord {
        ResolutionRecord {
            importing_world: "layout-host".to_owned(),
            library_name: "python-helper".to_owned(),
            library_version: "0.1.0".to_owned(),
            manifest_hash: "blake3:helper1".to_owned(),
            source: ImportSource::Registry,
            declared_only: false,
            closure: vec![ClosureEntry {
                name: "python-helper".to_owned(),
                hash: "blake3:helper1".to_owned(),
            }],
            transitive_requirements: reqs
                .iter()
                .map(|name| PlatformRequirement {
                    name: (*name).to_owned(),
                    version_pin: None,
                })
                .collect(),
            checked_surface: Some(CheckedSurface {
                platform: "roc-world/extended".to_owned(),
                catalog_version: "3".to_owned(),
            }),
            outcome: ResolutionOutcome::Resolved,
        }
    }

    #[test]
    fn pure_layout_embedding_impure_child_stays_pure_and_isolated() {
        let parent = CapabilityProfile::from_names(
            &PROVIDER_REGISTRY,
            &set(&["LayoutPure", "Ui", "layout.self", "embed.slot"]),
        );
        let child = CapabilityProfile::from_names(
            &PROVIDER_REGISTRY,
            &set(&["exec.python", "net.connect", "layout.inspect.background"]),
        );
        assert!(parent.is_pure());
        assert!(!child.is_pure());

        let outcome = evaluate(CompositionMode::Embed, &parent, &child, &PROVIDER_REGISTRY);
        assert_eq!(outcome.mode, CompositionMode::Embed);
        assert!(outcome.parent_effective.is_pure());
        assert_eq!(outcome.parent_effective, parent);
        assert!(!outcome.child_effective.is_pure());
        assert_eq!(outcome.child_effective, child);
        assert!(outcome.unified.is_none());
        assert!(!outcome.allow_direct_ipc);
        assert!(outcome.parent_disclosure.is_empty());
        assert_eq!(
            outcome.child_disclosure,
            class_set(&[CLASS_EXEC_PYTHON, CLASS_NET_OUT, CLASS_LAYOUT_BACKGROUND])
        );
        assert!(outcome.unified_disclosure.is_none());

        // Any direct cross-boundary call under Embed fails closed.
        let refusal = check_cross_boundary_call(
            CompositionMode::Embed,
            "layout-meta",
            "python-notebook",
            "ipc.call",
        )
        .unwrap_err();
        assert_eq!(refusal.code, ISOLATION_BOUNDARY_VIOLATION);
        let err = refusal.to_cap_error();
        assert_eq!(err.code(), "cap_denied");
        assert_eq!(
            err.reason().map(String::as_str),
            Some(ISOLATION_BOUNDARY_VIOLATION)
        );
        assert!(refusal.to_string().contains(ISOLATION_BOUNDARY_VIOLATION));
    }

    #[test]
    fn integrating_impure_child_upserts_all_caps_propagates_impurity_and_triggers_diff() {
        let parent = CapabilityProfile::from_names(
            &PROVIDER_REGISTRY,
            &set(&["Screen", "LayoutPure", "layout.self"]),
        );
        let child = CapabilityProfile::from_names(
            &PROVIDER_REGISTRY,
            &set(&["Qr", "exec.python", "net.connect"]),
        );
        assert!(parent.is_pure());
        assert!(!child.is_pure());

        let outcome = evaluate(
            CompositionMode::Integrate,
            &parent,
            &child,
            &PROVIDER_REGISTRY,
        );
        assert_eq!(outcome.mode, CompositionMode::Integrate);
        assert!(!outcome.parent_effective.is_pure());
        assert!(!outcome.child_effective.is_pure());
        assert!(outcome.allow_direct_ipc);
        assert_eq!(
            outcome.parent_effective.pure,
            set(&["Screen", "LayoutPure", "layout.self", "Qr"])
        );
        assert_eq!(
            outcome.parent_effective.impure,
            set(&["exec.python", "net.connect"])
        );
        assert_eq!(outcome.unified.as_ref(), Some(&outcome.parent_effective));
        assert_eq!(
            outcome.unified_disclosure,
            Some(class_set(&[
                CLASS_DEVICE_SCREEN,
                CLASS_EXEC_PYTHON,
                CLASS_NET_OUT
            ]))
        );

        assert!(
            check_cross_boundary_call(
                CompositionMode::Integrate,
                "notebook",
                "python-helper",
                "ipc.call"
            )
            .is_ok()
        );
    }

    #[test]
    fn wildcard_and_unregistered_and_unknown_marker_fail_closed_as_impure() {
        let star = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &set(&["*"]));
        assert!(!star.is_pure());
        assert!(!star.impure.is_empty());

        let unregistered =
            CapabilityProfile::from_names(&PROVIDER_REGISTRY, &set(&["future.cap.v9"]));
        assert!(!unregistered.is_pure());
        assert!(unregistered.impure.contains("future.cap.v9"));
        assert_eq!(
            unregistered.message_set(&PROVIDER_REGISTRY, &BTreeSet::new()),
            class_set(&[CLASS_UNKNOWN])
        );

        let unknown_dyn =
            CapabilityProfile::from_names(&PROVIDER_REGISTRY, &set(&[UNKNOWN_CAP_USAGE_KEY]));
        assert!(!unknown_dyn.certified);
        assert!(!unknown_dyn.is_pure());
        assert!(unknown_dyn.impure.contains(UNKNOWN_CAP_USAGE_KEY));

        // Even an empty registry must fail closed for `*`.
        let empty_reg = ProviderRegistry::new(&[]);
        let star_empty = CapabilityProfile::from_names(&empty_reg, &set(&["*"]));
        assert!(!star_empty.is_pure());
    }

    #[test]
    fn check_integrated_import_enforces_library_gate_purity_and_unified_cap_diff() {
        let parent = CapabilityProfile::from_names(
            &PROVIDER_REGISTRY,
            &set(&["Screen", "LayoutPure", "layout.self"]),
        );
        let record = sample_resolution(&["exec.python"]);

        // 1. Fails library_gate when world_requested omits exec.python.
        let unrequested_inputs = GateInputs {
            platform_surface: set(&["Screen", "LayoutPure", "layout.self", "exec.python"]),
            world_requested: set(&["Screen", "LayoutPure", "layout.self"]),
            discovered_used: set(&["exec.python"]),
            require_checked: true,
        };
        let refused_gate = check_integrated_import(
            &record,
            &PROVIDER_REGISTRY,
            &unrequested_inputs,
            &parent,
            Some(&class_set(&[CLASS_DEVICE_SCREEN])),
            false,
        );
        assert!(!refused_gate.accepted);
        assert!(matches!(
            refused_gate.refusal,
            Some(IntegratedImportRefusal::Gate(_))
        ));
        assert!(refused_gate.outcome.is_none());

        // 2. Passes library_gate when requested, but refused if require_pure_parent == true.
        let requested_inputs = GateInputs {
            platform_surface: set(&["Screen", "LayoutPure", "layout.self", "exec.python"]),
            world_requested: set(&["Screen", "LayoutPure", "layout.self", "exec.python"]),
            discovered_used: set(&["exec.python"]),
            require_checked: true,
        };
        let refused_pure = check_integrated_import(
            &record,
            &PROVIDER_REGISTRY,
            &requested_inputs,
            &parent,
            Some(&class_set(&[CLASS_DEVICE_SCREEN])),
            true,
        );
        assert!(!refused_pure.accepted);
        assert!(matches!(
            refused_pure.refusal,
            Some(IntegratedImportRefusal::PurityViolation {
                ref impure_caps,
                certified: true
            }) if impure_caps == &set(&["exec.python"])
        ));

        // 3. Accepted when require_pure_parent == false, triggering unified cap_diff for exec.python!
        let accepted = check_integrated_import(
            &record,
            &PROVIDER_REGISTRY,
            &requested_inputs,
            &parent,
            Some(&class_set(&[CLASS_DEVICE_SCREEN])),
            false,
        );
        assert!(accepted.accepted);
        assert!(accepted.refusal.is_none());
        let diff = accepted.diff.expect("diff computed");
        assert!(diff.triggers());
        assert_eq!(diff.new_classes, [CLASS_EXEC_PYTHON]);

        // 4. Integrating a pure-only library keeps parent pure even with require_pure_parent == true.
        let pure_record = sample_resolution(&["Qr", "Pdf"]);
        let pure_inputs = GateInputs {
            platform_surface: set(&["Screen", "LayoutPure", "Qr", "Pdf"]),
            world_requested: set(&["Screen", "LayoutPure", "Qr", "Pdf"]),
            discovered_used: BTreeSet::new(),
            require_checked: true,
        };
        let pure_ok = check_integrated_import(
            &pure_record,
            &PROVIDER_REGISTRY,
            &pure_inputs,
            &parent,
            Some(&class_set(&[CLASS_DEVICE_SCREEN])),
            true,
        );
        assert!(pure_ok.accepted);
        assert!(pure_ok.outcome.as_ref().unwrap().parent_effective.is_pure());
        assert!(!pure_ok.diff.as_ref().unwrap().triggers());
    }

    #[test]
    fn build_ledgers_isolates_embed_and_unifies_integrate() {
        let ceiling = catalog_names();
        let parent_grants = set(&["layout.self", "embed.slot"]);
        let child_grants = set(&["exec.python", "net.connect"]);

        match build_ledgers(
            CompositionMode::Embed,
            &parent_grants,
            &child_grants,
            &ceiling,
        ) {
            CompositionLedgers::Isolated {
                mut parent,
                mut child,
            } => {
                assert_eq!(parent.decide("layout.self"), Decision::Allow);
                assert_eq!(
                    parent.decide("exec.python"),
                    Decision::Deny(CapError::denied())
                );
                assert_eq!(child.decide("exec.python"), Decision::Allow);
                assert_eq!(
                    child.decide("layout.self"),
                    Decision::Deny(CapError::denied())
                );
            }
            CompositionLedgers::Unified(_) => panic!("Embed must build isolated ledgers"),
        }

        match build_ledgers(
            CompositionMode::Integrate,
            &parent_grants,
            &child_grants,
            &ceiling,
        ) {
            CompositionLedgers::Unified(mut ledger) => {
                assert_eq!(ledger.decide("layout.self"), Decision::Allow);
                assert_eq!(ledger.decide("exec.python"), Decision::Allow);
                assert_eq!(ledger.decide("net.connect"), Decision::Allow);
            }
            CompositionLedgers::Isolated { .. } => panic!("Integrate must build a unified ledger"),
        }
    }

    #[test]
    fn library_manifest_structural_purity_distinguishes_pure_and_impure_reqs() {
        let pure_manifest = LibraryManifest::parse(
            r#"
            library "id-layout" version="0.1.0" {
                kind "source-library"
                build-mode "compile-in"
                hash "blake3:pure1"
                license "MIT"
                platform {
                    requires "LayoutPure"
                    requires "Qr"
                }
            }
            "#,
        )
        .unwrap();
        assert!(!pure_manifest.is_pure()); // #5994 §5.5 requires empty set
        assert!(pure_manifest.is_structurally_pure(&PROVIDER_REGISTRY));

        let impure_manifest = LibraryManifest::parse(
            r#"
            library "py-runner" version="0.1.0" {
                kind "source-library"
                build-mode "compile-in"
                hash "blake3:impure1"
                license "MIT"
                platform {
                    requires "LayoutPure"
                    requires "exec.python"
                }
            }
            "#,
        )
        .unwrap();
        assert!(!impure_manifest.is_structurally_pure(&PROVIDER_REGISTRY));
    }

    mod property {
        use super::*;
        use proptest::prelude::*;

        fn cap_name_set() -> impl Strategy<Value = BTreeSet<String>> {
            let names: Vec<String> = PROVIDER_REGISTRY
                .ordered_names()
                .into_iter()
                .map(ToOwned::to_owned)
                .collect();
            proptest::collection::btree_set(proptest::sample::select(names), 0..=8)
        }

        proptest! {
            #[test]
            fn embed_never_changes_parent_purity_or_grants(
                parent_names in cap_name_set(),
                child_names in cap_name_set(),
            ) {
                let parent = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &parent_names);
                let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_names);
                let outcome = evaluate(CompositionMode::Embed, &parent, &child, &PROVIDER_REGISTRY);
                prop_assert_eq!(outcome.parent_effective.is_pure(), parent.is_pure());
                prop_assert_eq!(outcome.parent_effective, parent);
                prop_assert_eq!(outcome.child_effective, child);
                prop_assert!(!outcome.allow_direct_ipc);
            }

            #[test]
            fn integrate_is_commutative_associative_and_pure_iff_both_pure(
                a_names in cap_name_set(),
                b_names in cap_name_set(),
                c_names in cap_name_set(),
            ) {
                let a = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &a_names);
                let b = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &b_names);
                let c = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &c_names);

                let ab = evaluate(CompositionMode::Integrate, &a, &b, &PROVIDER_REGISTRY);
                let ba = evaluate(CompositionMode::Integrate, &b, &a, &PROVIDER_REGISTRY);
                prop_assert_eq!(&ab.parent_effective, &ba.parent_effective);
                prop_assert_eq!(ab.parent_effective.is_pure(), a.is_pure() && b.is_pure());
                prop_assert!(ab.allow_direct_ipc);

                let ab_c = a.upsert(&b).upsert(&c);
                let a_bc = a.upsert(&b.upsert(&c));
                prop_assert_eq!(ab_c, a_bc);
            }
        }
    }
}
