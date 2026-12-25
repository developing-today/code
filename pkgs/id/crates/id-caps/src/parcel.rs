//! Parcels: capability domains inside a world (#21495, slice 1 of the
//! `#6015` design, `doc/2026-11-08_design_id6015.md`).
//!
//! A parcel is a named extent of a world plus a policy bundle. It is a
//! *domain*, not an asset: holding a parcel confers nothing by itself, it
//! is the scope at which a policy narrows what the world already allows.
//! This module is the pure model: the records, the checks that keep a
//! parcel map a tree of nested, non-overlapping extents, the lookup of the
//! parcels enclosing a room, and the design's §3 rule. Journaling, the
//! controlling writer set and the wiring into `authorize` belong to the
//! world runtime (the admission-lock work, #21488 slice 3b, waits on this).
//!
//! The rule, from the design's §3:
//!
//! > Effective authority at a point = world ceiling ∩ enclosing parcel
//! > policies (outermost to innermost) ∩ the actor's grant chain.
//!
//! Encoded here, not just stated:
//!
//! - **Attenuation only narrows.** Every layer is intersected with the
//!   layers above it. A parcel policy that names more than its enclosing
//!   domain allows is not an error: the extra is void and the narrower
//!   reading stands. [`Effective::void`] records what was dropped, for
//!   audit and authoring tools.
//! - **Bans dominate.** A ban at the world or at any enclosing parcel
//!   excludes the actor everywhere inside it; an inner domain cannot
//!   un-ban. An inner ban excludes locally even when an outer one admits.
//! - **Expiry composes by minimum** over the grant chain.
//! - **Extents nest and partition.** A child's rooms are a subset of its
//!   parent's, and siblings never share a room, so every room has exactly
//!   one chain of enclosing parcels.
//!
//! The extent is a set of room ids: the design leaves the encoding to the
//! first world type that ships parcels (§7.1), and the admission-lock
//! record already treats a room as a parcel whose extent is one room id.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::world_scopes::WorldScopes;

/// Longest parcel id, in bytes.
pub const MAX_PARCEL_ID_BYTES: usize = 64;
/// Longest room id, in bytes.
pub const MAX_ROOM_ID_BYTES: usize = 128;
/// Most parcels one world's map may hold.
pub const MAX_PARCELS: usize = 1024;
/// Most rooms one parcel's extent may name.
pub const MAX_ROOMS_PER_PARCEL: usize = 4096;
/// Longest asset class or script capability name, in bytes.
pub const MAX_NAME_BYTES: usize = 64;

fn id_charset_ok(id: &str) -> bool {
    id.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// True when `id` is a valid parcel id: `[A-Za-z0-9._-]{1,64}`.
#[must_use]
pub fn parcel_id_valid(id: &str) -> bool {
    (1..=MAX_PARCEL_ID_BYTES).contains(&id.len()) && id_charset_ok(id)
}

/// True when `id` is a valid room id: `[A-Za-z0-9._-]{1,128}`.
#[must_use]
pub fn room_id_valid(id: &str) -> bool {
    (1..=MAX_ROOM_ID_BYTES).contains(&id.len()) && id_charset_ok(id)
}

/// True when `key` is an account key as locks and bans name it: 64
/// lowercase hex digits.
#[must_use]
pub fn account_key_valid(key: &str) -> bool {
    key.len() == 64 && key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The writer-set purpose string that derives a parcel's control set:
/// `derive_set_id(world_author_key, control_purpose(world, parcel))`
/// (design §2). The set id is derived, never minted or registered.
#[must_use]
pub fn control_purpose(world_id: &str, parcel_id: &str) -> String {
    format!("parcel:{world_id}:{parcel_id}")
}

/// The domain reference admission locks use for a parcel
/// (`parcel:<id>`).
#[must_use]
pub fn domain_ref(parcel_id: &str) -> String {
    format!("parcel:{parcel_id}")
}

/// The domain reference for the world itself in [`Effective::banned_by`]
/// and [`Widening::domain`].
pub const WORLD_DOMAIN: &str = "world";

/// A parcel's policy bundle (design §2). Every field narrows; a field left
/// unset inherits the enclosing domain unchanged.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParcelPolicy {
    /// Participant scopes available inside the parcel (enter, chat,
    /// input, build, ...). `None` inherits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scopes: Option<WorldScopes>,
    /// Capability functions code running in or on the parcel may use, in
    /// the world-caps vocabulary. `None` inherits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script_caps: Option<BTreeSet<String>>,
    /// Asset classes that may be placed in the parcel. `None` inherits
    /// (and at the top means no class restriction).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_classes: Option<BTreeSet<String>>,
    /// Account keys banned from the parcel and everything inside it.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub banned: BTreeSet<String>,
}

/// One parcel record (design §2), as journaled world state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParcelRecord {
    /// The parcel's id inside its world.
    pub id: String,
    /// The enclosing parcel, or `None` for a top-level parcel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// The rooms the parcel covers.
    pub rooms: BTreeSet<String>,
    /// The parcel's rules.
    #[serde(default)]
    pub policy: ParcelPolicy,
}

/// Why a parcel map was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParcelError {
    /// More than [`MAX_PARCELS`] records.
    TooManyParcels,
    /// A parcel id is not `[A-Za-z0-9._-]{1,64}`.
    InvalidId(String),
    /// Two records share an id.
    DuplicateId(String),
    /// A parcel names a parent the map does not hold.
    UnknownParent {
        /// The parcel naming the parent.
        parcel: String,
        /// The missing parent.
        parent: String,
    },
    /// Following parents from this parcel returns to it.
    ParentCycle(String),
    /// A parcel covers no rooms, or more than [`MAX_ROOMS_PER_PARCEL`].
    BadExtentSize(String),
    /// A room id is not `[A-Za-z0-9._-]{1,128}`.
    InvalidRoom {
        /// The parcel naming the room.
        parcel: String,
        /// The invalid room id.
        room: String,
    },
    /// A child covers a room its parent does not.
    OutsideParent {
        /// The child parcel.
        parcel: String,
        /// The room outside its parent.
        room: String,
    },
    /// Two parcels with the same parent both cover a room.
    Overlap {
        /// The parcel that claimed the room first.
        first: String,
        /// The parcel that claimed it again.
        second: String,
        /// The shared room.
        room: String,
    },
    /// A ban names something that is not an account key.
    InvalidBan {
        /// The banning parcel.
        parcel: String,
        /// The invalid entry.
        key: String,
    },
    /// An asset class or script capability name is empty or too long.
    InvalidName {
        /// The parcel naming it.
        parcel: String,
        /// The invalid name.
        name: String,
    },
}

impl fmt::Display for ParcelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManyParcels => write!(f, "more than {MAX_PARCELS} parcels"),
            Self::InvalidId(id) => write!(f, "invalid parcel id {id:?}"),
            Self::DuplicateId(id) => write!(f, "parcel {id:?} appears twice"),
            Self::UnknownParent { parcel, parent } => {
                write!(f, "parcel {parcel:?} names unknown parent {parent:?}")
            }
            Self::ParentCycle(id) => write!(f, "parcel {id:?} is its own ancestor"),
            Self::BadExtentSize(id) => write!(
                f,
                "parcel {id:?} must cover 1 to {MAX_ROOMS_PER_PARCEL} rooms"
            ),
            Self::InvalidRoom { parcel, room } => {
                write!(f, "parcel {parcel:?} names invalid room {room:?}")
            }
            Self::OutsideParent { parcel, room } => {
                write!(
                    f,
                    "parcel {parcel:?} covers room {room:?} its parent does not"
                )
            }
            Self::Overlap {
                first,
                second,
                room,
            } => write!(
                f,
                "parcels {first:?} and {second:?} both cover room {room:?}"
            ),
            Self::InvalidBan { parcel, key } => {
                write!(
                    f,
                    "parcel {parcel:?} bans {key:?}, which is not an account key"
                )
            }
            Self::InvalidName { parcel, name } => {
                write!(
                    f,
                    "parcel {parcel:?} names invalid class or capability {name:?}"
                )
            }
        }
    }
}

impl std::error::Error for ParcelError {}

/// A world's parcels, checked to form a tree of nested extents in which
/// every room has at most one chain of enclosing parcels.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParcelMap {
    parcels: BTreeMap<String, ParcelRecord>,
    /// Room -> the innermost parcel covering it.
    innermost: BTreeMap<String, String>,
}

impl ParcelMap {
    /// Check `records` and build the map.
    ///
    /// # Errors
    /// The first [`ParcelError`] found; a refused map holds nothing.
    pub fn new(records: Vec<ParcelRecord>) -> Result<Self, ParcelError> {
        if records.len() > MAX_PARCELS {
            return Err(ParcelError::TooManyParcels);
        }
        let mut parcels = BTreeMap::new();
        for record in records {
            check_record(&record)?;
            if parcels.contains_key(&record.id) {
                return Err(ParcelError::DuplicateId(record.id));
            }
            parcels.insert(record.id.clone(), record);
        }
        for record in parcels.values() {
            let mut seen = 0usize;
            let mut cursor = record.parent.as_deref();
            while let Some(parent) = cursor {
                let Some(up) = parcels.get(parent) else {
                    return Err(ParcelError::UnknownParent {
                        parcel: record.id.clone(),
                        parent: parent.to_owned(),
                    });
                };
                if up.id == record.id || seen > parcels.len() {
                    return Err(ParcelError::ParentCycle(record.id.clone()));
                }
                seen += 1;
                cursor = up.parent.as_deref();
            }
            if let Some(parent) = &record.parent {
                let up = &parcels[parent];
                if let Some(room) = record.rooms.iter().find(|r| !up.rooms.contains(*r)) {
                    return Err(ParcelError::OutsideParent {
                        parcel: record.id.clone(),
                        room: room.clone(),
                    });
                }
            }
        }
        // Siblings partition: per parent, each room is claimed once.
        let mut claimed: BTreeMap<(Option<&str>, &str), &str> = BTreeMap::new();
        for record in parcels.values() {
            for room in &record.rooms {
                let slot = (record.parent.as_deref(), room.as_str());
                if let Some(first) = claimed.insert(slot, &record.id) {
                    return Err(ParcelError::Overlap {
                        first: first.to_owned(),
                        second: record.id.clone(),
                        room: room.clone(),
                    });
                }
            }
        }
        // The innermost parcel per room is the deepest one covering it;
        // nesting plus partition make it unique.
        let mut innermost: BTreeMap<String, (usize, String)> = BTreeMap::new();
        for record in parcels.values() {
            let depth = depth_of(&parcels, record);
            for room in &record.rooms {
                let entry = innermost
                    .entry(room.clone())
                    .or_insert_with(|| (depth, record.id.clone()));
                if depth > entry.0 {
                    *entry = (depth, record.id.clone());
                }
            }
        }
        Ok(Self {
            parcels,
            innermost: innermost.into_iter().map(|(r, (_, id))| (r, id)).collect(),
        })
    }

    /// The parcel with this id.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&ParcelRecord> {
        self.parcels.get(id)
    }

    /// How many parcels the map holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.parcels.len()
    }

    /// Whether the map holds no parcels (the world has no parcels and
    /// behaves exactly as an unparcelled world).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.parcels.is_empty()
    }

    /// The parcels enclosing `room`, outermost first. Empty when no
    /// parcel covers the room: it is governed by the world alone.
    #[must_use]
    pub fn chain(&self, room: &str) -> Vec<&ParcelRecord> {
        let mut chain = Vec::new();
        let mut cursor = self.innermost.get(room).map(String::as_str);
        while let Some(id) = cursor {
            let record = &self.parcels[id];
            chain.push(record);
            cursor = record.parent.as_deref();
        }
        chain.reverse();
        chain
    }
}

fn depth_of(parcels: &BTreeMap<String, ParcelRecord>, record: &ParcelRecord) -> usize {
    let mut depth = 0;
    let mut cursor = record.parent.as_deref();
    while let Some(id) = cursor {
        depth += 1;
        cursor = parcels[id].parent.as_deref();
    }
    depth
}

fn check_record(record: &ParcelRecord) -> Result<(), ParcelError> {
    let id = &record.id;
    if !parcel_id_valid(id) {
        return Err(ParcelError::InvalidId(id.clone()));
    }
    if let Some(parent) = &record.parent
        && !parcel_id_valid(parent)
    {
        return Err(ParcelError::InvalidId(parent.clone()));
    }
    if record.rooms.is_empty() || record.rooms.len() > MAX_ROOMS_PER_PARCEL {
        return Err(ParcelError::BadExtentSize(id.clone()));
    }
    if let Some(room) = record.rooms.iter().find(|r| !room_id_valid(r)) {
        return Err(ParcelError::InvalidRoom {
            parcel: id.clone(),
            room: room.clone(),
        });
    }
    if let Some(key) = record.policy.banned.iter().find(|k| !account_key_valid(k)) {
        return Err(ParcelError::InvalidBan {
            parcel: id.clone(),
            key: key.clone(),
        });
    }
    let names = record
        .policy
        .script_caps
        .iter()
        .flatten()
        .chain(record.policy.asset_classes.iter().flatten());
    for name in names {
        if name.is_empty() || name.len() > MAX_NAME_BYTES {
            return Err(ParcelError::InvalidName {
                parcel: id.clone(),
                name: name.clone(),
            });
        }
    }
    Ok(())
}

/// What the world grants before any parcel narrows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldLayer {
    /// The world's participant-scope ceiling.
    pub scopes: WorldScopes,
    /// The world's capability ceiling (known capabilities only, no `*`).
    pub script_caps: BTreeSet<String>,
    /// Account keys banned from the whole world.
    pub banned: BTreeSet<String>,
}

/// The actor's side of the rule: the effective scopes of their grant
/// chain and the expiries along it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActorGrant {
    /// The actor's account key (64 lowercase hex digits).
    pub key: String,
    /// The scopes the actor's capability chain carries, already
    /// intersected along the chain.
    pub scopes: WorldScopes,
    /// Expiry of every grant in the chain that has one, in ms.
    pub expiries_ms: Vec<u64>,
}

/// A layer that named more than its enclosing domain allowed. The extra
/// is void; the narrower reading stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Widening {
    /// The parcel whose policy widened (`parcel:<id>`).
    pub domain: String,
    /// Scope bits the policy named that the enclosing domain did not have.
    pub scopes: WorldScopes,
    /// Script capabilities named beyond the enclosing domain.
    pub script_caps: BTreeSet<String>,
    /// Asset classes named beyond the enclosing domain.
    pub asset_classes: BTreeSet<String>,
}

/// Effective authority of one actor in one room (design §3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Effective {
    /// Scopes the actor holds here. Empty when banned.
    pub scopes: WorldScopes,
    /// Capability functions code running here may use (the actor's grant
    /// does not narrow these; they are the domain's).
    pub script_caps: BTreeSet<String>,
    /// Asset classes that may be placed here; `None` is unrestricted.
    pub asset_classes: Option<BTreeSet<String>>,
    /// The outermost domain whose ban excludes the actor, if any.
    pub banned_by: Option<String>,
    /// The earliest expiry along the grant chain, if any.
    pub expires_at_ms: Option<u64>,
    /// Policies that tried to widen, outermost first.
    pub void: Vec<Widening>,
}

impl Effective {
    /// Whether the actor may do something that needs `required` here at
    /// `now_ms`: not banned, not expired, and every required bit held.
    #[must_use]
    pub fn allows(&self, required: WorldScopes, now_ms: u64) -> bool {
        self.banned_by.is_none()
            && self.expires_at_ms.is_none_or(|at| now_ms < at)
            && self.scopes.contains(required)
    }
}

fn scope_extra(named: WorldScopes, allowed: WorldScopes) -> WorldScopes {
    WorldScopes::from_bits(named.bits() & !allowed.bits()).unwrap_or(WorldScopes::EMPTY)
}

/// Effective authority for `actor` in `room` (design §3).
///
/// Checks are made against the room an operation *affects* (design §5): entry against the
/// destination, building against the target's room, a script against the
/// room it runs in.
#[must_use]
pub fn effective_at(
    map: &ParcelMap,
    room: &str,
    world: &WorldLayer,
    actor: &ActorGrant,
) -> Effective {
    let mut scopes = world.scopes;
    let mut script_caps = world.script_caps.clone();
    let mut asset_classes: Option<BTreeSet<String>> = None;
    let normalized_key = actor.key.to_ascii_lowercase();
    let mut banned_by = world
        .banned
        .contains(&normalized_key)
        .then(|| WORLD_DOMAIN.to_owned());
    let mut void = Vec::new();
    for parcel in map.chain(room) {
        let policy = &parcel.policy;
        let mut widening = Widening {
            domain: domain_ref(&parcel.id),
            scopes: WorldScopes::EMPTY,
            script_caps: BTreeSet::new(),
            asset_classes: BTreeSet::new(),
        };
        if let Some(named) = policy.scopes {
            widening.scopes = scope_extra(named, scopes);
            scopes = scopes.intersect(named);
        }
        if let Some(named) = &policy.script_caps {
            widening.script_caps = named.difference(&script_caps).cloned().collect();
            script_caps = script_caps.intersection(named).cloned().collect();
        }
        if let Some(named) = &policy.asset_classes {
            asset_classes = Some(match asset_classes {
                Some(outer) => {
                    widening.asset_classes = named.difference(&outer).cloned().collect();
                    outer.intersection(named).cloned().collect()
                }
                None => named.clone(),
            });
        }
        if banned_by.is_none() && policy.banned.contains(&normalized_key) {
            banned_by = Some(widening.domain.clone());
        }
        if widening.scopes != WorldScopes::EMPTY
            || !widening.script_caps.is_empty()
            || !widening.asset_classes.is_empty()
        {
            void.push(widening);
        }
    }
    let scopes = if banned_by.is_some() || !account_key_valid(&actor.key) {
        WorldScopes::EMPTY
    } else {
        scopes.intersect(actor.scopes)
    };
    Effective {
        scopes,
        script_caps,
        asset_classes,
        banned_by,
        expires_at_ms: actor.expiries_ms.iter().copied().min(),
        void,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    const ALICE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const BOB: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn set(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    fn parcel(id: &str, parent: Option<&str>, rooms: &[&str]) -> ParcelRecord {
        ParcelRecord {
            id: id.to_owned(),
            parent: parent.map(str::to_owned),
            rooms: set(rooms),
            policy: ParcelPolicy::default(),
        }
    }

    fn world() -> WorldLayer {
        WorldLayer {
            scopes: WorldScopes::all_recognized(),
            script_caps: set(&["chat.send", "kv.get", "kv.put", "http.fetch"]),
            banned: BTreeSet::new(),
        }
    }

    fn actor(key: &str, scopes: WorldScopes) -> ActorGrant {
        ActorGrant {
            key: key.to_owned(),
            scopes,
            expiries_ms: Vec::new(),
        }
    }

    /// market ⊃ stall (rooms s1, s2); plaza alongside market.
    fn town() -> Vec<ParcelRecord> {
        vec![
            parcel("market", None, &["m1", "s1", "s2"]),
            parcel("stall", Some("market"), &["s1", "s2"]),
            parcel("plaza", None, &["p1"]),
        ]
    }

    #[test]
    fn chain_runs_outermost_first_and_unparcelled_rooms_have_none() {
        let map = ParcelMap::new(town()).unwrap();
        let ids = |room| {
            map.chain(room)
                .iter()
                .map(|p| p.id.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids("s1"), ["market", "stall"]);
        assert_eq!(ids("m1"), ["market"]);
        assert_eq!(ids("p1"), ["plaza"]);
        assert_eq!(ids("elsewhere"), Vec::<String>::new());
        assert_eq!(map.len(), 3);
    }

    #[test]
    fn an_empty_map_is_the_unparcelled_world() {
        let map = ParcelMap::new(Vec::new()).unwrap();
        assert!(map.is_empty());
        let eff = effective_at(&map, "any", &world(), &actor(ALICE, WorldScopes::GUEST));
        assert_eq!(eff.scopes, WorldScopes::GUEST);
        assert_eq!(eff.script_caps, world().script_caps);
        assert_eq!(eff.asset_classes, None);
        assert_eq!(eff.void, Vec::<Widening>::new());
    }

    #[test]
    fn map_checks_refuse_broken_trees() {
        let refused = |records| ParcelMap::new(records).unwrap_err();
        assert_eq!(
            refused(vec![parcel("a b", None, &["r"])]),
            ParcelError::InvalidId("a b".into())
        );
        assert_eq!(
            refused(vec![parcel("a", None, &["r"]), parcel("a", None, &["q"])]),
            ParcelError::DuplicateId("a".into())
        );
        assert!(matches!(
            refused(vec![parcel("a", Some("ghost"), &["r"])]),
            ParcelError::UnknownParent { .. }
        ));
        assert!(matches!(
            refused(vec![
                parcel("a", Some("b"), &["r"]),
                parcel("b", Some("a"), &["r"])
            ]),
            ParcelError::ParentCycle(_)
        ));
        assert!(matches!(
            refused(vec![parcel("a", Some("a"), &["r"])]),
            ParcelError::ParentCycle(_)
        ));
        assert_eq!(
            refused(vec![parcel("a", None, &[])]),
            ParcelError::BadExtentSize("a".into())
        );
        assert!(matches!(
            refused(vec![parcel("a", None, &["bad room"])]),
            ParcelError::InvalidRoom { .. }
        ));
        assert_eq!(
            refused(vec![
                parcel("a", None, &["r"]),
                parcel("b", Some("a"), &["r", "q"])
            ]),
            ParcelError::OutsideParent {
                parcel: "b".into(),
                room: "q".into()
            }
        );
        assert!(matches!(
            refused(vec![parcel("a", None, &["r"]), parcel("b", None, &["r"])]),
            ParcelError::Overlap { .. }
        ));
        let mut bad_ban = parcel("a", None, &["r"]);
        bad_ban.policy.banned = set(&["not-a-key"]);
        assert!(matches!(
            refused(vec![bad_ban]),
            ParcelError::InvalidBan { .. }
        ));
        let mut bad_name = parcel("a", None, &["r"]);
        bad_name.policy.asset_classes = Some(set(&[""]));
        assert!(matches!(
            refused(vec![bad_name]),
            ParcelError::InvalidName { .. }
        ));
        let many: Vec<_> = (0..=MAX_PARCELS)
            .map(|i| parcel(&format!("p{i}"), None, &[&format!("r{i}")]))
            .collect();
        assert_eq!(refused(many), ParcelError::TooManyParcels);
    }

    #[test]
    fn nested_siblings_partition_only_within_their_parent() {
        // Two children of different parents may not overlap anyway (each
        // is inside its own parent), but a child may reuse its parent's
        // rooms: that is nesting, not overlap.
        let map = ParcelMap::new(vec![
            parcel("a", None, &["r1", "r2"]),
            parcel("a1", Some("a"), &["r1"]),
            parcel("a2", Some("a"), &["r2"]),
            parcel("a1x", Some("a1"), &["r1"]),
        ])
        .unwrap();
        let ids: Vec<_> = map.chain("r1").iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["a", "a1", "a1x"]);
        assert!(matches!(
            ParcelMap::new(vec![
                parcel("a", None, &["r1", "r2"]),
                parcel("a1", Some("a"), &["r1", "r2"]),
                parcel("a2", Some("a"), &["r2"]),
            ]),
            Err(ParcelError::Overlap { .. })
        ));
    }

    #[test]
    fn every_layer_only_narrows_and_widening_is_void() {
        let mut records = town();
        records[0].policy.scopes = Some(WorldScopes::GUEST); // market: no builders
        records[0].policy.script_caps = Some(set(&["chat.send", "kv.get"]));
        // The stall tries to give back BUILDER and add http.fetch.
        records[1].policy.scopes = Some(WorldScopes::GUEST.union(WorldScopes::BUILDER));
        records[1].policy.script_caps = Some(set(&["chat.send", "http.fetch"]));
        let map = ParcelMap::new(records).unwrap();
        let builder = actor(ALICE, WorldScopes::all_recognized());

        let in_stall = effective_at(&map, "s1", &world(), &builder);
        assert_eq!(in_stall.scopes, WorldScopes::GUEST);
        assert!(!in_stall.allows(WorldScopes::BUILDER, 0));
        assert_eq!(in_stall.script_caps, set(&["chat.send"]));
        assert_eq!(
            in_stall.void,
            [Widening {
                domain: "parcel:stall".into(),
                scopes: WorldScopes::BUILDER,
                script_caps: set(&["http.fetch"]),
                asset_classes: BTreeSet::new(),
            }]
        );

        // The plaza never narrowed: the world's ceiling and the actor's
        // own chain are all that apply.
        let in_plaza = effective_at(&map, "p1", &world(), &builder);
        assert!(in_plaza.allows(WorldScopes::BUILDER, 0));
        assert_eq!(in_plaza.void, Vec::<Widening>::new());

        // The actor's chain narrows too, whatever the domain allows.
        let guest = effective_at(&map, "p1", &world(), &actor(BOB, WorldScopes::GUEST));
        assert_eq!(guest.scopes, WorldScopes::GUEST);
    }

    #[test]
    fn a_parcel_cannot_name_a_capability_the_world_ceiling_lacks() {
        let mut records = town();
        records[2].policy.script_caps = Some(set(&["chat.send", "net.listen"]));
        let map = ParcelMap::new(records).unwrap();
        let eff = effective_at(&map, "p1", &world(), &actor(ALICE, WorldScopes::GUEST));
        assert_eq!(eff.script_caps, set(&["chat.send"]));
        assert_eq!(eff.void[0].script_caps, set(&["net.listen"]));
    }

    #[test]
    fn bans_dominate_inward_and_inner_bans_apply_locally() {
        let mut records = town();
        records[0].policy.banned = set(&[BOB]); // banned from the market
        records[1].policy.banned = set(&[ALICE]); // banned from the stall only
        let map = ParcelMap::new(records).unwrap();
        let w = world();

        // Bob is banned at the market, so in the stall as well; no inner
        // grant can undo it, and the outermost ban is the one named.
        let bob = effective_at(&map, "s1", &w, &actor(BOB, WorldScopes::all_recognized()));
        assert_eq!(bob.banned_by.as_deref(), Some("parcel:market"));
        assert_eq!(bob.scopes, WorldScopes::EMPTY);
        assert!(!bob.allows(WorldScopes::EMPTY, 0));

        // Alice is banned in the stall but not in the rest of the market.
        let alice_stall = effective_at(&map, "s2", &w, &actor(ALICE, WorldScopes::GUEST));
        assert_eq!(alice_stall.banned_by.as_deref(), Some("parcel:stall"));
        let alice_market = effective_at(&map, "m1", &w, &actor(ALICE, WorldScopes::GUEST));
        assert!(alice_market.allows(WorldScopes::JOIN, 0));

        // A world ban reaches every parcel.
        let mut banned_world = world();
        banned_world.banned = set(&[ALICE]);
        let alice_plaza =
            effective_at(&map, "p1", &banned_world, &actor(ALICE, WorldScopes::GUEST));
        assert_eq!(alice_plaza.banned_by.as_deref(), Some(WORLD_DOMAIN));
    }

    #[test]
    fn asset_classes_start_unrestricted_and_then_only_narrow() {
        let mut records = town();
        records[0].policy.asset_classes = Some(set(&["stall", "sign"]));
        records[1].policy.asset_classes = Some(set(&["sign", "statue"]));
        let map = ParcelMap::new(records).unwrap();
        let a = actor(ALICE, WorldScopes::GUEST);
        assert_eq!(effective_at(&map, "p1", &world(), &a).asset_classes, None);
        assert_eq!(
            effective_at(&map, "m1", &world(), &a).asset_classes,
            Some(set(&["sign", "stall"]))
        );
        let stall = effective_at(&map, "s1", &world(), &a);
        assert_eq!(stall.asset_classes, Some(set(&["sign"])));
        assert_eq!(stall.void[0].asset_classes, set(&["statue"]));
    }

    #[test]
    fn expiry_composes_by_minimum() {
        let map = ParcelMap::new(town()).unwrap();
        let mut grant = actor(ALICE, WorldScopes::GUEST);
        grant.expiries_ms = vec![9_000, 5_000, 7_000];
        let eff = effective_at(&map, "s1", &world(), &grant);
        assert_eq!(eff.expires_at_ms, Some(5_000));
        assert!(eff.allows(WorldScopes::JOIN, 4_999));
        assert!(!eff.allows(WorldScopes::JOIN, 5_000));
    }

    #[test]
    fn records_round_trip_and_refuse_unknown_fields() {
        let mut record = parcel("stall", Some("market"), &["s1"]);
        record.policy.scopes = Some(WorldScopes::GUEST);
        record.policy.banned = set(&[BOB]);
        let text = serde_json::to_string(&record).unwrap();
        assert_eq!(serde_json::from_str::<ParcelRecord>(&text).unwrap(), record);
        let bare: ParcelRecord = serde_json::from_str(r#"{"id":"p","rooms":["r"]}"#).unwrap();
        assert_eq!(bare.policy, ParcelPolicy::default());
        assert!(
            serde_json::from_str::<ParcelRecord>(r#"{"id":"p","rooms":["r"],"price":1}"#).is_err()
        );
    }

    #[test]
    fn identity_strings_follow_the_design() {
        assert_eq!(control_purpose("w1", "stall"), "parcel:w1:stall");
        assert_eq!(domain_ref("stall"), "parcel:stall");
        assert!(account_key_valid(ALICE));
        assert!(!account_key_valid(&ALICE.to_uppercase()));
    }

    #[test]
    fn uppercase_and_malformed_actor_keys_cannot_bypass_bans_or_hold_scopes() {
        let mut records = town();
        records[0].policy.banned = set(&[BOB]);
        let map = ParcelMap::new(records).unwrap();
        let w = world();

        // Uppercase hex variant of a banned key is still attributed to the ban
        // and receives empty scopes.
        let upper_bob = effective_at(
            &map,
            "s1",
            &w,
            &actor(&BOB.to_uppercase(), WorldScopes::all_recognized()),
        );
        assert_eq!(upper_bob.banned_by.as_deref(), Some("parcel:market"));
        assert_eq!(upper_bob.scopes, WorldScopes::EMPTY);
        assert!(!upper_bob.allows(WorldScopes::JOIN, 0));

        // Uppercase hex variant of an unbanned key is non-canonical and fails closed.
        let upper_alice = effective_at(
            &map,
            "p1",
            &w,
            &actor(&ALICE.to_uppercase(), WorldScopes::GUEST),
        );
        assert_eq!(upper_alice.banned_by, None);
        assert_eq!(upper_alice.scopes, WorldScopes::EMPTY);
        assert!(!upper_alice.allows(WorldScopes::JOIN, 0));

        // Malformed actor keys fail closed even in unparcelled rooms.
        let malformed = effective_at(
            &map,
            "elsewhere",
            &w,
            &actor("not-a-key", WorldScopes::GUEST),
        );
        assert_eq!(malformed.scopes, WorldScopes::EMPTY);
        assert!(!malformed.allows(WorldScopes::JOIN, 0));
    }

    #[test]
    fn zero_expiry_denies_at_timestamp_zero() {
        let map = ParcelMap::new(town()).unwrap();
        let mut grant = actor(ALICE, WorldScopes::GUEST);
        grant.expiries_ms = vec![0, 5_000];
        let eff = effective_at(&map, "p1", &world(), &grant);
        assert_eq!(eff.expires_at_ms, Some(0));
        assert!(!eff.allows(WorldScopes::JOIN, 0));
    }
}
