//! The operator's storage plane for [`super::storage_needs`]: the
//! `id.storage-binding/v1` contract (#21498, second slice).
//!
//! Slice 1 (`storage_needs`) lets an app declare what storage
//! guarantees it needs without naming a place. This module is the
//! other side of that contract: the operator declares the stores
//! they run and which store serves which need, and
//! [`bind_storage_needs`] checks a declaration against a plane
//! before anything launches — the pre-flight shortfall report.
//!
//! ```toml
//! [storage.stores.home_redb]
//! backend = "redb"
//! kinds = ["durable_journal", "kv_scoped"]
//! orderings = ["strict_chain", "causal_dag"]
//! max_bytes = 1073741824
//! durability = "sync_local"
//! atomic_batch = true
//!
//! [storage.stores.session_mem]
//! backend = "indexed_db"
//! kinds = ["ephemeral_session_scratch"]
//! durability = "ephemeral"
//! session_wipe = true
//!
//! [storage.bindings]
//! match_log = "home_redb"
//! render_buf = "session_mem"
//! ```
//!
//! A store offers a set of need kinds, a durability level, an
//! optional byte capacity shared by every need bound to it, the
//! journal orderings it keeps, and the features a need can ask for
//! (range reads, atomic batch writes, wiping at session end).
//!
//! Every offer is fail-closed (#23162): a store offers only what it
//! lists. A store that omits `orderings` keeps no journal ordering,
//! so a journal bound to it reports
//! [`Shortfall::OrderingNotOffered`] instead of being assumed to get
//! the strict chain or causal DAG it declared; the same holds for
//! the boolean features, which default to `false`. The check is pure: it reads the app's
//! [`StorageNeeds`] and the operator's [`StoragePlane`] and reports,
//! per need, either the bound store or every reason the binding
//! falls short. Nothing here opens a store; opening the bound store
//! is the runtime's later slice.
//!
//! A required need with any shortfall means the app must not launch
//! ([`BindingReport::is_launch_ready`]): launching it anyway would
//! start an app without storage it said it cannot run without. An
//! optional need may fall short; the report still names the reasons
//! so the operator can fix the plane rather than discover the gap
//! at runtime.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use super::storage_needs::{Durability, JournalOrdering, NeedKind, NeedSpec, StorageNeeds};

/// Schema name of the binding contract this module implements.
pub const STORAGE_BINDING_SCHEMA: &str = "id.storage-binding/v1";

/// Longest accepted store name, in bytes. Store names follow the
/// same rule as need names in `storage_needs`.
pub const MAX_STORE_NAME_BYTES: usize = 64;

/// A backing store technology an operator can run (#21498). The app
/// never names one; only the operator's plane does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StoreBackend {
    /// Local redb.
    Redb,
    /// iroh blob storage.
    Iroh,
    /// Browser `IndexedDB`.
    IndexedDb,
    /// SQLite with Litestream replication.
    SqliteLitestream,
    /// Cloudflare D1.
    D1,
    /// PostgreSQL.
    Postgres,
    /// NATS.
    Nats,
    /// R2 with Parquet layout.
    R2Parquet,
}

impl StoreBackend {
    /// Every backend, in declaration order.
    pub const ALL: [Self; 8] = [
        Self::Redb,
        Self::Iroh,
        Self::IndexedDb,
        Self::SqliteLitestream,
        Self::D1,
        Self::Postgres,
        Self::Nats,
        Self::R2Parquet,
    ];

    /// The backend's name as the plane document spells it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Redb => "redb",
            Self::Iroh => "iroh",
            Self::IndexedDb => "indexed_db",
            Self::SqliteLitestream => "sqlite_litestream",
            Self::D1 => "d1",
            Self::Postgres => "postgres",
            Self::Nats => "nats",
            Self::R2Parquet => "r2_parquet",
        }
    }

    /// Parses a backend name.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|backend| backend.as_str() == name)
    }
}

impl fmt::Display for StoreBackend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The durability a store offers. Ordered: a store may always offer
/// more than a need's floor, never less.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StoreDurability {
    /// Data may vanish with the session.
    Ephemeral,
    /// Synced to local storage before a write is acknowledged.
    SyncLocal,
    /// Replicated to a quorum before a write is acknowledged.
    ReplicatedQuorum,
}

impl StoreDurability {
    /// Every level, in increasing order.
    pub const ALL: [Self; 3] = [Self::Ephemeral, Self::SyncLocal, Self::ReplicatedQuorum];

    /// The level's name as the plane document spells it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ephemeral => "ephemeral",
            Self::SyncLocal => "sync_local",
            Self::ReplicatedQuorum => "replicated_quorum",
        }
    }

    /// Parses a level name.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|level| level.as_str() == name)
    }
}

impl fmt::Display for StoreDurability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The durability floor a need's declaration sets, if any. Session
/// scratch has none: it is allowed to vanish, so any store's level
/// satisfies it. A durable kind floors at `sync_local`; a journal
/// that states a stronger preference floors there instead.
fn durability_floor(spec: &NeedSpec) -> Option<StoreDurability> {
    match spec {
        NeedSpec::EphemeralSessionScratch { .. } => None,
        NeedSpec::DurableJournal {
            durability: Some(Durability::ReplicatedQuorum),
            ..
        } => Some(StoreDurability::ReplicatedQuorum),
        NeedSpec::DurableJournal { .. }
        | NeedSpec::BlobQuota { .. }
        | NeedSpec::KvScoped { .. } => Some(StoreDurability::SyncLocal),
    }
}

/// The fixed byte footprint a need asks of its store, if it has
/// one. A journal's size grows with its entries and its retention,
/// so it carries no fixed footprint and is not capacity-checked;
/// every other kind declares its bound up front.
fn footprint(spec: &NeedSpec) -> Option<u64> {
    match spec {
        NeedSpec::DurableJournal { .. } => None,
        NeedSpec::BlobQuota {
            max_total_bytes, ..
        } => Some(*max_total_bytes),
        NeedSpec::KvScoped { max_bytes, .. } | NeedSpec::EphemeralSessionScratch { max_bytes } => {
            Some(*max_bytes)
        }
    }
}

/// One store in the operator's plane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorageStore {
    /// The backing technology.
    pub backend: StoreBackend,
    /// The need kinds this store can serve.
    pub kinds: BTreeSet<NeedKind>,
    /// Total bytes the store offers to all needs bound to it
    /// combined; `None` is unbounded.
    pub max_bytes: Option<u64>,
    /// The durability the store offers.
    pub durability: StoreDurability,
    /// Whether the store serves byte-range reads of blob objects.
    pub range_read: bool,
    /// Whether the store applies multi-key writes atomically.
    pub atomic_batch: bool,
    /// Whether the store wipes a need's data when the session ends.
    pub session_wipe: bool,
    /// The journal orderings the store can keep. A store that omits
    /// `orderings` offers none, so the binding fails closed: a
    /// journal bound to it falls short rather than being assumed to
    /// get the ordering it declared.
    pub orderings: BTreeSet<JournalOrdering>,
}

/// A parsed operator plane: the stores, and the binding of need
/// names to store names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StoragePlane {
    /// Stores by name, in name order.
    pub stores: BTreeMap<String, StorageStore>,
    /// Need name → store name, in need-name order.
    pub bindings: BTreeMap<String, String>,
}

/// Why a need's binding falls short. A need collects every reason
/// that applies, so one pass over the report shows the whole gap.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shortfall {
    /// The plane binds no store to this need. This reason stands
    /// alone: with no store named, no store check can run.
    NoBinding,
    /// The bound store does not serve this need's kind.
    KindNotServed {
        /// The bound store.
        store: String,
    },
    /// The bound store's durability is below the need's floor.
    DurabilityBelowNeed {
        /// The bound store.
        store: String,
        /// What the store offers.
        offered: StoreDurability,
        /// The need's floor.
        floor: StoreDurability,
    },
    /// The need asks for a feature the bound store does not offer.
    /// The feature is named as the declaration spells it:
    /// `range_read` or `atomic_batch`.
    FeatureMissing {
        /// The bound store.
        store: String,
        /// The missing feature.
        feature: &'static str,
    },
    /// A journal is bound to a store that does not keep the
    /// ordering the journal declared. A store keeps only the
    /// orderings it lists; listing none keeps none.
    OrderingNotOffered {
        /// The bound store.
        store: String,
        /// The ordering the journal declared.
        wanted: JournalOrdering,
    },
    /// Session scratch is bound to a store that cannot wipe it at
    /// session end; scratch data would outlive the session.
    ScratchNotWipable {
        /// The bound store.
        store: String,
    },
    /// The need's footprint exceeds what is left of the bound
    /// store's capacity after the needs already bound to it.
    CapacityExceeded {
        /// The bound store.
        store: String,
        /// The need's footprint, in bytes.
        need_bytes: u64,
        /// Bytes left on the store when this need was checked.
        remaining_bytes: u64,
    },
}

impl fmt::Display for Shortfall {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoBinding => write!(f, "no store is bound to this need"),
            Self::KindNotServed { store } => {
                write!(f, "store {store} does not serve this need's kind")
            }
            Self::DurabilityBelowNeed {
                store,
                offered,
                floor,
            } => write!(
                f,
                "store {store} offers {offered} durability, below the need's {floor} floor"
            ),
            Self::FeatureMissing { store, feature } => {
                write!(f, "store {store} does not offer {feature}")
            }
            Self::OrderingNotOffered { store, wanted } => write!(
                f,
                "store {store} does not keep {} journal ordering",
                wanted.as_str()
            ),
            Self::ScratchNotWipable { store } => write!(
                f,
                "store {store} cannot wipe session scratch at session end"
            ),
            Self::CapacityExceeded {
                store,
                need_bytes,
                remaining_bytes,
            } => write!(
                f,
                "need asks {need_bytes} bytes but store {store} has {remaining_bytes} bytes left"
            ),
        }
    }
}

/// The outcome for one need.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BindingOutcome {
    /// The need is served by this store.
    Bound {
        /// The serving store.
        store: String,
    },
    /// The need falls short, for each listed reason.
    Shortfall(Vec<Shortfall>),
}

/// The pre-flight shortfall report: one outcome per declared need,
/// plus the plane's bindings that name needs the app never declared
/// (operator typos the check can see but the app cannot use).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BindingReport {
    /// Outcomes by need name, in name order.
    pub outcomes: BTreeMap<String, BindingOutcome>,
    /// Bindings naming undeclared needs, in name order.
    pub orphan_bindings: Vec<String>,
}

impl BindingReport {
    /// Whether every required need is bound. Optional needs may
    /// fall short without blocking launch.
    pub fn is_launch_ready(&self, needs: &StorageNeeds) -> bool {
        needs.needs.iter().all(|(name, need)| {
            !need.required || matches!(self.outcomes.get(name), Some(BindingOutcome::Bound { .. }))
        })
    }

    /// The store serving a need, if it is bound.
    pub fn bound_store(&self, need: &str) -> Option<&str> {
        match self.outcomes.get(need) {
            Some(BindingOutcome::Bound { store }) => Some(store.as_str()),
            _ => None,
        }
    }

    /// How many declared needs fall short.
    pub fn shortfall_count(&self) -> usize {
        self.outcomes
            .values()
            .filter(|outcome| matches!(outcome, BindingOutcome::Shortfall(_)))
            .count()
    }
}

/// Checks an app's declared needs against an operator's plane.
///
/// Needs are checked in name order and a store's capacity is
/// consumed in that same order, so the report is deterministic for
/// a given declaration and plane. A need consumes capacity only
/// when it is otherwise bound: a need that already falls short does
/// not also starve the needs after it.
pub fn bind_storage_needs(needs: &StorageNeeds, plane: &StoragePlane) -> BindingReport {
    let mut outcomes = BTreeMap::new();
    let mut consumed: BTreeMap<&str, u64> = BTreeMap::new();
    for (name, need) in &needs.needs {
        let Some(store_name) = plane.bindings.get(name) else {
            outcomes.insert(
                name.clone(),
                BindingOutcome::Shortfall(vec![Shortfall::NoBinding]),
            );
            continue;
        };
        // Plane parsing refuses a binding to an undeclared store, so
        // a missing store here means the plane was built by hand;
        // report it as unserved rather than panic.
        let Some(store) = plane.stores.get(store_name) else {
            outcomes.insert(
                name.clone(),
                BindingOutcome::Shortfall(vec![Shortfall::KindNotServed {
                    store: store_name.clone(),
                }]),
            );
            continue;
        };
        let mut shortfalls = Vec::new();
        if !store.kinds.contains(&need.spec.kind()) {
            shortfalls.push(Shortfall::KindNotServed {
                store: store_name.clone(),
            });
        }
        if let Some(floor) = durability_floor(&need.spec) {
            if store.durability < floor {
                shortfalls.push(Shortfall::DurabilityBelowNeed {
                    store: store_name.clone(),
                    offered: store.durability,
                    floor,
                });
            }
        }
        match &need.spec {
            NeedSpec::BlobQuota {
                range_read: true, ..
            } if !store.range_read => {
                shortfalls.push(Shortfall::FeatureMissing {
                    store: store_name.clone(),
                    feature: "range_read",
                });
            }
            NeedSpec::KvScoped {
                atomic_batch: true, ..
            } if !store.atomic_batch => {
                shortfalls.push(Shortfall::FeatureMissing {
                    store: store_name.clone(),
                    feature: "atomic_batch",
                });
            }
            _ => {}
        }
        // Ordering is a property of a store's journals, so a store that
        // keeps no journals is already reported as `KindNotServed`.
        if let NeedSpec::DurableJournal { ordering, .. } = &need.spec {
            if store.kinds.contains(&need.spec.kind()) && !store.orderings.contains(ordering) {
                shortfalls.push(Shortfall::OrderingNotOffered {
                    store: store_name.clone(),
                    wanted: *ordering,
                });
            }
        }
        if matches!(need.spec, NeedSpec::EphemeralSessionScratch { .. }) && !store.session_wipe {
            shortfalls.push(Shortfall::ScratchNotWipable {
                store: store_name.clone(),
            });
        }
        if shortfalls.is_empty() {
            if let (Some(capacity), Some(bytes)) = (store.max_bytes, footprint(&need.spec)) {
                let used = consumed.get(store_name.as_str()).copied().unwrap_or(0);
                let remaining = capacity.saturating_sub(used);
                if bytes > remaining {
                    shortfalls.push(Shortfall::CapacityExceeded {
                        store: store_name.clone(),
                        need_bytes: bytes,
                        remaining_bytes: remaining,
                    });
                } else {
                    *consumed.entry(store_name.as_str()).or_default() += bytes;
                }
            }
        }
        let outcome = if shortfalls.is_empty() {
            BindingOutcome::Bound {
                store: store_name.clone(),
            }
        } else {
            BindingOutcome::Shortfall(shortfalls)
        };
        outcomes.insert(name.clone(), outcome);
    }
    let orphan_bindings = plane
        .bindings
        .keys()
        .filter(|name| !needs.needs.contains_key(*name))
        .cloned()
        .collect();
    BindingReport {
        outcomes,
        orphan_bindings,
    }
}

/// Why an operator plane document was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StorageBindingError {
    /// The document is not valid TOML.
    Toml(String),
    /// `storage`, `storage.stores` or `storage.bindings` is not a
    /// table.
    NotATable(&'static str),
    /// A store or binding name is empty, too long, or not
    /// `[a-z][a-z0-9_]*`.
    InvalidName(String),
    /// A store's entry is not a table.
    StoreNotATable(String),
    /// A binding's value is not a store-name string.
    BindingNotAString(String),
    /// A field the store requires is absent.
    MissingField {
        /// The store.
        store: String,
        /// The field.
        field: &'static str,
    },
    /// A field has the wrong type or an unknown value.
    InvalidValue {
        /// The store (or, for a binding, the need name).
        store: String,
        /// The field.
        field: &'static str,
        /// What the field accepts.
        expected: &'static str,
    },
    /// A store names a backend this contract does not define.
    UnknownBackend {
        /// The store.
        store: String,
        /// The backend it named.
        backend: String,
    },
    /// A store offers a kind this contract does not define.
    UnknownKind {
        /// The store.
        store: String,
        /// The kind it named.
        kind: String,
    },
    /// A store offers the same kind twice.
    DuplicateKind {
        /// The store.
        store: String,
        /// The repeated kind.
        kind: String,
    },
    /// A store offers no kinds at all.
    EmptyKinds {
        /// The store.
        store: String,
    },
    /// A binding names a store the plane does not declare.
    UnknownStore {
        /// The need the binding is for.
        need: String,
        /// The store it names.
        store: String,
    },
}

impl fmt::Display for StorageBindingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Toml(err) => write!(f, "plane document did not parse: {err}"),
            Self::NotATable(what) => write!(f, "{what} must be a table"),
            Self::InvalidName(name) => write!(
                f,
                "name {name:?} must be 1 to {MAX_STORE_NAME_BYTES} bytes of [a-z0-9_], starting with a letter"
            ),
            Self::StoreNotATable(store) => write!(f, "store {store} must be a table"),
            Self::BindingNotAString(need) => {
                write!(f, "binding for need {need} must be a store name string")
            }
            Self::MissingField { store, field } => {
                write!(f, "store {store} is missing {field}")
            }
            Self::InvalidValue {
                store,
                field,
                expected,
            } => write!(f, "store {store}: {field} must be {expected}"),
            Self::UnknownBackend { store, backend } => write!(
                f,
                "store {store} names unknown backend {backend:?} (expected redb, iroh, indexed_db, sqlite_litestream, d1, postgres, nats or r2_parquet)"
            ),
            Self::UnknownKind { store, kind } => write!(
                f,
                "store {store} offers unknown kind {kind:?} (expected durable_journal, blob_quota, kv_scoped or ephemeral_session_scratch)"
            ),
            Self::DuplicateKind { store, kind } => {
                write!(f, "store {store} offers kind {kind:?} twice")
            }
            Self::EmptyKinds { store } => write!(f, "store {store} offers no kinds"),
            Self::UnknownStore { need, store } => {
                write!(
                    f,
                    "binding for need {need} names undeclared store {store:?}"
                )
            }
        }
    }
}

impl std::error::Error for StorageBindingError {}

/// Reads the `[storage.stores]` and `[storage.bindings]` sections
/// of an operator plane document.
///
/// A document without the sections declares an empty plane. Other
/// sections of the document are not examined.
///
/// # Errors
///
/// Returns [`StorageBindingError`] when the document is not TOML,
/// a section is malformed, a name is invalid, a store names an
/// unknown backend or kind, offers no kinds or a kind twice, a
/// required field is missing or has the wrong type, or a binding
/// names an undeclared store.
pub fn storage_plane_from_toml(source: &str) -> Result<StoragePlane, StorageBindingError> {
    let document: toml::Table =
        toml::from_str(source).map_err(|err| StorageBindingError::Toml(err.to_string()))?;
    let Some(storage) = document.get("storage") else {
        return Ok(StoragePlane::default());
    };
    let storage = storage
        .as_table()
        .ok_or(StorageBindingError::NotATable("storage"))?;
    let mut stores = BTreeMap::new();
    if let Some(raw_stores) = storage.get("stores") {
        let raw_stores = raw_stores
            .as_table()
            .ok_or(StorageBindingError::NotATable("storage.stores"))?;
        for (name, entry) in raw_stores {
            validate_name(name)?;
            let entry = entry
                .as_table()
                .ok_or_else(|| StorageBindingError::StoreNotATable(name.clone()))?;
            stores.insert(name.clone(), parse_store(name, entry)?);
        }
    }
    let mut bindings = BTreeMap::new();
    if let Some(raw_bindings) = storage.get("bindings") {
        let raw_bindings = raw_bindings
            .as_table()
            .ok_or(StorageBindingError::NotATable("storage.bindings"))?;
        for (need, value) in raw_bindings {
            validate_name(need)?;
            let toml::Value::String(store) = value else {
                return Err(StorageBindingError::BindingNotAString(need.clone()));
            };
            if !stores.contains_key(store) {
                return Err(StorageBindingError::UnknownStore {
                    need: need.clone(),
                    store: store.clone(),
                });
            }
            bindings.insert(need.clone(), store.clone());
        }
    }
    Ok(StoragePlane { stores, bindings })
}

fn validate_name(name: &str) -> Result<(), StorageBindingError> {
    let mut bytes = name.bytes();
    let starts_with_letter = bytes.next().is_some_and(|b| b.is_ascii_lowercase());
    let rest_ok = bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    if starts_with_letter && rest_ok && name.len() <= MAX_STORE_NAME_BYTES {
        Ok(())
    } else {
        Err(StorageBindingError::InvalidName(name.to_owned()))
    }
}

fn parse_store(name: &str, entry: &toml::Table) -> Result<StorageStore, StorageBindingError> {
    let fields = StoreFields { store: name, entry };
    let backend = match entry.get("backend") {
        None => return Err(fields.missing("backend")),
        Some(toml::Value::String(backend)) => {
            StoreBackend::parse(backend).ok_or_else(|| StorageBindingError::UnknownBackend {
                store: name.to_owned(),
                backend: backend.clone(),
            })?
        }
        Some(_) => return Err(fields.invalid("backend", "a string")),
    };
    let kinds = fields.kinds()?;
    let durability = match entry.get("durability") {
        None => return Err(fields.missing("durability")),
        Some(toml::Value::String(level)) => StoreDurability::parse(level).ok_or_else(|| {
            fields.invalid(
                "durability",
                "one of ephemeral, sync_local, replicated_quorum",
            )
        })?,
        Some(_) => {
            return Err(fields.invalid(
                "durability",
                "one of ephemeral, sync_local, replicated_quorum",
            ));
        }
    };
    Ok(StorageStore {
        backend,
        kinds,
        max_bytes: fields.optional_size("max_bytes")?,
        durability,
        range_read: fields.optional_bool("range_read")?,
        atomic_batch: fields.optional_bool("atomic_batch")?,
        session_wipe: fields.optional_bool("session_wipe")?,
        orderings: fields.orderings()?,
    })
}

/// Typed access to one store's fields, with errors that name the
/// store.
struct StoreFields<'a> {
    store: &'a str,
    entry: &'a toml::Table,
}

impl StoreFields<'_> {
    fn invalid(&self, field: &'static str, expected: &'static str) -> StorageBindingError {
        StorageBindingError::InvalidValue {
            store: self.store.to_owned(),
            field,
            expected,
        }
    }

    fn missing(&self, field: &'static str) -> StorageBindingError {
        StorageBindingError::MissingField {
            store: self.store.to_owned(),
            field,
        }
    }

    fn optional_bool(&self, field: &'static str) -> Result<bool, StorageBindingError> {
        match self.entry.get(field) {
            None => Ok(false),
            Some(toml::Value::Boolean(value)) => Ok(*value),
            Some(_) => Err(self.invalid(field, "true or false")),
        }
    }

    fn optional_size(&self, field: &'static str) -> Result<Option<u64>, StorageBindingError> {
        match self.entry.get(field) {
            None => Ok(None),
            Some(toml::Value::Integer(value)) => u64::try_from(*value)
                .ok()
                .filter(|size| *size > 0)
                .map(Some)
                .ok_or_else(|| self.invalid(field, "a positive integer")),
            Some(_) => Err(self.invalid(field, "a positive integer")),
        }
    }

    /// The optional `orderings` list. A missing list is an empty
    /// set (fail closed); an unknown or repeated name is an error so
    /// a typo cannot silently drop an ordering the operator meant to
    /// offer.
    fn orderings(&self) -> Result<BTreeSet<JournalOrdering>, StorageBindingError> {
        const EXPECTED: &str = "an array of distinct strict_chain or causal_dag names";
        let Some(value) = self.entry.get("orderings") else {
            return Ok(BTreeSet::new());
        };
        let toml::Value::Array(items) = value else {
            return Err(self.invalid("orderings", EXPECTED));
        };
        let mut orderings = BTreeSet::new();
        for item in items {
            let ordering = match item {
                toml::Value::String(name) => JournalOrdering::parse(name),
                _ => None,
            }
            .ok_or_else(|| self.invalid("orderings", EXPECTED))?;
            if !orderings.insert(ordering) {
                return Err(self.invalid("orderings", EXPECTED));
            }
        }
        Ok(orderings)
    }

    fn kinds(&self) -> Result<BTreeSet<NeedKind>, StorageBindingError> {
        let Some(value) = self.entry.get("kinds") else {
            return Err(self.missing("kinds"));
        };
        let toml::Value::Array(items) = value else {
            return Err(self.invalid("kinds", "an array of kind names"));
        };
        if items.is_empty() {
            return Err(StorageBindingError::EmptyKinds {
                store: self.store.to_owned(),
            });
        }
        let mut kinds = BTreeSet::new();
        for item in items {
            let toml::Value::String(kind_name) = item else {
                return Err(self.invalid("kinds", "an array of kind names"));
            };
            let kind =
                NeedKind::parse(kind_name).ok_or_else(|| StorageBindingError::UnknownKind {
                    store: self.store.to_owned(),
                    kind: kind_name.clone(),
                })?;
            if !kinds.insert(kind) {
                return Err(StorageBindingError::DuplicateKind {
                    store: self.store.to_owned(),
                    kind: kind_name.clone(),
                });
            }
        }
        Ok(kinds)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::super::storage_needs::storage_needs_from_app_toml;
    use super::*;

    const APP: &str = r#"
[storage.needs.match_log]
kind = "durable_journal"
scope = "world_run"
ordering = "strict_chain"
max_entry_bytes = 16384
retention = "forever"
durability = "replicated_quorum"

[storage.needs.sprites]
kind = "blob_quota"
scope = "world"
max_total_bytes = 52428800
max_object_bytes = 4194304
access = "shared_authorized"
range_read = true

[storage.needs.prefs]
kind = "kv_scoped"
scope = "world_user"
max_bytes = 65536
atomic_batch = true
required = false

[storage.needs.render_buf]
kind = "ephemeral_session_scratch"
max_bytes = 16777216
required = false
"#;

    const PLANE: &str = r#"
[storage.stores.hub_pg]
backend = "postgres"
kinds = ["durable_journal", "kv_scoped"]
orderings = ["strict_chain"]
durability = "replicated_quorum"
atomic_batch = true

[storage.stores.hub_r2]
backend = "r2_parquet"
kinds = ["blob_quota"]
max_bytes = 1073741824
durability = "replicated_quorum"
range_read = true

[storage.stores.session_mem]
backend = "indexed_db"
kinds = ["ephemeral_session_scratch"]
durability = "ephemeral"
session_wipe = true

[storage.bindings]
match_log = "hub_pg"
sprites = "hub_r2"
prefs = "hub_pg"
render_buf = "session_mem"
"#;

    fn check(app: &str, plane: &str) -> BindingReport {
        let needs = storage_needs_from_app_toml(app).expect("app parses");
        let plane = storage_plane_from_toml(plane).expect("plane parses");
        bind_storage_needs(&needs, &plane)
    }

    #[test]
    fn a_complete_plane_binds_every_need() {
        // Oracle (#21498 slice 2): when the operator binds every
        // need to a store that serves its kind at or above its
        // durability floor with its features, the report binds all
        // four and the app is launch-ready.
        let report = check(APP, PLANE);
        assert_eq!(report.shortfall_count(), 0);
        assert!(report.orphan_bindings.is_empty());
        assert_eq!(report.bound_store("match_log"), Some("hub_pg"));
        assert_eq!(report.bound_store("sprites"), Some("hub_r2"));
        assert_eq!(report.bound_store("prefs"), Some("hub_pg"));
        assert_eq!(report.bound_store("render_buf"), Some("session_mem"));
        let needs = storage_needs_from_app_toml(APP).unwrap();
        assert!(report.is_launch_ready(&needs));
    }

    #[test]
    fn an_unbound_required_need_blocks_launch_but_an_optional_one_does_not() {
        // Oracle (#21498 slice 2): a required need with no binding
        // reports NoBinding alone and blocks launch; an optional
        // need with no binding reports the same shortfall and does
        // not block it.
        let plane = PLANE.replace("match_log = \"hub_pg\"\n", "");
        let report = check(APP, &plane);
        assert_eq!(
            report.outcomes["match_log"],
            BindingOutcome::Shortfall(vec![Shortfall::NoBinding])
        );
        let needs = storage_needs_from_app_toml(APP).unwrap();
        assert!(!report.is_launch_ready(&needs));

        let plane = PLANE.replace("prefs = \"hub_pg\"\n", "");
        let report = check(APP, &plane);
        assert_eq!(
            report.outcomes["prefs"],
            BindingOutcome::Shortfall(vec![Shortfall::NoBinding])
        );
        assert!(report.is_launch_ready(&needs));
    }

    #[test]
    fn a_store_that_does_not_serve_the_kind_is_a_shortfall() {
        // Oracle (#21498 slice 2): binding a journal to a blob-only
        // store reports KindNotServed naming that store.
        let plane = PLANE.replace("match_log = \"hub_pg\"", "match_log = \"hub_r2\"");
        let report = check(APP, &plane);
        assert_eq!(
            report.outcomes["match_log"],
            BindingOutcome::Shortfall(vec![Shortfall::KindNotServed {
                store: "hub_r2".into()
            }])
        );
    }

    #[test]
    fn durability_below_the_floor_is_a_shortfall() {
        // Oracle (#21498 slice 2): a journal asking for a replicated
        // quorum bound to a sync-local store reports
        // DurabilityBelowNeed with both levels; a durable need on an
        // ephemeral store falls below the sync-local floor the same
        // way.
        let plane = PLANE.replace(
            "durability = \"replicated_quorum\"\natomic_batch = true",
            "durability = \"sync_local\"\natomic_batch = true",
        );
        let report = check(APP, &plane);
        assert_eq!(
            report.outcomes["match_log"],
            BindingOutcome::Shortfall(vec![Shortfall::DurabilityBelowNeed {
                store: "hub_pg".into(),
                offered: StoreDurability::SyncLocal,
                floor: StoreDurability::ReplicatedQuorum,
            }])
        );

        let plane = r#"
[storage.stores.mem]
backend = "indexed_db"
kinds = ["kv_scoped"]
durability = "ephemeral"
atomic_batch = true

[storage.bindings]
prefs = "mem"
"#;
        let report = check(APP, plane);
        assert!(matches!(
            &report.outcomes["prefs"],
            BindingOutcome::Shortfall(shortfalls)
                if shortfalls.contains(&Shortfall::DurabilityBelowNeed {
                    store: "mem".into(),
                    offered: StoreDurability::Ephemeral,
                    floor: StoreDurability::SyncLocal,
                })
        ));
    }

    #[test]
    fn missing_features_are_named() {
        // Oracle (#21498 slice 2): a blob need asking for range
        // reads bound to a store without them reports
        // FeatureMissing("range_read"); a kv need asking for atomic
        // batch reports FeatureMissing("atomic_batch").
        let plane = PLANE.replace("range_read = true\n", "");
        let report = check(APP, &plane);
        assert_eq!(
            report.outcomes["sprites"],
            BindingOutcome::Shortfall(vec![Shortfall::FeatureMissing {
                store: "hub_r2".into(),
                feature: "range_read",
            }])
        );

        let plane = PLANE.replace("atomic_batch = true\n", "");
        let report = check(APP, &plane);
        assert_eq!(
            report.outcomes["prefs"],
            BindingOutcome::Shortfall(vec![Shortfall::FeatureMissing {
                store: "hub_pg".into(),
                feature: "atomic_batch",
            }])
        );
    }

    #[test]
    fn scratch_on_a_store_that_cannot_wipe_is_a_shortfall() {
        // Oracle (#21498 slice 2): session scratch bound to a store
        // without session_wipe reports ScratchNotWipable, because
        // the data would outlive the session the declaration says
        // it must not survive.
        let plane = PLANE.replace("session_wipe = true\n", "");
        let report = check(APP, &plane);
        assert_eq!(
            report.outcomes["render_buf"],
            BindingOutcome::Shortfall(vec![Shortfall::ScratchNotWipable {
                store: "session_mem".into(),
            }])
        );
    }

    #[test]
    fn capacity_is_checked_per_need_and_in_aggregate() {
        // Oracle (#21498 slice 2): a need larger than its store's
        // whole capacity reports CapacityExceeded with the store's
        // full capacity remaining; two needs that fit alone but not
        // together bind the first (in name order) and shortfall the
        // second with only the leftover remaining.
        let app = APP.replace("max_bytes = 65536", "max_bytes = 2000000");
        let plane = r#"
[storage.stores.small]
backend = "redb"
kinds = ["kv_scoped"]
max_bytes = 1000000
durability = "sync_local"
atomic_batch = true

[storage.bindings]
prefs = "small"
"#;
        let report = check(&app, plane);
        assert_eq!(
            report.outcomes["prefs"],
            BindingOutcome::Shortfall(vec![Shortfall::CapacityExceeded {
                store: "small".into(),
                need_bytes: 2_000_000,
                remaining_bytes: 1_000_000,
            }])
        );

        let app = r#"
[storage.needs.alpha]
kind = "kv_scoped"
scope = "world"
max_bytes = 700

[storage.needs.beta]
kind = "kv_scoped"
scope = "world"
max_bytes = 700
"#;
        let plane = r#"
[storage.stores.small]
backend = "redb"
kinds = ["kv_scoped"]
max_bytes = 1000
durability = "sync_local"

[storage.bindings]
alpha = "small"
beta = "small"
"#;
        let report = check(app, plane);
        assert_eq!(report.bound_store("alpha"), Some("small"));
        assert_eq!(
            report.outcomes["beta"],
            BindingOutcome::Shortfall(vec![Shortfall::CapacityExceeded {
                store: "small".into(),
                need_bytes: 700,
                remaining_bytes: 300,
            }])
        );
    }

    #[test]
    fn a_journal_has_no_fixed_footprint_to_capacity_check() {
        // Oracle (#21498 slice 2): a journal bound to a store whose
        // capacity is smaller than any single entry still binds —
        // journal size is governed by retention, not a declared
        // footprint, so capacity never shortfalls it.
        let plane = r#"
[storage.stores.tiny]
backend = "redb"
kinds = ["durable_journal"]
orderings = ["strict_chain"]
max_bytes = 1024
durability = "replicated_quorum"

[storage.bindings]
match_log = "tiny"
"#;
        let report = check(APP, plane);
        assert_eq!(report.bound_store("match_log"), Some("tiny"));
    }

    #[test]
    fn a_shortfalling_need_does_not_consume_capacity() {
        // Oracle (#21498 slice 2): a need that falls short for a
        // non-capacity reason leaves the store's capacity whole for
        // the needs checked after it.
        let app = r#"
[storage.needs.alpha]
kind = "kv_scoped"
scope = "world"
max_bytes = 900
atomic_batch = true

[storage.needs.beta]
kind = "kv_scoped"
scope = "world"
max_bytes = 900
"#;
        let plane = r#"
[storage.stores.small]
backend = "redb"
kinds = ["kv_scoped"]
max_bytes = 1000
durability = "sync_local"

[storage.bindings]
alpha = "small"
beta = "small"
"#;
        let report = check(app, plane);
        assert!(matches!(
            report.outcomes["alpha"],
            BindingOutcome::Shortfall(_)
        ));
        assert_eq!(report.bound_store("beta"), Some("small"));
    }

    #[test]
    fn bindings_for_undeclared_needs_are_orphans() {
        // Oracle (#21498 slice 2): a binding naming a need the app
        // never declared is listed as an orphan and does not change
        // any declared need's outcome.
        let plane = PLANE.replace(
            "render_buf = \"session_mem\"",
            "render_buf = \"session_mem\"\ntypo_need = \"hub_pg\"",
        );
        let report = check(APP, &plane);
        assert_eq!(report.orphan_bindings, vec!["typo_need".to_string()]);
        assert_eq!(report.shortfall_count(), 0);
    }

    #[test]
    fn a_document_without_the_sections_declares_an_empty_plane() {
        // Oracle (#21498 slice 2): a plane document with no storage
        // sections parses to an empty plane, and every declared
        // need then reports NoBinding against it.
        for source in ["", "[operator]\nname = \"hub\"\n", "[storage]\n"] {
            let plane = storage_plane_from_toml(source).expect("parses");
            assert!(plane.stores.is_empty());
            assert!(plane.bindings.is_empty());
        }
        let needs = storage_needs_from_app_toml(APP).unwrap();
        let report = bind_storage_needs(&needs, &StoragePlane::default());
        assert_eq!(report.shortfall_count(), 4);
        assert!(!report.is_launch_ready(&needs));
    }

    #[test]
    fn plane_documents_are_refused_for_operator_typos() {
        // Oracle (#21498 slice 2): unknown backends and kinds,
        // duplicate or empty kind lists, bindings to undeclared
        // stores, and mistyped fields are each refused with the
        // error that names the problem, never silently dropped.
        let store = |body: &str| format!("[storage.stores.s]\n{body}");
        assert!(matches!(
            storage_plane_from_toml(&store(
                "backend = \"tape\"\nkinds = [\"kv_scoped\"]\ndurability = \"sync_local\"\n"
            ))
            .unwrap_err(),
            StorageBindingError::UnknownBackend { .. }
        ));
        assert!(matches!(
            storage_plane_from_toml(&store(
                "backend = \"redb\"\nkinds = [\"tape_archive\"]\ndurability = \"sync_local\"\n"
            ))
            .unwrap_err(),
            StorageBindingError::UnknownKind { .. }
        ));
        assert!(matches!(
            storage_plane_from_toml(&store(
                "backend = \"redb\"\nkinds = [\"kv_scoped\", \"kv_scoped\"]\ndurability = \"sync_local\"\n"
            ))
            .unwrap_err(),
            StorageBindingError::DuplicateKind { .. }
        ));
        assert!(matches!(
            storage_plane_from_toml(&store(
                "backend = \"redb\"\nkinds = []\ndurability = \"sync_local\"\n"
            ))
            .unwrap_err(),
            StorageBindingError::EmptyKinds { .. }
        ));
        assert!(matches!(
            storage_plane_from_toml(&store(
                "kinds = [\"kv_scoped\"]\ndurability = \"sync_local\"\n"
            ))
            .unwrap_err(),
            StorageBindingError::MissingField {
                field: "backend",
                ..
            }
        ));
        assert!(matches!(
            storage_plane_from_toml(&store(
                "backend = \"redb\"\nkinds = [\"kv_scoped\"]\ndurability = \"sync_local\"\nmax_bytes = \"1gb\"\n"
            ))
            .unwrap_err(),
            StorageBindingError::InvalidValue {
                field: "max_bytes",
                ..
            }
        ));
        let bad_binding = format!(
            "{}\n[storage.bindings]\nprefs = \"nope\"\n",
            store("backend = \"redb\"\nkinds = [\"kv_scoped\"]\ndurability = \"sync_local\"\n")
        );
        assert!(matches!(
            storage_plane_from_toml(&bad_binding).unwrap_err(),
            StorageBindingError::UnknownStore { .. }
        ));
        assert!(matches!(
            storage_plane_from_toml("[storage.stores.\"Bad Name\"]\n").unwrap_err(),
            StorageBindingError::InvalidName(_)
        ));
        assert!(matches!(
            storage_plane_from_toml("[storage]\nstores = [1]\n").unwrap_err(),
            StorageBindingError::NotATable("storage.stores")
        ));
    }

    #[test]
    fn a_journal_on_a_store_without_its_ordering_is_a_shortfall() {
        // Oracle (#23162): the binding fails closed on journal
        // ordering. A store that lists no orderings keeps none, so a
        // strict-chain journal bound to it falls short and blocks
        // launch; a store that keeps only causal DAGs falls short
        // the same way, naming the ordering the journal wanted.
        let needs = storage_needs_from_app_toml(APP).expect("app parses");
        for offered in ["", "orderings = []\n", "orderings = [\"causal_dag\"]\n"] {
            let plane = PLANE.replace("orderings = [\"strict_chain\"]\n", offered);
            let report = check(APP, &plane);
            assert_eq!(
                report.outcomes["match_log"],
                BindingOutcome::Shortfall(vec![Shortfall::OrderingNotOffered {
                    store: "hub_pg".into(),
                    wanted: JournalOrdering::StrictChain,
                }]),
                "offered {offered:?}"
            );
            assert!(!report.is_launch_ready(&needs), "offered {offered:?}");
            // Only the journal is affected: the key-value need on
            // the same store still binds.
            assert_eq!(report.bound_store("prefs"), Some("hub_pg"));
        }
    }

    #[test]
    fn a_store_that_keeps_both_orderings_serves_either_journal() {
        // Oracle (#23162): a store listing both orderings serves a
        // strict-chain journal and a causal-DAG journal alike, and
        // the shortfall names the ordering in its message.
        let plane = PLANE.replace(
            "orderings = [\"strict_chain\"]",
            "orderings = [\"causal_dag\", \"strict_chain\"]",
        );
        assert_eq!(check(APP, &plane).bound_store("match_log"), Some("hub_pg"));
        let dag_app = APP.replace("ordering = \"strict_chain\"", "ordering = \"causal_dag\"");
        assert_eq!(
            check(&dag_app, &plane).bound_store("match_log"),
            Some("hub_pg")
        );
        let report = check(&dag_app, PLANE);
        let BindingOutcome::Shortfall(reasons) = &report.outcomes["match_log"] else {
            panic!("a causal-DAG journal on a strict-chain store must fall short");
        };
        assert_eq!(
            reasons.iter().map(ToString::to_string).collect::<Vec<_>>(),
            ["store hub_pg does not keep causal_dag journal ordering"]
        );
    }

    #[test]
    fn mistyped_orderings_are_refused() {
        // Oracle (#23162): an unknown, repeated or mistyped ordering
        // is refused, never dropped, so a typo cannot quietly turn
        // an intended offer into the fail-closed default.
        let store = |orderings: &str| {
            format!(
                "[storage.stores.s]\nbackend = \"redb\"\nkinds = [\"durable_journal\"]\ndurability = \"sync_local\"\norderings = {orderings}\n"
            )
        };
        for bad in [
            "[\"linear\"]",
            "[\"strict_chain\", \"strict_chain\"]",
            "\"strict_chain\"",
            "[1]",
        ] {
            assert!(
                matches!(
                    storage_plane_from_toml(&store(bad)).unwrap_err(),
                    StorageBindingError::InvalidValue {
                        field: "orderings",
                        ..
                    }
                ),
                "orderings = {bad}"
            );
        }
        let plane = storage_plane_from_toml(&store("[\"causal_dag\"]")).expect("plane parses");
        assert_eq!(
            plane.stores["s"].orderings,
            BTreeSet::from([JournalOrdering::CausalDag])
        );
        for ordering in JournalOrdering::ALL {
            assert_eq!(JournalOrdering::parse(ordering.as_str()), Some(ordering));
        }
    }

    #[test]
    fn backend_and_durability_names_round_trip() {
        // Oracle (#21498 slice 2): every backend and durability
        // name parses back to itself, and durability levels order
        // ephemeral < sync_local < replicated_quorum.
        for backend in StoreBackend::ALL {
            assert_eq!(StoreBackend::parse(backend.as_str()), Some(backend));
            assert_eq!(backend.to_string(), backend.as_str());
        }
        assert_eq!(StoreBackend::parse("sqlite"), None);
        for level in StoreDurability::ALL {
            assert_eq!(StoreDurability::parse(level.as_str()), Some(level));
        }
        assert!(StoreDurability::Ephemeral < StoreDurability::SyncLocal);
        assert!(StoreDurability::SyncLocal < StoreDurability::ReplicatedQuorum);
        assert_eq!(STORAGE_BINDING_SCHEMA, "id.storage-binding/v1");
    }
}
