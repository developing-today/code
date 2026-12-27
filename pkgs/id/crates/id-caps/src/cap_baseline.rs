//! The capability-change comparison (#5999 §6) and the accepted
//! baseline a client keeps per world (#5959 §1, §5) — the first
//! implementation slice of #12921.
//!
//! [`crate::cap_class`] is the vocabulary: class ids, the shipped
//! table, fail-closed resolution. This module is the comparison that
//! consumes it, exactly as #5999 §6 specifies:
//!
//! ```text
//! classes(S)   = { table(n).class : n ∈ S }          // unknown names → `unknown`
//! messages(S)  = maximal( classes(S) \ {cap.none} )  // maximal under ≼
//! N            = messages(requested ∪ platform_bound)
//! trigger      = ∃ c ∈ N : ¬(∃ b ∈ B : c ≼ b)
//! new_classes  = { c ∈ N : ¬(∃ b ∈ B : c ≼ b) }      // exactly what the notice names
//! ```
//!
//! The comparison is a pure function of `(B, N, ≼, table_version)` —
//! no clocks, no history, no heuristics (#5999 §6, "Givens"). The
//! property tests below name #5999 §7's invariants as their oracle.
//!
//! The baseline record is #5959 §1's JSON shape, and its only
//! mutators are the paths of #5959 §5: explicit remember and
//! first-connect decisions (`accept`), an invite pin, automatic
//! narrowing, grant-page edits, and — while client YOLO is on —
//! `yolo-auto-accept`. Each mutation appends to the record's history
//! with the message set it produced. Nothing else changes a
//! baseline: not connecting by itself, not a server or admin action,
//! not a world update by itself, not the passage of time (§5).
//!
//! Scope of this slice: the comparison, the baseline record, and
//! the in-memory [`BaselineStore`] the connect stage persists with
//! the user's other ID state (beside #5960's remembered grants). The
//! connect pipeline stage (#5959 §2) and the notice surface (§3–§4)
//! are the follow-on slices of #12921; they consume this module.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::cap_class::{
    CLASS_FS_READ_ARBITRARY, CLASS_FS_SANDBOX, CLASS_NET_OUT, CLASS_NONE, resolve_cap_class,
};
use crate::world_caps::ProviderRegistry;

/// The subsumption order of #5999 §3.1: `class_subsumed_by(c, b)` is
/// `c ≼ b` — accepting `b` means accepting `c`.
///
/// The declared facts, and nothing else: every class subsumes
/// itself; `cap.none` is subsumed by everything; `fs.sandbox ≼
/// fs.read.arbitrary`; a reserved per-host class `net.host.<name> ≼
/// net.out`. Collapse is never inferred from a shared prefix, a
/// shared scope, or a shared provider kind (§3.1), so in particular
/// `chat.read` and `chat.write` are incomparable, and `unknown` is
/// subsumed by nothing but itself — it triggers whenever it is new
/// (invariant 4).
#[must_use]
pub fn class_subsumed_by(class: &str, by: &str) -> bool {
    class == by
        || class == CLASS_NONE
        || (class == CLASS_FS_SANDBOX && by == CLASS_FS_READ_ARBITRARY)
        || (by == CLASS_NET_OUT && class.starts_with("net.host."))
}

/// A message set: the collapsed, user-meaningful face of a declared
/// capability set (#5999 §3.2 rule 5). Normalized at construction —
/// class ids resolved fail-closed against the shipped table
/// (#5999 §2.4), `cap.none` dropped, and only the maximal classes
/// under `≼` kept — so two declared sets with the same message set
/// are indistinguishable to the comparison, by construction, not by
/// an extra equality rule.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MessageSet {
    classes: BTreeSet<String>,
}

impl MessageSet {
    /// Build a message set from class ids (the `messages(S)` of
    /// #5999 §6, over already-resolved classes). An id the shipped
    /// table does not know resolves to `unknown`, fail-closed
    /// (§2.4): it is subsumed by nothing, so it triggers whenever it
    /// is new.
    #[must_use]
    pub fn from_classes<I, S>(classes: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut resolved: BTreeSet<String> = classes
            .into_iter()
            .map(|id| resolve_cap_class(id.as_ref()).id.to_string())
            .collect();
        resolved.remove(CLASS_NONE);
        let mut maximal = BTreeSet::new();
        for class in &resolved {
            let covered = resolved
                .iter()
                .any(|other| other != class && class_subsumed_by(class, other));
            if !covered {
                maximal.insert(class.clone());
            }
        }
        Self { classes: maximal }
    }

    /// Build the message set of a declared capability-name set:
    /// `messages(names)` with each name's class read from the
    /// registry (#5999 §6's `classes(S)`). An unregistered name
    /// resolves to the `unknown` class, fail-closed (§2.4). The
    /// connect stage passes `requested ∪ platform_bound` here
    /// (#5959 §1); the used set is never an input (§5 of #5999).
    #[must_use]
    pub fn from_names<'a, I>(names: I, registry: &ProviderRegistry) -> Self
    where
        I: IntoIterator<Item = &'a str>,
    {
        Self::from_classes(
            names
                .into_iter()
                .map(|name| registry.class_for_name(name).id),
        )
    }

    /// Whether this set covers `other`: every class of `other` is
    /// subsumed by some class of this set (`∀ c ∈ other, ∃ b ∈
    /// self : c ≼ b`). Coverage is the silent direction of the
    /// comparison (#5999 §4 rule 2).
    #[must_use]
    pub fn covers(&self, other: &Self) -> bool {
        other
            .classes
            .iter()
            .all(|class| self.classes.iter().any(|b| class_subsumed_by(class, b)))
    }

    /// Whether the set holds no class.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.classes.is_empty()
    }

    /// The number of classes in the set.
    #[must_use]
    pub fn len(&self) -> usize {
        self.classes.len()
    }

    /// Whether the set holds `class` (an exact class id; the set is
    /// normalized, so a subsumed class is not "in" it).
    #[must_use]
    pub fn contains(&self, class: &str) -> bool {
        self.classes.contains(class)
    }

    /// The class ids, in ascending order.
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.classes.iter().map(String::as_str)
    }

    /// The class ids as an owned vector, in ascending order — the
    /// `message_set` array of #5959 §1's record.
    #[must_use]
    pub fn to_vec(&self) -> Vec<String> {
        self.classes.iter().cloned().collect()
    }
}

impl Serialize for MessageSet {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.to_vec().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for MessageSet {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // Re-normalized on read, so a stored set that a newer table
        // would resolve differently fails closed (toward `unknown`
        // and a prompt), never silently narrower (#5999 §7.9/§7.10).
        Ok(Self::from_classes(Vec::<String>::deserialize(
            deserializer,
        )?))
    }
}

/// The verdict of comparing a computed message set `N` against the
/// accepted baseline `B` (#5999 §6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comparison {
    /// The classes of `N` no baseline class covers — exactly what
    /// the notice names, one plain-language line per class (#5999
    /// §6). Empty means silent.
    pub new_classes: Vec<String>,
}

impl Comparison {
    /// Whether the comparison triggers the capability-change
    /// notice: some class of `N` is covered by nothing in `B`.
    #[must_use]
    pub fn triggered(&self) -> bool {
        !self.new_classes.is_empty()
    }
}

/// Compare `new` against `baseline` (#5999 §6). Rule 1 of §4 is the
/// whole trigger; rules 2–9 are the exclusions this function encodes
/// by construction — a shrink, a no-change, a sideways move within
/// accepted classes, and a messageless addition are all silent
/// because their classes are covered or absent.
#[must_use]
pub fn compare(baseline: &MessageSet, new: &MessageSet) -> Comparison {
    let new_classes = new
        .classes
        .iter()
        .filter(|class| !baseline.classes.iter().any(|b| class_subsumed_by(class, b)))
        .cloned()
        .collect();
    Comparison { new_classes }
}

/// The baseline key of #5959 §1 / #5999 §4.2:
/// `H(world_id ‖ release_identity ‖ message_set ‖ table_version)`,
/// with `H` = blake3 (the hash `release_identity` itself is
/// expressed in), over the components separated by `\n`, the message
/// set as its class ids in ascending order joined by `,`. Class ids
/// are dotted tokens containing neither separator, so the encoding
/// is unambiguous.
#[must_use]
pub fn baseline_key(
    world_id: &str,
    release_identity: &str,
    message_set: &MessageSet,
    table_version: u32,
) -> String {
    let material = format!(
        "{world_id}\n{release_identity}\n{}\n{table_version}",
        message_set.iter().collect::<Vec<_>>().join(",")
    );
    blake3::hash(material.as_bytes()).to_hex().to_string()
}

/// How a baseline came to hold the message set a history entry
/// records — the mutation paths of #5959 §5.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BaselineEventKind {
    /// Explicit remember on a notice, or a first-connect decision
    /// (#5959 §5 paths 1–2) — the only paths that raise a baseline,
    /// and always an explicit act.
    Accept,
    /// Automatic narrowing on a covered, strictly smaller reconnect
    /// (§5 path 4).
    Narrow,
    /// Seeded by an invite's capability pin (§5 path 3, §7).
    Pin,
    /// A grant-page edit removed a class (§5 path 5).
    GrantPageEdit,
    /// Recorded under client YOLO: the comparison still ran and the
    /// set was auto-accepted (§5, YOLO paragraph).
    YoloAutoAccept,
}

/// One entry in a baseline's history (#5959 §1): when a mutation
/// happened, which of the §5 paths it was, and the message set it
/// left behind. `at` is the caller's timestamp — this module reads
/// no clocks (#5999 §6: the comparison is a pure function of its
/// inputs).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaselineEvent {
    /// Caller-supplied timestamp of the mutation.
    pub at: String,
    /// Which §5 path produced this entry.
    pub kind: BaselineEventKind,
    /// The baseline's message set immediately after the mutation.
    pub message_set: Vec<String>,
}

/// The accepted baseline for one world (#5959 §1): a client-side
/// record, stored with the user's other ID state and following the
/// user across devices — never per device fingerprint, and never
/// server-held (a server that stores the baseline can also rewrite
/// it, #5999 §4.2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapBaseline {
    /// The world instance id.
    pub world_id: String,
    /// The capability model's content-addressed release identity
    /// (blake3 hex) the baseline was last recorded against.
    pub release_identity: String,
    /// The accepted message set `B`.
    pub message_set: MessageSet,
    /// The class-table version `B` was computed under.
    pub table_version: u32,
    /// `H(world_id ‖ release_identity ‖ message_set ‖
    /// table_version)` — recomputed by every mutation, so a record
    /// whose key does not match its fields was not written by these
    /// mutators ([`CapBaseline::key_is_current`]).
    pub baseline_key: String,
    /// Every mutation, oldest first (#5959 §1).
    pub history: Vec<BaselineEvent>,
}

impl CapBaseline {
    /// Establish a baseline from an explicit accept: a first
    /// connect's decisions (#5959 §5 path 2) or "connect and
    /// remember this set" (§5 path 1). One of only two constructors;
    /// every later change goes through the mutators below so the
    /// history stays complete.
    #[must_use]
    pub fn accept(
        world_id: impl Into<String>,
        release_identity: impl Into<String>,
        message_set: MessageSet,
        table_version: u32,
        at: impl Into<String>,
    ) -> Self {
        let mut baseline = Self {
            world_id: world_id.into(),
            release_identity: release_identity.into(),
            message_set,
            table_version,
            baseline_key: String::new(),
            history: Vec::new(),
        };
        baseline.refresh_key();
        baseline.push_history(BaselineEventKind::Accept, at.into());
        baseline
    }

    /// Seed a baseline from an invite's capability pin (#5959 §7):
    /// the redeeming client computed the pinned set `P`, found the
    /// set `N` it would actually join covered by `P`, and seeds
    /// `B := P` narrowed to `N` — which is `N` itself, recorded
    /// against the release actually joined. The caller performs the
    /// coverage check (with [`compare`]) and presents the notice
    /// instead when `N` is not covered; a pin never widens anything
    /// (§7 step 3), so this constructor takes the narrowed set, not
    /// `P`.
    #[must_use]
    pub fn from_pin(
        world_id: impl Into<String>,
        release_identity: impl Into<String>,
        narrowed_set: MessageSet,
        table_version: u32,
        at: impl Into<String>,
    ) -> Self {
        let mut baseline =
            Self::accept(world_id, release_identity, narrowed_set, table_version, at);
        if let Some(first) = baseline.history.first_mut() {
            first.kind = BaselineEventKind::Pin;
        }
        baseline
    }

    /// "Connect and remember this set" on a notice (#5959 §4):
    /// `B := N`, the only notice path that raises the baseline,
    /// always an explicit act. `message_set` is `N` minus any
    /// per-class denials the user made (§4: a denied class was
    /// never accepted, so it prompts again next time the world
    /// still requests it).
    pub fn remember(
        &mut self,
        release_identity: impl Into<String>,
        message_set: MessageSet,
        table_version: u32,
        at: impl Into<String>,
    ) {
        self.release_identity = release_identity.into();
        self.message_set = message_set;
        self.table_version = table_version;
        self.refresh_key();
        self.push_history(BaselineEventKind::Accept, at.into());
    }

    /// Automatic narrowing (#5959 §5 path 4): on a covered
    /// reconnect where `N` is strictly narrower than `B`'s
    /// coverage, `B := N`, with no prompt — a decrease is never an
    /// interruption (#5999 rule 2), and the narrowing is
    /// load-bearing, not bookkeeping: a class the world dropped
    /// cannot silently return later under the old acceptance.
    ///
    /// Returns `true` when the baseline narrowed. A set the current
    /// baseline does not cover is an expansion, never a narrowing:
    /// it changes nothing and returns `false` — the caller must run
    /// the notice path instead. An equal set is also a no-op.
    pub fn narrow(&mut self, new_set: &MessageSet, at: impl Into<String>) -> bool {
        if new_set == &self.message_set || !self.message_set.covers(new_set) {
            return false;
        }
        self.message_set = new_set.clone();
        self.refresh_key();
        self.push_history(BaselineEventKind::Narrow, at.into());
        true
    }

    /// A grant-page edit (#5959 §5 path 5): revoking a remembered
    /// grant removes the corresponding class from `B`; if the world
    /// later requests it again, it is new and prompts. Returns
    /// `true` when the class was present and removed.
    pub fn grant_page_remove(&mut self, class: &str, at: impl Into<String>) -> bool {
        let class = resolve_cap_class(class).id;
        if !self.message_set.classes.remove(class) {
            return false;
        }
        self.refresh_key();
        self.push_history(BaselineEventKind::GrantPageEdit, at.into());
        true
    }

    /// YOLO bookkeeping (#5959 §5, YOLO paragraph): while
    /// client-side YOLO is on, the trigger is suppressed — that is
    /// what YOLO means — but the comparison still runs and each
    /// connect records `B := N` with history kind
    /// `yolo-auto-accept`, so turning YOLO off never resurrects a
    /// stale baseline.
    pub fn yolo_auto_accept(
        &mut self,
        release_identity: impl Into<String>,
        message_set: MessageSet,
        table_version: u32,
        at: impl Into<String>,
    ) {
        self.release_identity = release_identity.into();
        self.message_set = message_set;
        self.table_version = table_version;
        self.refresh_key();
        self.push_history(BaselineEventKind::YoloAutoAccept, at.into());
    }

    /// The connect-stage short-circuit (#5959 §2 step 3): when the
    /// baseline's `release_identity` and `table_version` both match
    /// the current computation inputs, the verdict is the recorded
    /// one — silent, with no recompute and no prompt (invariant 8).
    #[must_use]
    pub fn matches_inputs(&self, release_identity: &str, table_version: u32) -> bool {
        self.release_identity == release_identity && self.table_version == table_version
    }

    /// Whether the stored `baseline_key` matches the record's
    /// current fields.
    #[must_use]
    pub fn key_is_current(&self) -> bool {
        self.baseline_key
            == baseline_key(
                &self.world_id,
                &self.release_identity,
                &self.message_set,
                self.table_version,
            )
    }

    fn refresh_key(&mut self) {
        self.baseline_key = baseline_key(
            &self.world_id,
            &self.release_identity,
            &self.message_set,
            self.table_version,
        );
    }

    fn push_history(&mut self, kind: BaselineEventKind, at: String) {
        self.history.push(BaselineEvent {
            at,
            kind,
            message_set: self.message_set.to_vec(),
        });
    }
}

/// The per-user collection of accepted baselines, keyed by world
/// id (#5959 §1, §8): the client baseline store. The connect stage
/// persists it with the user's ID state beside #5960's remembered
/// grants; the grant page lists baselines and their history next to
/// the grants they interact with (#5960 §5.1).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaselineStore {
    baselines: BTreeMap<String, CapBaseline>,
}

impl BaselineStore {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The baseline recorded for `world_id`, if any.
    #[must_use]
    pub fn get(&self, world_id: &str) -> Option<&CapBaseline> {
        self.baselines.get(world_id)
    }

    /// Insert a baseline, replacing any record for its world, and
    /// return the replaced record.
    pub fn upsert(&mut self, baseline: CapBaseline) -> Option<CapBaseline> {
        self.baselines.insert(baseline.world_id.clone(), baseline)
    }

    /// Drop the baseline for `world_id`, returning it if present.
    pub fn remove(&mut self, world_id: &str) -> Option<CapBaseline> {
        self.baselines.remove(world_id)
    }

    /// All baselines, in world-id order — the grant page's listing
    /// (#5959 §8).
    pub fn iter(&self) -> impl Iterator<Item = &CapBaseline> {
        self.baselines.values()
    }

    /// The number of worlds with a recorded baseline.
    #[must_use]
    pub fn len(&self) -> usize {
        self.baselines.len()
    }

    /// Whether no baseline is recorded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.baselines.is_empty()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::cap_class::{
        CAP_CLASS_TABLE_VERSION, CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_DEVICE_KEYBOARD,
        CLASS_DEVICE_LOCATION, CLASS_DEVICE_SCREEN, CLASS_UNKNOWN, CLASS_WORLD_PRESENCE,
    };
    use crate::world_caps::PROVIDER_REGISTRY;
    use proptest::prelude::*;

    fn set(classes: &[&str]) -> MessageSet {
        MessageSet::from_classes(classes.iter().copied())
    }

    // ---- §3.1: the subsumption facts, and nothing else ----

    #[test]
    fn subsumption_holds_exactly_the_declared_facts() {
        // Oracle: #5999 §3.1.
        assert!(class_subsumed_by(CLASS_CHAT_READ, CLASS_CHAT_READ));
        assert!(class_subsumed_by(CLASS_NONE, CLASS_CHAT_WRITE));
        assert!(class_subsumed_by(CLASS_FS_SANDBOX, CLASS_FS_READ_ARBITRARY));
        assert!(!class_subsumed_by(
            CLASS_FS_READ_ARBITRARY,
            CLASS_FS_SANDBOX
        ));
        assert!(class_subsumed_by("net.host.example", CLASS_NET_OUT));
        assert!(!class_subsumed_by(CLASS_NET_OUT, "net.host.example"));
        // Incomparable pairs: no collapse from a shared prefix.
        assert!(!class_subsumed_by(CLASS_CHAT_READ, CLASS_CHAT_WRITE));
        assert!(!class_subsumed_by(CLASS_CHAT_WRITE, CLASS_CHAT_READ));
        assert!(!class_subsumed_by(
            CLASS_DEVICE_KEYBOARD,
            CLASS_DEVICE_SCREEN
        ));
        assert!(!class_subsumed_by(CLASS_WORLD_PRESENCE, CLASS_CHAT_READ));
        // `unknown` is subsumed by nothing but itself (invariant 4).
        assert!(class_subsumed_by(CLASS_UNKNOWN, CLASS_UNKNOWN));
        assert!(!class_subsumed_by(CLASS_UNKNOWN, CLASS_FS_READ_ARBITRARY));
        assert!(!class_subsumed_by(CLASS_UNKNOWN, CLASS_NET_OUT));
    }

    // ---- §3.2 / §6: collapse into message sets ----

    #[test]
    fn message_set_collapses_within_a_class() {
        // Oracle: #5999 §3.2 rules 1 and 4 — membership within one
        // class is invisible; a baseline accepts classes, not names.
        let by_names = MessageSet::from_names(["loc.position", "loc.watch"], &PROVIDER_REGISTRY);
        assert_eq!(by_names, set(&[CLASS_DEVICE_LOCATION]));
        let swapped = MessageSet::from_names(["loc.watch"], &PROVIDER_REGISTRY);
        assert_eq!(by_names, swapped);
        let presence = MessageSet::from_names(["players", "players.list"], &PROVIDER_REGISTRY);
        assert_eq!(presence, set(&[CLASS_WORLD_PRESENCE]));
    }

    #[test]
    fn message_set_drops_messageless_and_keeps_only_maximal() {
        // Oracle: #5999 §3.2 rules 2, 3 and 5; §6's messages().
        let messageless = MessageSet::from_names(["time.now", "time.tick"], &PROVIDER_REGISTRY);
        assert!(messageless.is_empty());
        let mixed = set(&[CLASS_FS_SANDBOX, CLASS_FS_READ_ARBITRARY, CLASS_CHAT_READ]);
        assert_eq!(mixed, set(&[CLASS_FS_READ_ARBITRARY, CLASS_CHAT_READ]));
        assert_eq!(set(&[CLASS_NONE]), MessageSet::default());
    }

    #[test]
    fn unregistered_name_and_unknown_class_fail_closed() {
        // Oracle: #5999 §2.4 + invariant 4.
        let by_name = MessageSet::from_names(["no.such.provider"], &PROVIDER_REGISTRY);
        assert_eq!(by_name, set(&[CLASS_UNKNOWN]));
        assert_eq!(set(&["not.a.real.class"]), set(&[CLASS_UNKNOWN]));
    }

    // ---- §4 / §6: the trigger ----

    #[test]
    fn compare_names_exactly_the_uncovered_classes() {
        // Oracle: #5999 §6 — new_classes is exactly what the notice
        // names; rule 1 is the whole trigger.
        let baseline = set(&[CLASS_CHAT_WRITE]);
        let new = set(&[CLASS_CHAT_WRITE, CLASS_DEVICE_LOCATION]);
        let verdict = compare(&baseline, &new);
        assert!(verdict.triggered());
        assert_eq!(verdict.new_classes, [CLASS_DEVICE_LOCATION]);
        // A broader accepted class covers a narrower new one (§3.2
        // rule 2); the reverse triggers.
        assert!(!compare(&set(&[CLASS_FS_READ_ARBITRARY]), &set(&[CLASS_FS_SANDBOX])).triggered());
        let widening = compare(&set(&[CLASS_FS_SANDBOX]), &set(&[CLASS_FS_READ_ARBITRARY]));
        assert_eq!(widening.new_classes, [CLASS_FS_READ_ARBITRARY]);
        // Shrink and no-change are silent (§4 rules 2–3).
        assert!(!compare(&new, &baseline).triggered());
        assert!(!compare(&new, &new).triggered());
    }

    // ---- #5959 §1 / §5: the baseline record ----

    #[test]
    fn baseline_record_has_the_5959_json_shape() {
        // Oracle: #5959 §1's record, field for field.
        let baseline = CapBaseline::accept(
            "world-1",
            "release-a",
            set(&[CLASS_CHAT_WRITE, CLASS_DEVICE_LOCATION]),
            CAP_CLASS_TABLE_VERSION,
            "2026-11-23T00:00:00Z",
        );
        let value = serde_json::to_value(&baseline).unwrap();
        let object = value.as_object().unwrap();
        let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "baseline_key",
                "history",
                "message_set",
                "release_identity",
                "table_version",
                "world_id"
            ]
        );
        assert_eq!(
            object["message_set"],
            serde_json::json!(["chat.write", "device.location"])
        );
        let event = &object["history"][0];
        assert_eq!(event["kind"], "accept");
        assert_eq!(event["message_set"], object["message_set"]);
        // Round-trip: the record survives its own JSON unchanged.
        let restored: CapBaseline = serde_json::from_value(value).unwrap();
        assert_eq!(restored, baseline);
        assert!(baseline.key_is_current());
    }

    #[test]
    fn baseline_key_moves_with_every_component() {
        // Oracle: #5959 §1 / #5999 §4.2 — the key is over world,
        // release identity, message set and table version.
        let base = baseline_key("w", "r", &set(&[CLASS_CHAT_READ]), 1);
        assert_ne!(base, baseline_key("w2", "r", &set(&[CLASS_CHAT_READ]), 1));
        assert_ne!(base, baseline_key("w", "r2", &set(&[CLASS_CHAT_READ]), 1));
        assert_ne!(base, baseline_key("w", "r", &set(&[CLASS_CHAT_WRITE]), 1));
        assert_ne!(base, baseline_key("w", "r", &set(&[CLASS_CHAT_READ]), 2));
        // Set semantics: order and duplicates do not move the key.
        assert_eq!(
            base,
            baseline_key(
                "w",
                "r",
                &MessageSet::from_classes([CLASS_CHAT_READ, CLASS_CHAT_READ]),
                1
            )
        );
    }

    #[test]
    fn narrowing_is_automatic_and_never_an_expansion() {
        // Oracle: #5959 §5 path 4 + the decrease asymmetry.
        let mut baseline = CapBaseline::accept(
            "w",
            "r1",
            set(&[CLASS_FS_READ_ARBITRARY, CLASS_CHAT_READ]),
            1,
            "t0",
        );
        // Covered and strictly narrower: narrows, history records it.
        assert!(baseline.narrow(&set(&[CLASS_FS_SANDBOX, CLASS_CHAT_READ]), "t1"));
        assert_eq!(
            baseline.message_set,
            set(&[CLASS_FS_SANDBOX, CLASS_CHAT_READ])
        );
        assert_eq!(
            baseline.history.last().unwrap().kind,
            BaselineEventKind::Narrow
        );
        // The dropped breadth cannot silently return: it is new now.
        let verdict = compare(&baseline.message_set, &set(&[CLASS_FS_READ_ARBITRARY]));
        assert!(verdict.triggered());
        // An expansion is not a narrowing: nothing changes.
        let before = baseline.clone();
        assert!(!baseline.narrow(&set(&[CLASS_DEVICE_LOCATION]), "t2"));
        assert_eq!(baseline, before);
        // Equal is a no-op too.
        assert!(!baseline.narrow(&baseline.message_set.clone(), "t3"));
    }

    #[test]
    fn remember_pin_grant_edit_and_yolo_write_their_history_kinds() {
        // Oracle: #5959 §5 paths 1, 3, 5 and the YOLO paragraph;
        // §4's per-class denial composition.
        let mut baseline = CapBaseline::accept("w", "r1", set(&[CLASS_CHAT_READ]), 1, "t0");
        // Remember after denying device.location: B := N ∖ {denied}.
        baseline.remember("r2", set(&[CLASS_CHAT_READ, CLASS_CHAT_WRITE]), 1, "t1");
        assert_eq!(
            baseline.history.last().unwrap().kind,
            BaselineEventKind::Accept
        );
        let verdict = compare(&baseline.message_set, &set(&[CLASS_DEVICE_LOCATION]));
        assert_eq!(verdict.new_classes, [CLASS_DEVICE_LOCATION]);
        // Grant-page edit removes exactly that class.
        assert!(baseline.grant_page_remove(CLASS_CHAT_WRITE, "t2"));
        assert_eq!(
            baseline.history.last().unwrap().kind,
            BaselineEventKind::GrantPageEdit
        );
        assert!(!baseline.grant_page_remove(CLASS_CHAT_WRITE, "t3"));
        assert_eq!(baseline.history.len(), 3);
        // YOLO: B := N under the yolo-auto-accept kind.
        baseline.yolo_auto_accept("r3", set(&[CLASS_DEVICE_LOCATION]), 1, "t4");
        assert_eq!(
            baseline.history.last().unwrap().kind,
            BaselineEventKind::YoloAutoAccept
        );
        assert_eq!(baseline.message_set, set(&[CLASS_DEVICE_LOCATION]));
        assert!(baseline.key_is_current());
        // A pin seeds with kind `pin` and the narrowed set.
        let pinned = CapBaseline::from_pin("w", "r9", set(&[CLASS_CHAT_READ]), 1, "t0");
        assert_eq!(pinned.history[0].kind, BaselineEventKind::Pin);
        assert_eq!(pinned.message_set, set(&[CLASS_CHAT_READ]));
        // Short-circuit inputs (#5959 §2 step 3).
        assert!(pinned.matches_inputs("r9", 1));
        assert!(!pinned.matches_inputs("r9", 2));
        assert!(!pinned.matches_inputs("r8", 1));
    }

    #[test]
    fn store_keys_baselines_by_world() {
        let mut store = BaselineStore::new();
        assert!(store.is_empty());
        store.upsert(CapBaseline::accept(
            "w-b",
            "r",
            set(&[CLASS_CHAT_READ]),
            1,
            "t",
        ));
        store.upsert(CapBaseline::accept(
            "w-a",
            "r",
            set(&[CLASS_CHAT_READ]),
            1,
            "t",
        ));
        assert_eq!(store.len(), 2);
        let worlds: Vec<&str> = store.iter().map(|b| b.world_id.as_str()).collect();
        assert_eq!(worlds, ["w-a", "w-b"]);
        assert!(store.remove("w-a").is_some());
        assert!(store.get("w-a").is_none());
        // The store survives its own JSON round-trip.
        let restored: BaselineStore =
            serde_json::from_str(&serde_json::to_string(&store).unwrap()).unwrap();
        assert_eq!(restored, store);
    }

    // ---- Property tests: oracle is #5999 §7, invariants as named ----

    /// The class vocabulary the properties range over: every shipped
    /// class, one reserved per-host class, and one id no table knows
    /// (which must resolve to `unknown`).
    const VOCAB: &[&str] = &[
        CLASS_NONE,
        CLASS_WORLD_PRESENCE,
        CLASS_CHAT_READ,
        CLASS_CHAT_WRITE,
        "world.records",
        "world.schedule",
        CLASS_DEVICE_SCREEN,
        CLASS_DEVICE_KEYBOARD,
        CLASS_DEVICE_LOCATION,
        CLASS_FS_SANDBOX,
        CLASS_FS_READ_ARBITRARY,
        CLASS_NET_OUT,
        CLASS_UNKNOWN,
        "net.host.example",
        "unregistered.class",
    ];

    fn class_lists() -> impl Strategy<Value = (Vec<String>, Vec<String>)> {
        let pick = || proptest::sample::select(VOCAB).prop_map(ToString::to_string);
        (
            proptest::collection::vec(pick(), 0..=8),
            proptest::collection::vec(pick(), 0..=8),
        )
    }

    proptest! {
        /// Invariants 1 + 5: the verdict is a function of the two
        /// message sets alone — order, duplicates and spelling of
        /// the raw lists are irrelevant.
        #[test]
        fn prop_verdict_depends_only_on_the_message_sets(
            (b_raw, n_raw) in class_lists(),
        ) {
            let baseline = MessageSet::from_classes(b_raw.iter());
            let new = MessageSet::from_classes(n_raw.iter());
            let mut b_shuffled = b_raw.clone();
            b_shuffled.reverse();
            b_shuffled.extend(b_raw.iter().cloned());
            let mut n_shuffled = n_raw.clone();
            n_shuffled.reverse();
            n_shuffled.extend(n_raw.iter().cloned());
            prop_assert_eq!(&baseline, &MessageSet::from_classes(b_shuffled.iter()));
            prop_assert_eq!(&new, &MessageSet::from_classes(n_shuffled.iter()));
            prop_assert_eq!(
                compare(&baseline, &new),
                compare(
                    &MessageSet::from_classes(b_shuffled.iter()),
                    &MessageSet::from_classes(n_shuffled.iter()),
                )
            );
        }

        /// Invariant 2: accepting can only ever silence — if `B`
        /// covers `N` there is no trigger, and enlarging `B` never
        /// creates one.
        #[test]
        fn prop_accepting_only_silences((b_raw, n_raw) in class_lists()) {
            let baseline = MessageSet::from_classes(b_raw.iter());
            let new = MessageSet::from_classes(n_raw.iter());
            if baseline.covers(&new) {
                prop_assert!(!compare(&baseline, &new).triggered());
            }
            let verdict = compare(&baseline, &new);
            if verdict.triggered() {
                // Remembering exactly the named classes silences it.
                let mut accepted = b_raw.clone();
                accepted.extend(verdict.new_classes.iter().cloned());
                let widened = MessageSet::from_classes(accepted.iter());
                prop_assert!(!compare(&widened, &new).triggered());
            }
        }

        /// Invariant 3: never trigger on shrink — a raw subset of
        /// the accepted names is always silent.
        #[test]
        fn prop_never_trigger_on_shrink((b_raw, n_raw) in class_lists()) {
            let subset: Vec<String> = n_raw
                .iter()
                .filter(|name| b_raw.contains(name))
                .cloned()
                .collect();
            let baseline = MessageSet::from_classes(b_raw.iter());
            let new = MessageSet::from_classes(subset.iter());
            prop_assert!(!compare(&baseline, &new).triggered());
        }

        /// Invariant 4: fail-closed — a name whose class is
        /// `unknown` triggers whenever it is new, and is named.
        #[test]
        fn prop_unknown_triggers_when_new((b_raw, n_raw) in class_lists()) {
            let baseline = MessageSet::from_classes(b_raw.iter());
            let mut with_unknown = n_raw.clone();
            with_unknown.push("unregistered.class".to_string());
            let new = MessageSet::from_classes(with_unknown.iter());
            if !baseline.contains(CLASS_UNKNOWN) {
                let verdict = compare(&baseline, &new);
                prop_assert!(verdict.triggered());
                prop_assert!(verdict.new_classes.iter().any(|c| c == CLASS_UNKNOWN));
            }
        }

        /// Invariant 8: idempotent — comparing a state against
        /// itself is silent.
        #[test]
        fn prop_comparing_a_state_to_itself_is_silent((b_raw, _) in class_lists()) {
            let state = MessageSet::from_classes(b_raw.iter());
            prop_assert!(!compare(&state, &state).triggered());
            prop_assert!(state.covers(&state));
        }
    }

    #[test]
    fn table_change_may_only_shrink_silently() {
        // Oracle: #5999 invariant 9, in its concrete split form —
        // recomputing under a finer table: the narrower half of a
        // split is covered by the accepted broader class (silent),
        // while the broader class against an accepted narrower one
        // is new and triggers.
        assert!(!compare(&set(&[CLASS_FS_READ_ARBITRARY]), &set(&[CLASS_FS_SANDBOX])).triggered());
        assert!(compare(&set(&[CLASS_FS_SANDBOX]), &set(&[CLASS_FS_READ_ARBITRARY])).triggered());
    }
}
