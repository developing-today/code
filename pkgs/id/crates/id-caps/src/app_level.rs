//! An app's purity level, derived from the capabilities it can reach
//! (#18744 slice 1; research chapter `book/research/research-purity.md`).
//!
//! [`crate::world_caps::PurityClass`] says whether one capability is pure
//! and why not. That is not enough to say what a fresh re-run of an app
//! needs: `kv.get` and `loc.position` are both
//! [`crate::world_caps::ImpurityKind::AmbientRead`], but the journal
//! reproduces the first and only a recorded capture reproduces the second.
//! This module adds the missing attribute, where each capability's input
//! comes from ([`CapSource`]), and folds a used-capability set into an
//! [`AppLevel`]: the set of [`InputClass`]es a re-run must be handed, plus
//! whether the app has outward effects that a re-run must suppress.
//!
//! A level is a set, not a point on a chain. Integration composes by
//! union ([`AppLevel::union`]), and a declaration covers a derived level
//! only when it names every class the derivation found
//! ([`AppLevel::covers`]); equal display ranks are not enough. An
//! uncertified scan fails closed: it has no rank and nothing covers it.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::used_caps::UsedCaps;
use crate::world_caps::{ProviderRegistry, UNKNOWN_CAP_USAGE_KEY};

/// Where a capability's input comes from, for re-run purposes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapSource {
    /// No input beyond the call's own arguments.
    Pure,
    /// World-local state or a host event the world journal records:
    /// key-value and blob state, chat, records, presence, schedules,
    /// clock and entropy.
    WorldLocal,
    /// An observation from the participant's device: location, speech,
    /// device facts, clipboard, client files, layout introspection.
    ClientDevice,
    /// An external source: the network, external execution, a form a
    /// person fills in, or the world sandbox, which is not journaled.
    External,
    /// Another app or world, through a bridge.
    OtherApp,
    /// No input, but an effect visible outside the world that a re-run
    /// must not repeat.
    Outward,
    /// Unregistered, unclassified or dynamically computed: fails closed.
    Unknown,
}

/// A class of input that a fresh re-run of an app must be handed.
///
/// The derive order is the display rank order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputClass {
    /// Content-addressed inputs declared ahead of the run (level 1).
    /// Never derived from capabilities; a build or manifest declares it.
    Declared,
    /// The world journal prefix, with the module hash and seed (level 2).
    Journal,
    /// A pinned snapshot of the graph objects the app's capabilities
    /// name (level 3). No registered capability derives it yet.
    GraphSnapshot,
    /// Recorded responses of external sources and device observations
    /// (level 4).
    ExternalCaptures,
    /// One record per gather-then-compute phase across apps (level 5).
    PhaseRecords,
}

impl InputClass {
    /// Display rank, 1 to 5. Level 0 is the empty set.
    #[must_use]
    pub const fn rank(self) -> u8 {
        match self {
            Self::Declared => 1,
            Self::Journal => 2,
            Self::GraphSnapshot => 3,
            Self::ExternalCaptures => 4,
            Self::PhaseRecords => 5,
        }
    }
}

impl CapSource {
    /// The input class this source adds, or `None` for a pure source, an
    /// outward-only effect, or an unknown one (which clears certification
    /// instead).
    #[must_use]
    pub const fn input_class(self) -> Option<InputClass> {
        match self {
            Self::WorldLocal => Some(InputClass::Journal),
            Self::ClientDevice | Self::External => Some(InputClass::ExternalCaptures),
            Self::OtherApp => Some(InputClass::PhaseRecords),
            Self::Pure | Self::Outward | Self::Unknown => None,
        }
    }
}

/// The source of the capability named `name`, by name alone.
///
/// The arms mirror the purity classification in `world_caps/purity.rs`:
/// every name classified pure there is [`CapSource::Pure`] here, and
/// every name absent from it is [`CapSource::Unknown`]. A test holds the
/// two in step for every production and client provider.
#[must_use]
pub const fn source_of(name: &str) -> CapSource {
    match name.as_bytes() {
        b"Key" | b"Screen" | b"RocJson" | b"RocGrid" | b"RocCap" | b"RocText" | b"Term" | b"Ui"
        | b"Line" | b"LayoutPure" | b"Qr" | b"Pdf" | b"layout.self" | b"embed.slot" => {
            CapSource::Pure
        }

        // Journaled host events and world-local state.
        b"time.now" | b"time.tick" | b"random.u64" | b"players" | b"players.list"
        | b"chat.history" | b"records.read" | b"kv.get" | b"blob.get" | b"world.info"
        | b"chat.say" | b"kv.set" | b"kv.delete" | b"blob.put" | b"blob.delete"
        | b"schedule.at" | b"schedule.cancel" => CapSource::WorldLocal,

        // Observations from the participant's device.
        b"device.info"
        | b"loc.position"
        | b"loc.watch"
        | b"speech.transcribe"
        | b"speech.capture"
        | b"client.file.read"
        | b"clipboard.read"
        | b"layout.inspect.page"
        | b"layout.inspect.pages"
        | b"layout.inspect.background" => CapSource::ClientDevice,

        // External inputs. The sandbox has no journaled executor, so a
        // read of it is treated as an external input until one exists.
        b"http.fetch" | b"net.connect" | b"exec.python" | b"form.result" | b"fs.sandbox.read" => {
            CapSource::External
        }

        // Bridges to other apps and worlds.
        b"ipc.call" | b"ipc.subscribe" | b"portal.send" | b"layout.integrate" => {
            CapSource::OtherApp
        }

        // Effects visible outside the world, with no input.
        b"notify" | b"client.notify" | b"speech.synthesize" | b"form.present" | b"form.cancel"
        | b"stream.post" | b"clipboard.write" | b"fs.sandbox.write" => CapSource::Outward,

        _ => CapSource::Unknown,
    }
}

/// An app's level: the input classes a fresh re-run needs, whether it
/// has outward effects, and whether the derivation can be trusted.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppLevel {
    /// The input classes a fresh re-run must be handed.
    pub classes: BTreeSet<InputClass>,
    /// Whether the app has effects outside the world that a re-run must
    /// suppress.
    pub outward: bool,
    /// False when the level rests on an uncertified scan or an unknown
    /// capability. An uncertified level has no rank and is never covered.
    pub certified: bool,
}

impl AppLevel {
    /// The certified pure level: no input classes, no outward effects.
    #[must_use]
    pub const fn pure() -> Self {
        Self {
            classes: BTreeSet::new(),
            outward: false,
            certified: true,
        }
    }

    /// Display rank: the highest class rank, 0 for the empty set, and
    /// `None` when uncertified (which ranks above every level).
    #[must_use]
    pub fn rank(&self) -> Option<u8> {
        if !self.certified {
            return None;
        }
        Some(
            self.classes
                .iter()
                .map(|class| class.rank())
                .max()
                .unwrap_or(0),
        )
    }

    /// The level of two apps integrated with each other: the union of
    /// their classes and effects, certified only if both are.
    #[must_use]
    pub fn union(&self, other: &Self) -> Self {
        Self {
            classes: self.classes.union(&other.classes).copied().collect(),
            outward: self.outward || other.outward,
            certified: self.certified && other.certified,
        }
    }

    /// Whether this level, as declared, covers `derived`: the derived
    /// level is certified, every derived class is declared, and a derived
    /// outward effect is declared. Ranks are not compared.
    #[must_use]
    pub fn covers(&self, derived: &Self) -> bool {
        derived.certified
            && derived.classes.is_subset(&self.classes)
            && (!derived.outward || self.outward)
    }
}

/// The level outcome of embedding: the host's own level and one level
/// per slot, reported as a vector (#18744 acceptance criterion 4).
///
/// Embedding is containment, not composition of effects: the host never
/// acquires a slot's input classes, so no union is taken. The vector
/// preserves each side's certification separately — an uncertified slot
/// does not taint the host's level, and a certified host does not
/// certify a slot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmbedLevels {
    /// The host app's own level.
    pub host: AppLevel,
    /// One level per embedded slot, in slot order.
    pub slots: Vec<AppLevel>,
}

impl EmbedLevels {
    /// Display ranks as a vector: the host's rank first, then one rank
    /// per slot, in slot order. An uncertified side contributes `None`,
    /// which ranks above every certified level.
    #[must_use]
    pub fn rank_vector(&self) -> Vec<Option<u8>> {
        std::iter::once(self.host.rank())
            .chain(self.slots.iter().map(AppLevel::rank))
            .collect()
    }

    /// Whether every side — host and every slot — is certified.
    #[must_use]
    pub fn all_certified(&self) -> bool {
        self.host.certified && self.slots.iter().all(|slot| slot.certified)
    }
}

/// Report the levels of an embed: the host's own level plus one level
/// per slot, as a vector. No union is taken; see [`EmbedLevels`].
#[must_use]
pub fn embed_levels(host: AppLevel, slots: Vec<AppLevel>) -> EmbedLevels {
    EmbedLevels { host, slots }
}

/// Report the level of an integration: the union of the two levels
/// (#18744 acceptance criterion 4). Certified only if both sides are.
#[must_use]
pub fn integrate_levels(a: &AppLevel, b: &AppLevel) -> AppLevel {
    a.union(b)
}

/// The level outcome of embedding apps in a host (#18744, criterion
/// 4): the host's own level and one level per slot, reported as a
/// vector. Embedding keeps the parts separate — nothing is folded
/// across the boundary, so a fetching slot does not raise the host's
/// level and a pure host does not launder a gathering slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmbedLevelReport {
    /// The host's own level, exactly as derived for the host alone.
    pub host: AppLevel,
    /// One level per embedded slot, in slot order.
    pub slots: Vec<AppLevel>,
}

impl EmbedLevelReport {
    /// Whether every part is certified: the host and every slot. An
    /// uncertified part is reported as-is in the vector; this is the
    /// roll-up a caller checks before trusting any part's level.
    #[must_use]
    pub fn is_certified(&self) -> bool {
        self.host.certified && self.slots.iter().all(|slot| slot.certified)
    }
}

/// Report the levels of an embed composition: `host` and each of
/// `slots`, verbatim and in order.
#[must_use]
pub fn embed_levels(host: AppLevel, slots: Vec<AppLevel>) -> EmbedLevelReport {
    EmbedLevelReport { host, slots }
}

/// Report the level of an integrate composition (#18744, criterion
/// 4): the union of the parts' levels. The integrated app needs every
/// input class any part needs and has outward effects if any part
/// does; an uncertified part makes the union uncertified. Integrating
/// no parts is the pure level.
#[must_use]
pub fn integrate_levels(parts: &[AppLevel]) -> AppLevel {
    parts
        .iter()
        .fold(AppLevel::pure(), |level, part| level.union(part))
}

/// Wire reason code for a declared level that does not cover the level
/// derived from the app's code.
pub const DECLARED_LEVEL_UNCOVERED: &str = "declared_level_uncovered";

/// The level an app declares for itself, as written in its manifest:
///
/// ```toml
/// [level]
/// classes = ["journal", "external_captures"]
/// outward = true
/// ```
///
/// Omitted fields declare nothing: an empty table declares level 0 with
/// no outward effects.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "snake_case", deny_unknown_fields)]
pub struct DeclaredLevel {
    /// The input classes the app says a fresh re-run needs.
    pub classes: BTreeSet<InputClass>,
    /// Whether the app says it has outward effects.
    pub outward: bool,
}

impl DeclaredLevel {
    /// The declaration as a level. A declaration is a claim, not a scan,
    /// so it is always certified; coverage checks the scan's side.
    #[must_use]
    pub fn as_level(&self) -> AppLevel {
        AppLevel {
            classes: self.classes.clone(),
            outward: self.outward,
            certified: true,
        }
    }
}

/// Why a declared level does not cover the derived one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LevelRefusal {
    /// Always [`DECLARED_LEVEL_UNCOVERED`].
    pub code: &'static str,
    /// The derived level rests on an uncertified scan or an unknown
    /// capability, so no declaration can cover it.
    pub uncertified: bool,
    /// Derived input classes the declaration omits.
    pub missing: BTreeSet<InputClass>,
    /// The app has outward effects the declaration does not admit.
    pub missing_outward: bool,
}

impl std::fmt::Display for LevelRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:", self.code)?;
        if self.uncertified {
            write!(f, " the level derived from the code is uncertified")?;
        }
        if !self.missing.is_empty() {
            let names: Vec<String> = self
                .missing
                .iter()
                .map(|class| {
                    serde_json::to_value(class)
                        .ok()
                        .and_then(|value| value.as_str().map(str::to_owned))
                        .unwrap_or_default()
                })
                .collect();
            write!(f, " undeclared input classes [{}]", names.join(", "))?;
        }
        if self.missing_outward {
            write!(f, " undeclared outward effects")?;
        }
        Ok(())
    }
}

impl std::error::Error for LevelRefusal {}

/// Check that `declared` covers `derived`, naming what it omits.
///
/// # Errors
///
/// A [`LevelRefusal`] when the derived level is uncertified, has an input
/// class the declaration omits, or has outward effects the declaration
/// does not admit. Ranks are never compared.
pub fn check_declared(declared: &DeclaredLevel, derived: &AppLevel) -> Result<(), LevelRefusal> {
    if declared.as_level().covers(derived) {
        return Ok(());
    }
    Err(LevelRefusal {
        code: DECLARED_LEVEL_UNCOVERED,
        uncertified: !derived.certified,
        missing: derived
            .classes
            .difference(&declared.classes)
            .copied()
            .collect(),
        missing_outward: derived.outward && !declared.outward,
    })
}

/// Derive an app's level from its used-capability record.
///
/// A name absent from `registry`, a name with no source, or the
/// `<unknown>` usage key clears certification, as does an uncertified
/// scan. A pure name adds nothing.
#[must_use]
pub fn derive_level(used: &UsedCaps, registry: &ProviderRegistry) -> AppLevel {
    let mut level = AppLevel {
        certified: used.certified(),
        ..AppLevel::pure()
    };
    for name in used.used() {
        if name == UNKNOWN_CAP_USAGE_KEY || registry.get(name).is_none() {
            level.certified = false;
            continue;
        }
        let source = source_of(name);
        match source {
            CapSource::Unknown => level.certified = false,
            CapSource::Outward => level.outward = true,
            _ => {}
        }
        if let Some(class) = source.input_class() {
            level.classes.insert(class);
        }
    }
    level
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::world_caps::{
        CLIENT_CATALOG_ENTRIES, PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY, PurityClass,
    };

    fn used(names: &[&str], certified: bool) -> UsedCaps {
        UsedCaps::new(
            names.iter().map(|name| (*name).to_owned()).collect(),
            certified,
            BTreeSet::from(["main.program".to_owned()]),
            false,
            BTreeSet::new(),
        )
        .unwrap()
    }

    fn level(classes: &[InputClass], outward: bool) -> AppLevel {
        AppLevel {
            classes: classes.iter().copied().collect(),
            outward,
            certified: true,
        }
    }

    #[test]
    fn every_provider_has_a_source_in_step_with_its_purity() {
        for entry in PRODUCTION_CATALOG_ENTRIES
            .iter()
            .chain(CLIENT_CATALOG_ENTRIES.iter())
        {
            let source = source_of(entry.name);
            assert_ne!(source, CapSource::Unknown, "{} has no source", entry.name);
            assert_eq!(
                source == CapSource::Pure,
                matches!(
                    PROVIDER_REGISTRY.purity_for_name(entry.name),
                    PurityClass::Pure
                ),
                "{}: source {source:?} disagrees with its purity",
                entry.name
            );
        }
        assert_eq!(source_of("*"), CapSource::Unknown);
        assert_eq!(source_of(UNKNOWN_CAP_USAGE_KEY), CapSource::Unknown);
    }

    #[test]
    fn a_certified_scan_of_pure_names_is_level_zero() {
        let derived = derive_level(&used(&["RocJson", "Screen"], true), &PROVIDER_REGISTRY);
        assert_eq!(derived, AppLevel::pure());
        assert_eq!(derived.rank(), Some(0));
    }

    #[test]
    fn each_source_adds_its_class() {
        let cases: [(&str, Option<InputClass>, bool); 5] = [
            ("kv.get", Some(InputClass::Journal), false),
            ("loc.position", Some(InputClass::ExternalCaptures), false),
            ("http.fetch", Some(InputClass::ExternalCaptures), false),
            ("ipc.call", Some(InputClass::PhaseRecords), false),
            ("notify", None, true),
        ];
        for (name, class, outward) in cases {
            let derived = derive_level(&used(&[name], true), &PROVIDER_REGISTRY);
            assert_eq!(derived.classes, class.into_iter().collect(), "{name}");
            assert_eq!(derived.outward, outward, "{name}");
            assert!(derived.certified, "{name}");
        }
    }

    #[test]
    fn ambient_reads_split_by_source() {
        // Both are AmbientRead in the purity table; only the source tells
        // the journal-reproducible read from the captured observation.
        let world = derive_level(&used(&["kv.get"], true), &PROVIDER_REGISTRY);
        let device = derive_level(&used(&["loc.position"], true), &PROVIDER_REGISTRY);
        assert_eq!(world.rank(), Some(2));
        assert_eq!(device.rank(), Some(4));
    }

    #[test]
    fn an_uncertified_scan_has_no_rank_and_is_never_covered() {
        let derived = derive_level(
            &used(&["kv.get", UNKNOWN_CAP_USAGE_KEY], false),
            &PROVIDER_REGISTRY,
        );
        assert!(!derived.certified);
        assert_eq!(derived.rank(), None);
        let everything = level(
            &[
                InputClass::Declared,
                InputClass::Journal,
                InputClass::GraphSnapshot,
                InputClass::ExternalCaptures,
                InputClass::PhaseRecords,
            ],
            true,
        );
        assert!(!everything.covers(&derived));
    }

    #[test]
    fn a_name_outside_the_registry_clears_certification() {
        let empty = ProviderRegistry::new(&[]);
        let derived = derive_level(&used(&["kv.get"], true), &empty);
        assert!(!derived.certified);
    }

    #[test]
    fn coverage_compares_classes_not_ranks() {
        // A graph-and-fetch app ranks 4, and so does a fetch-only
        // declaration, but the declaration omits the graph snapshot.
        let derived = level(
            &[InputClass::GraphSnapshot, InputClass::ExternalCaptures],
            false,
        );
        let fetch_only = level(&[InputClass::ExternalCaptures], false);
        assert_eq!(derived.rank(), fetch_only.rank());
        assert!(!fetch_only.covers(&derived));
        let both = level(
            &[InputClass::GraphSnapshot, InputClass::ExternalCaptures],
            false,
        );
        assert!(both.covers(&derived));
    }

    #[test]
    fn coverage_requires_a_declared_outward_effect() {
        let derived = level(&[InputClass::Journal], true);
        assert!(!level(&[InputClass::Journal], false).covers(&derived));
        assert!(level(&[InputClass::Journal], true).covers(&derived));
    }

    #[test]
    fn embed_reports_the_host_and_each_slot_verbatim() {
        // Oracle (criterion 4): the embed outcome is a vector — the
        // host's own level and one level per slot, unfolded. A
        // fetching slot does not raise the host, and a pure host does
        // not lower the slot.
        let host = level(&[InputClass::Journal], false);
        let slots = vec![
            AppLevel::pure(),
            level(&[InputClass::ExternalCaptures], true),
        ];
        let report = embed_levels(host.clone(), slots.clone());
        assert_eq!(report.host, host);
        assert_eq!(report.slots, slots);
        assert_eq!(report.host.rank(), Some(2));
        assert_eq!(report.slots[1].rank(), Some(4));
        assert!(report.is_certified());

        // An uncertified slot is reported as-is and poisons only the
        // roll-up, not the other parts' levels.
        let uncertified = AppLevel {
            certified: false,
            ..level(&[InputClass::Journal], false)
        };
        let report = embed_levels(AppLevel::pure(), vec![uncertified]);
        assert!(!report.is_certified());
        assert_eq!(report.host, AppLevel::pure());
        assert!(!report.slots[0].certified);
    }

    #[test]
    fn integrate_reports_the_union() {
        // Oracle (criterion 4): the integrate outcome is the union —
        // every class any part needs, outward if any part is outward,
        // certified only if every part is.
        let parts = [
            level(&[InputClass::Journal], false),
            level(&[InputClass::ExternalCaptures], true),
            AppLevel::pure(),
        ];
        let integrated = integrate_levels(&parts);
        assert_eq!(
            integrated,
            level(
                &[InputClass::Journal, InputClass::ExternalCaptures],
                true
            )
        );
        assert_eq!(integrate_levels(&[]), AppLevel::pure());
        let uncertified = AppLevel {
            certified: false,
            ..AppLevel::pure()
        };
        assert!(!integrate_levels(&[AppLevel::pure(), uncertified]).certified);
    }

    #[test]
    fn a_declaration_parses_from_toml_and_rejects_unknown_keys() {
        let declared: DeclaredLevel =
            toml::from_str("classes = [\"journal\", \"external_captures\"]\noutward = true")
                .unwrap();
        assert_eq!(
            declared.classes,
            BTreeSet::from([InputClass::Journal, InputClass::ExternalCaptures])
        );
        assert!(declared.outward);
        assert_eq!(
            toml::from_str::<DeclaredLevel>("").unwrap(),
            DeclaredLevel::default()
        );
        assert!(toml::from_str::<DeclaredLevel>("rank = 4").is_err());
        assert!(toml::from_str::<DeclaredLevel>("classes = [\"network\"]").is_err());
    }

    #[test]
    fn check_declared_names_what_is_missing() {
        let derived = derive_level(
            &used(&["kv.get", "http.fetch", "notify"], true),
            &PROVIDER_REGISTRY,
        );
        let declared = DeclaredLevel {
            classes: BTreeSet::from([InputClass::Journal]),
            outward: false,
        };
        let refusal = check_declared(&declared, &derived).unwrap_err();
        assert_eq!(refusal.code, DECLARED_LEVEL_UNCOVERED);
        assert!(!refusal.uncertified);
        assert_eq!(
            refusal.missing,
            BTreeSet::from([InputClass::ExternalCaptures])
        );
        assert!(refusal.missing_outward);
        assert_eq!(
            refusal.to_string(),
            "declared_level_uncovered: undeclared input classes [external_captures] undeclared outward effects"
        );
        let full = DeclaredLevel {
            classes: BTreeSet::from([InputClass::Journal, InputClass::ExternalCaptures]),
            outward: true,
        };
        assert_eq!(check_declared(&full, &derived), Ok(()));
    }

    #[test]
    fn check_declared_refuses_an_uncertified_derivation() {
        let derived = derive_level(&used(&[UNKNOWN_CAP_USAGE_KEY], false), &PROVIDER_REGISTRY);
        let refusal = check_declared(&DeclaredLevel::default(), &derived).unwrap_err();
        assert!(refusal.uncertified);
        assert!(refusal.missing.is_empty());
    }

    #[test]
    fn embed_reports_the_host_and_per_slot_levels_as_a_vector() {
        let host = level(&[InputClass::Journal], false);
        let pure_slot = AppLevel::pure();
        let fetching_slot = level(&[InputClass::ExternalCaptures], true);
        let report = embed_levels(host.clone(), vec![pure_slot, fetching_slot]);
        // The host keeps its own level; no slot class leaks into it.
        assert_eq!(report.host, host);
        assert_eq!(report.slots.len(), 2);
        assert_eq!(report.rank_vector(), vec![Some(2), Some(0), Some(4)]);
        assert!(report.all_certified());
    }

    #[test]
    fn embed_keeps_an_uncertified_slot_separate_from_the_host() {
        let host = level(&[InputClass::Journal], false);
        let uncertified_slot = AppLevel {
            certified: false,
            ..AppLevel::pure()
        };
        let report = embed_levels(host, vec![uncertified_slot]);
        assert!(report.host.certified);
        assert!(!report.all_certified());
        assert_eq!(report.rank_vector(), vec![Some(2), None]);
    }

    #[test]
    fn integrate_reports_the_union_level() {
        let a = level(&[InputClass::GraphSnapshot], false);
        let b = level(&[InputClass::ExternalCaptures], true);
        let report = integrate_levels(&a, &b);
        assert_eq!(
            report.classes,
            BTreeSet::from([InputClass::GraphSnapshot, InputClass::ExternalCaptures])
        );
        assert!(report.outward);
        assert_eq!(report.rank(), Some(4));
    }

    #[test]
    fn integration_is_the_union() {
        let graph = level(&[InputClass::GraphSnapshot], false);
        let fetch = level(&[InputClass::ExternalCaptures], true);
        let merged = graph.union(&fetch);
        assert_eq!(
            merged.classes,
            BTreeSet::from([InputClass::GraphSnapshot, InputClass::ExternalCaptures])
        );
        assert!(merged.outward);
        assert!(merged.covers(&graph) && merged.covers(&fetch));
        let uncertified = AppLevel {
            certified: false,
            ..AppLevel::pure()
        };
        assert!(!graph.union(&uncertified).certified);
    }
}
