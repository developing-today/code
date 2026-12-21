//! The `[storage.needs]` section of an app's `app.toml`: the
//! `id.storage-needs/v1` declaration contract (#21498, first slice).
//!
//! An app says what storage *guarantees* it needs, never where its
//! data lives. Each named need has a `kind`:
//!
//! - `durable_journal`: an append-only log that survives restarts.
//! - `blob_quota`: a bounded set of content-addressed objects.
//! - `kv_scoped`: a small scoped key-value store.
//! - `ephemeral_session_scratch`: bounded scratch space that is
//!   always wiped when the session ends.
//!
//! The operator's storage plane chooses the backing store for each
//! need (local redb or iroh, `IndexedDB`, SQLite, D1, R2 and so on), so
//! the same app runs on a laptop, in a browser or on a hosted hub
//! without code changes. That only holds if the declaration names no
//! location, so a need that carries a path or a backend name is
//! refused outright rather than ignored. Host filesystem access is a
//! separate, explicit capability and is never implied by this section.
//!
//! This module is the contract only: it parses and validates the
//! section into [`StorageNeeds`]. Binding needs to an operator's
//! stores and the pre-flight shortfall report are later slices.
//!
//! ```toml
//! [storage.needs.match_log]
//! kind = "durable_journal"
//! scope = "world_run"
//! ordering = "strict_chain"
//! max_entry_bytes = 16384
//! retention = "forever"
//!
//! [storage.needs.render_buf]
//! kind = "ephemeral_session_scratch"
//! max_bytes = 16777216
//! required = false
//! ```

use std::collections::BTreeMap;
use std::fmt;

/// Schema name of the declaration contract this module implements.
pub const STORAGE_NEEDS_SCHEMA: &str = "id.storage-needs/v1";

/// Longest accepted need name, in bytes.
pub const MAX_NEED_NAME_BYTES: usize = 64;

/// Field names that would tie a need to a location or a backend. A
/// need carrying one is refused with [`StorageNeedsError::LocationField`],
/// because the operator, not the app, picks where data lives.
pub const LOCATION_FIELDS: &[&str] = &[
    "path",
    "paths",
    "dir",
    "directory",
    "file",
    "filename",
    "backend",
    "store",
    "database",
    "db",
    "bucket",
    "table",
    "url",
    "uri",
    "host",
];

/// The four kinds of storage need (#21498).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NeedKind {
    /// An append-only log that survives restarts.
    DurableJournal,
    /// A bounded set of content-addressed objects.
    BlobQuota,
    /// A small scoped key-value store.
    KvScoped,
    /// Bounded scratch space wiped when the session ends.
    EphemeralSessionScratch,
}

impl NeedKind {
    /// Every kind, in declaration order.
    pub const ALL: [Self; 4] = [
        Self::DurableJournal,
        Self::BlobQuota,
        Self::KvScoped,
        Self::EphemeralSessionScratch,
    ];

    /// The kind's name as `app.toml` spells it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DurableJournal => "durable_journal",
            Self::BlobQuota => "blob_quota",
            Self::KvScoped => "kv_scoped",
            Self::EphemeralSessionScratch => "ephemeral_session_scratch",
        }
    }

    /// Parses a kind name.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == name)
    }

    /// Whether data in a need of this kind outlives the session.
    pub const fn is_durable(self) -> bool {
        !matches!(self, Self::EphemeralSessionScratch)
    }
}

impl fmt::Display for NeedKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Who shares a journal's entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JournalScope {
    /// One run of a world.
    WorldRun,
    /// One user, across worlds.
    User,
    /// One session.
    Session,
    /// A composite key the app supplies.
    Composite,
}

/// How a journal orders its entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum JournalOrdering {
    /// One linear chain.
    StrictChain,
    /// A causal DAG; concurrent appends may branch.
    CausalDag,
}

impl JournalOrdering {
    /// Every ordering, in declaration order.
    pub const ALL: [Self; 2] = [Self::StrictChain, Self::CausalDag];

    /// The ordering's name as a declaration spells it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::StrictChain => "strict_chain",
            Self::CausalDag => "causal_dag",
        }
    }

    /// Parses an ordering name.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|ordering| ordering.as_str() == name)
    }
}

/// How long a journal keeps its entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retention {
    /// Entries are never dropped.
    Forever,
    /// Entries older than this many days may be dropped.
    Days(u64),
    /// The journal may be compacted once it holds this many entries.
    CompactAfter(u64),
}

/// A durability preference; the operator may offer more, never less.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Durability {
    /// Synced to local storage before an append is acknowledged.
    SyncLocal,
    /// Replicated to a quorum before an append is acknowledged.
    ReplicatedQuorum,
}

/// Who shares a blob set or a key-value store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SharedScope {
    /// One world.
    World,
    /// One user, across worlds.
    User,
    /// One user within one world.
    WorldUser,
}

/// Who may read a blob set's objects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlobAccess {
    /// Only the world itself.
    PrivateWorld,
    /// Peers the world authorizes.
    SharedAuthorized,
    /// Anyone; identical content is deduplicated across worlds.
    PublicDedup,
}

/// The kind-specific terms of one need.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NeedSpec {
    /// `kind = "durable_journal"`.
    DurableJournal {
        /// Who shares the journal.
        scope: JournalScope,
        /// How entries are ordered.
        ordering: JournalOrdering,
        /// Largest single entry, in bytes.
        max_entry_bytes: u64,
        /// How long entries are kept.
        retention: Retention,
        /// Durability preference, if the app states one.
        durability: Option<Durability>,
    },
    /// `kind = "blob_quota"`.
    BlobQuota {
        /// Who shares the blob set.
        scope: SharedScope,
        /// Total bytes across all objects.
        max_total_bytes: u64,
        /// Largest single object, in bytes; never above the total.
        max_object_bytes: u64,
        /// Who may read objects.
        access: BlobAccess,
        /// Whether the app reads byte ranges of objects.
        range_read: bool,
    },
    /// `kind = "kv_scoped"`.
    KvScoped {
        /// Who shares the store.
        scope: SharedScope,
        /// Total bytes the store may hold.
        max_bytes: u64,
        /// Whether the app needs atomic multi-key writes.
        atomic_batch: bool,
    },
    /// `kind = "ephemeral_session_scratch"`. It never survives a
    /// restart, so the declaration cannot ask it to.
    EphemeralSessionScratch {
        /// Scratch bytes the session may use.
        max_bytes: u64,
    },
}

impl NeedSpec {
    /// The kind of this need.
    pub const fn kind(&self) -> NeedKind {
        match self {
            Self::DurableJournal { .. } => NeedKind::DurableJournal,
            Self::BlobQuota { .. } => NeedKind::BlobQuota,
            Self::KvScoped { .. } => NeedKind::KvScoped,
            Self::EphemeralSessionScratch { .. } => NeedKind::EphemeralSessionScratch,
        }
    }
}

/// One named need.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorageNeed {
    /// The kind-specific terms.
    pub spec: NeedSpec,
    /// Whether the app cannot run without it. Defaults to `true`, so
    /// an operator that cannot satisfy an unmarked need refuses the
    /// app rather than launching it without storage it expects.
    pub required: bool,
}

/// A parsed `[storage.needs]` section, keyed by need name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StorageNeeds {
    /// Needs by name, in name order.
    pub needs: BTreeMap<String, StorageNeed>,
}

impl StorageNeeds {
    /// Whether the app declares no storage needs.
    pub fn is_empty(&self) -> bool {
        self.needs.is_empty()
    }

    /// Names of the needs the app cannot run without.
    pub fn required(&self) -> impl Iterator<Item = &str> {
        self.needs
            .iter()
            .filter(|(_, need)| need.required)
            .map(|(name, _)| name.as_str())
    }

    /// Whether every declared need is session scratch, so nothing the
    /// app stores outlives a session.
    pub fn is_ephemeral_only(&self) -> bool {
        self.needs
            .values()
            .all(|need| !need.spec.kind().is_durable())
    }
}

/// Why a `[storage.needs]` section was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StorageNeedsError {
    /// The document is not valid TOML.
    Toml(String),
    /// `storage` or `storage.needs` is not a table.
    NotATable(&'static str),
    /// A need name is empty, too long, or not `[a-z][a-z0-9_]*`.
    InvalidName(String),
    /// A need's entry is not a table.
    NeedNotATable(String),
    /// A need has no `kind`.
    MissingKind(String),
    /// A need names a kind this contract does not define.
    UnknownKind {
        /// The need.
        need: String,
        /// The kind it named.
        kind: String,
    },
    /// A need carries a field that names a location or a backend.
    LocationField {
        /// The need.
        need: String,
        /// The field.
        field: String,
    },
    /// A need carries a field its kind does not define.
    UnknownField {
        /// The need.
        need: String,
        /// The field.
        field: String,
    },
    /// A field the kind requires is absent.
    MissingField {
        /// The need.
        need: String,
        /// The field.
        field: &'static str,
    },
    /// A field has the wrong type or an unknown value.
    InvalidValue {
        /// The need.
        need: String,
        /// The field.
        field: &'static str,
        /// What the field accepts.
        expected: &'static str,
    },
    /// A blob need's largest object exceeds its total.
    ObjectExceedsTotal {
        /// The need.
        need: String,
    },
    /// Session scratch was declared to survive a restart.
    ScratchSurvivesRestart {
        /// The need.
        need: String,
    },
}

impl fmt::Display for StorageNeedsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Toml(err) => write!(f, "app.toml did not parse: {err}"),
            Self::NotATable(what) => write!(f, "{what} must be a table"),
            Self::InvalidName(name) => write!(
                f,
                "storage need name {name:?} must be 1 to {MAX_NEED_NAME_BYTES} bytes of [a-z0-9_], starting with a letter"
            ),
            Self::NeedNotATable(need) => write!(f, "storage need {need} must be a table"),
            Self::MissingKind(need) => write!(f, "storage need {need} has no kind"),
            Self::UnknownKind { need, kind } => write!(
                f,
                "storage need {need} has unknown kind {kind:?} (expected durable_journal, blob_quota, kv_scoped or ephemeral_session_scratch)"
            ),
            Self::LocationField { need, field } => write!(
                f,
                "storage need {need} names a location or backend in {field:?}; apps declare needs and the operator chooses where they live"
            ),
            Self::UnknownField { need, field } => {
                write!(f, "storage need {need} has unknown field {field:?}")
            }
            Self::MissingField { need, field } => {
                write!(f, "storage need {need} is missing {field}")
            }
            Self::InvalidValue {
                need,
                field,
                expected,
            } => write!(f, "storage need {need}: {field} must be {expected}"),
            Self::ObjectExceedsTotal { need } => write!(
                f,
                "storage need {need}: max_object_bytes exceeds max_total_bytes"
            ),
            Self::ScratchSurvivesRestart { need } => write!(
                f,
                "storage need {need}: session scratch never survives a restart"
            ),
        }
    }
}

impl std::error::Error for StorageNeedsError {}

/// Reads the `[storage.needs]` section of an `app.toml` document.
///
/// A document without the section declares no needs and yields an
/// empty [`StorageNeeds`]. Other sections of the document are not
/// examined.
///
/// # Errors
///
/// Returns [`StorageNeedsError`] when the document is not TOML, the
/// section is malformed, a need name is invalid, a need names an
/// unknown kind, a location or backend field, or a field its kind does
/// not define, a required field is missing or has the wrong type, a
/// size is zero, a blob object limit exceeds its total, or session
/// scratch is declared to survive a restart.
pub fn storage_needs_from_app_toml(source: &str) -> Result<StorageNeeds, StorageNeedsError> {
    let document: toml::Table =
        toml::from_str(source).map_err(|err| StorageNeedsError::Toml(err.to_string()))?;
    let Some(storage) = document.get("storage") else {
        return Ok(StorageNeeds::default());
    };
    let storage = storage
        .as_table()
        .ok_or(StorageNeedsError::NotATable("storage"))?;
    let Some(needs) = storage.get("needs") else {
        return Ok(StorageNeeds::default());
    };
    let needs = needs
        .as_table()
        .ok_or(StorageNeedsError::NotATable("storage.needs"))?;
    let mut parsed = BTreeMap::new();
    for (name, entry) in needs {
        validate_name(name)?;
        let entry = entry
            .as_table()
            .ok_or_else(|| StorageNeedsError::NeedNotATable(name.clone()))?;
        parsed.insert(name.clone(), parse_need(name, entry)?);
    }
    Ok(StorageNeeds { needs: parsed })
}

fn validate_name(name: &str) -> Result<(), StorageNeedsError> {
    let mut bytes = name.bytes();
    let starts_with_letter = bytes.next().is_some_and(|b| b.is_ascii_lowercase());
    let rest_ok = bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    if starts_with_letter && rest_ok && name.len() <= MAX_NEED_NAME_BYTES {
        Ok(())
    } else {
        Err(StorageNeedsError::InvalidName(name.to_owned()))
    }
}

/// Fields every kind accepts.
const COMMON_FIELDS: &[&str] = &["kind", "required"];

const fn kind_fields(kind: NeedKind) -> &'static [&'static str] {
    match kind {
        NeedKind::DurableJournal => &[
            "scope",
            "ordering",
            "max_entry_bytes",
            "retention",
            "durability",
        ],
        NeedKind::BlobQuota => &[
            "scope",
            "max_total_bytes",
            "max_object_bytes",
            "access",
            "range_read",
        ],
        NeedKind::KvScoped => &["scope", "max_bytes", "atomic_batch"],
        NeedKind::EphemeralSessionScratch => &["max_bytes", "survives_restart"],
    }
}

fn parse_need(name: &str, entry: &toml::Table) -> Result<StorageNeed, StorageNeedsError> {
    // A location field is refused before anything else, including a
    // missing or unknown kind, so the reason names the real problem.
    if let Some(field) = entry
        .keys()
        .find(|field| LOCATION_FIELDS.contains(&field.as_str()))
    {
        return Err(StorageNeedsError::LocationField {
            need: name.to_owned(),
            field: field.clone(),
        });
    }
    let kind_name = match entry.get("kind") {
        None => return Err(StorageNeedsError::MissingKind(name.to_owned())),
        Some(toml::Value::String(kind)) => kind,
        Some(_) => {
            return Err(StorageNeedsError::InvalidValue {
                need: name.to_owned(),
                field: "kind",
                expected: "a string",
            });
        }
    };
    let kind = NeedKind::parse(kind_name).ok_or_else(|| StorageNeedsError::UnknownKind {
        need: name.to_owned(),
        kind: kind_name.clone(),
    })?;
    let allowed = kind_fields(kind);
    if let Some(field) = entry.keys().find(|field| {
        !COMMON_FIELDS.contains(&field.as_str()) && !allowed.contains(&field.as_str())
    }) {
        return Err(StorageNeedsError::UnknownField {
            need: name.to_owned(),
            field: field.clone(),
        });
    }
    let fields = Fields { need: name, entry };
    let required = fields.optional_bool("required")?.unwrap_or(true);
    let spec = match kind {
        NeedKind::DurableJournal => NeedSpec::DurableJournal {
            scope: fields.choice(
                "scope",
                "one of world_run, user, session, composite",
                &[
                    ("world_run", JournalScope::WorldRun),
                    ("user", JournalScope::User),
                    ("session", JournalScope::Session),
                    ("composite", JournalScope::Composite),
                ],
            )?,
            ordering: fields.choice(
                "ordering",
                "one of strict_chain, causal_dag",
                &[
                    ("strict_chain", JournalOrdering::StrictChain),
                    ("causal_dag", JournalOrdering::CausalDag),
                ],
            )?,
            max_entry_bytes: fields.size("max_entry_bytes")?,
            retention: fields.retention()?,
            durability: fields.optional_choice(
                "durability",
                "one of sync_local, replicated_quorum",
                &[
                    ("sync_local", Durability::SyncLocal),
                    ("replicated_quorum", Durability::ReplicatedQuorum),
                ],
            )?,
        },
        NeedKind::BlobQuota => {
            let max_total_bytes = fields.size("max_total_bytes")?;
            let max_object_bytes = fields.size("max_object_bytes")?;
            if max_object_bytes > max_total_bytes {
                return Err(StorageNeedsError::ObjectExceedsTotal {
                    need: name.to_owned(),
                });
            }
            NeedSpec::BlobQuota {
                scope: fields.shared_scope()?,
                max_total_bytes,
                max_object_bytes,
                access: fields.choice(
                    "access",
                    "one of private_world, shared_authorized, public_dedup",
                    &[
                        ("private_world", BlobAccess::PrivateWorld),
                        ("shared_authorized", BlobAccess::SharedAuthorized),
                        ("public_dedup", BlobAccess::PublicDedup),
                    ],
                )?,
                range_read: fields.optional_bool("range_read")?.unwrap_or(false),
            }
        }
        NeedKind::KvScoped => NeedSpec::KvScoped {
            scope: fields.shared_scope()?,
            max_bytes: fields.size("max_bytes")?,
            atomic_batch: fields.optional_bool("atomic_batch")?.unwrap_or(false),
        },
        NeedKind::EphemeralSessionScratch => {
            if fields.optional_bool("survives_restart")? == Some(true) {
                return Err(StorageNeedsError::ScratchSurvivesRestart {
                    need: name.to_owned(),
                });
            }
            NeedSpec::EphemeralSessionScratch {
                max_bytes: fields.size("max_bytes")?,
            }
        }
    };
    Ok(StorageNeed { spec, required })
}

/// Typed access to one need's fields, with errors that name the need.
struct Fields<'a> {
    need: &'a str,
    entry: &'a toml::Table,
}

impl Fields<'_> {
    fn invalid(&self, field: &'static str, expected: &'static str) -> StorageNeedsError {
        StorageNeedsError::InvalidValue {
            need: self.need.to_owned(),
            field,
            expected,
        }
    }

    fn missing(&self, field: &'static str) -> StorageNeedsError {
        StorageNeedsError::MissingField {
            need: self.need.to_owned(),
            field,
        }
    }

    fn optional_bool(&self, field: &'static str) -> Result<Option<bool>, StorageNeedsError> {
        match self.entry.get(field) {
            None => Ok(None),
            Some(toml::Value::Boolean(value)) => Ok(Some(*value)),
            Some(_) => Err(self.invalid(field, "true or false")),
        }
    }

    fn size(&self, field: &'static str) -> Result<u64, StorageNeedsError> {
        match self.entry.get(field) {
            None => Err(self.missing(field)),
            Some(toml::Value::Integer(value)) => u64::try_from(*value)
                .ok()
                .filter(|size| *size > 0)
                .ok_or_else(|| self.invalid(field, "a positive integer")),
            Some(_) => Err(self.invalid(field, "a positive integer")),
        }
    }

    fn optional_choice<T: Copy>(
        &self,
        field: &'static str,
        expected: &'static str,
        choices: &[(&str, T)],
    ) -> Result<Option<T>, StorageNeedsError> {
        let Some(value) = self.entry.get(field) else {
            return Ok(None);
        };
        let toml::Value::String(value) = value else {
            return Err(self.invalid(field, expected));
        };
        choices
            .iter()
            .find(|(name, _)| *name == value.as_str())
            .map(|(_, choice)| Some(*choice))
            .ok_or_else(|| self.invalid(field, expected))
    }

    fn choice<T: Copy>(
        &self,
        field: &'static str,
        expected: &'static str,
        choices: &[(&str, T)],
    ) -> Result<T, StorageNeedsError> {
        self.optional_choice(field, expected, choices)?
            .ok_or_else(|| self.missing(field))
    }

    fn shared_scope(&self) -> Result<SharedScope, StorageNeedsError> {
        self.choice(
            "scope",
            "one of world, user, world_user",
            &[
                ("world", SharedScope::World),
                ("user", SharedScope::User),
                ("world_user", SharedScope::WorldUser),
            ],
        )
    }

    fn retention(&self) -> Result<Retention, StorageNeedsError> {
        const EXPECTED: &str = "\"forever\", \"days(N)\" or \"compact_after(N)\" with N at least 1";
        let value = match self.entry.get("retention") {
            None => return Err(self.missing("retention")),
            Some(toml::Value::String(value)) => value.as_str(),
            Some(_) => return Err(self.invalid("retention", EXPECTED)),
        };
        if value == "forever" {
            return Ok(Retention::Forever);
        }
        let count = |prefix: &str| {
            value
                .strip_prefix(prefix)
                .and_then(|rest| rest.strip_suffix(')'))
                .filter(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|digits| digits.parse::<u64>().ok())
                .filter(|n| *n >= 1)
        };
        if let Some(days) = count("days(") {
            Ok(Retention::Days(days))
        } else if let Some(entries) = count("compact_after(") {
            Ok(Retention::CompactAfter(entries))
        } else {
            Err(self.invalid("retention", EXPECTED))
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    const RESEARCH_EXAMPLE: &str = r#"
[app]
name = "checkers"

[storage.needs.match_log]
kind = "durable_journal"
scope = "world_run"
ordering = "strict_chain"
max_entry_bytes = 16384
retention = "forever"
durability = "sync_local"
required = true

[storage.needs.sprites]
kind = "blob_quota"
scope = "world"
max_total_bytes = 52428800
max_object_bytes = 4194304
access = "shared_authorized"
range_read = true
required = true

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

    fn need(source: &str) -> Result<StorageNeed, StorageNeedsError> {
        let doc = format!("[storage.needs.n]\n{source}");
        storage_needs_from_app_toml(&doc).map(|needs| needs.needs["n"].clone())
    }

    #[test]
    fn the_research_example_parses_into_four_typed_needs() {
        let needs = storage_needs_from_app_toml(RESEARCH_EXAMPLE).expect("parses");
        assert_eq!(needs.needs.len(), 4);
        assert_eq!(
            needs.needs["match_log"],
            StorageNeed {
                spec: NeedSpec::DurableJournal {
                    scope: JournalScope::WorldRun,
                    ordering: JournalOrdering::StrictChain,
                    max_entry_bytes: 16384,
                    retention: Retention::Forever,
                    durability: Some(Durability::SyncLocal),
                },
                required: true,
            }
        );
        assert_eq!(
            needs.needs["sprites"].spec,
            NeedSpec::BlobQuota {
                scope: SharedScope::World,
                max_total_bytes: 52_428_800,
                max_object_bytes: 4_194_304,
                access: BlobAccess::SharedAuthorized,
                range_read: true,
            }
        );
        assert_eq!(
            needs.needs["prefs"],
            StorageNeed {
                spec: NeedSpec::KvScoped {
                    scope: SharedScope::WorldUser,
                    max_bytes: 65536,
                    atomic_batch: true,
                },
                required: false,
            }
        );
        assert_eq!(
            needs.needs["render_buf"].spec,
            NeedSpec::EphemeralSessionScratch {
                max_bytes: 16_777_216
            }
        );
        assert_eq!(
            needs.required().collect::<Vec<_>>(),
            vec!["match_log", "sprites"]
        );
        assert!(!needs.is_ephemeral_only());
    }

    #[test]
    fn a_document_without_the_section_declares_nothing() {
        for source in ["", "[app]\nname = \"cli\"\n", "[storage]\n"] {
            let needs = storage_needs_from_app_toml(source).expect("parses");
            assert!(needs.is_empty());
            assert!(needs.is_ephemeral_only());
        }
    }

    #[test]
    fn required_defaults_to_true_and_optional_flags_to_false() {
        let parsed = need("kind = \"kv_scoped\"\nscope = \"user\"\nmax_bytes = 10\n").unwrap();
        assert!(parsed.required);
        assert_eq!(
            parsed.spec,
            NeedSpec::KvScoped {
                scope: SharedScope::User,
                max_bytes: 10,
                atomic_batch: false,
            }
        );
        let blob = need(
            "kind = \"blob_quota\"\nscope = \"user\"\nmax_total_bytes = 10\nmax_object_bytes = 10\naccess = \"private_world\"\n",
        )
        .unwrap();
        assert!(matches!(
            blob.spec,
            NeedSpec::BlobQuota {
                range_read: false,
                ..
            }
        ));
    }

    #[test]
    fn a_path_or_backend_field_is_refused_whatever_else_is_wrong() {
        for field in LOCATION_FIELDS {
            for kind in ["kv_scoped", "no_such_kind"] {
                let source = format!("kind = \"{kind}\"\n{field} = \"~/.myapp/state\"\n");
                assert_eq!(
                    need(&source).unwrap_err(),
                    StorageNeedsError::LocationField {
                        need: "n".into(),
                        field: (*field).into(),
                    },
                    "{field} with kind {kind}"
                );
            }
        }
        let no_kind = need("path = \"/tmp/cache\"\n").unwrap_err();
        assert!(matches!(no_kind, StorageNeedsError::LocationField { .. }));
        assert!(no_kind.to_string().contains("operator chooses"));
    }

    #[test]
    fn unknown_kinds_and_fields_are_refused() {
        assert_eq!(
            need("max_bytes = 1\n").unwrap_err(),
            StorageNeedsError::MissingKind("n".into())
        );
        assert_eq!(
            need("kind = \"tape_archive\"\n").unwrap_err(),
            StorageNeedsError::UnknownKind {
                need: "n".into(),
                kind: "tape_archive".into(),
            }
        );
        assert!(matches!(
            need("kind = 3\n").unwrap_err(),
            StorageNeedsError::InvalidValue { field: "kind", .. }
        ));
        // A field of another kind is unknown here.
        assert_eq!(
            need("kind = \"kv_scoped\"\nscope = \"user\"\nmax_bytes = 1\nrange_read = true\n")
                .unwrap_err(),
            StorageNeedsError::UnknownField {
                need: "n".into(),
                field: "range_read".into(),
            }
        );
    }

    #[test]
    fn missing_and_mistyped_fields_name_the_field() {
        assert_eq!(
            need("kind = \"kv_scoped\"\nscope = \"user\"\n").unwrap_err(),
            StorageNeedsError::MissingField {
                need: "n".into(),
                field: "max_bytes",
            }
        );
        for bad in ["0", "-5", "\"64k\"", "1.5"] {
            assert!(
                matches!(
                    need(&format!(
                        "kind = \"kv_scoped\"\nscope = \"user\"\nmax_bytes = {bad}\n"
                    ))
                    .unwrap_err(),
                    StorageNeedsError::InvalidValue {
                        field: "max_bytes",
                        ..
                    }
                ),
                "max_bytes = {bad}"
            );
        }
        assert!(matches!(
            need("kind = \"kv_scoped\"\nscope = \"galaxy\"\nmax_bytes = 1\n").unwrap_err(),
            StorageNeedsError::InvalidValue { field: "scope", .. }
        ));
        assert!(matches!(
            need("kind = \"kv_scoped\"\nscope = \"user\"\nmax_bytes = 1\nrequired = \"yes\"\n")
                .unwrap_err(),
            StorageNeedsError::InvalidValue {
                field: "required",
                ..
            }
        ));
    }

    #[test]
    fn retention_accepts_forever_days_and_compaction() {
        let journal = |retention: &str| {
            need(&format!(
                "kind = \"durable_journal\"\nscope = \"session\"\nordering = \"causal_dag\"\nmax_entry_bytes = 8\nretention = {retention}\n"
            ))
        };
        let retention_of = |parsed: StorageNeed| match parsed.spec {
            NeedSpec::DurableJournal { retention, .. } => retention,
            other => panic!("not a journal: {other:?}"),
        };
        assert_eq!(
            retention_of(journal("\"forever\"").unwrap()),
            Retention::Forever
        );
        assert_eq!(
            retention_of(journal("\"days(90)\"").unwrap()),
            Retention::Days(90)
        );
        assert_eq!(
            retention_of(journal("\"compact_after(4096)\"").unwrap()),
            Retention::CompactAfter(4096)
        );
        for bad in [
            "\"days(0)\"",
            "\"days()\"",
            "\"days(-1)\"",
            "\"days(9\"",
            "\"weeks(2)\"",
            "\"Forever\"",
            "90",
        ] {
            assert!(
                matches!(
                    journal(bad).unwrap_err(),
                    StorageNeedsError::InvalidValue {
                        field: "retention",
                        ..
                    }
                ),
                "retention = {bad}"
            );
        }
    }

    #[test]
    fn a_blob_object_limit_above_its_total_is_refused() {
        assert_eq!(
            need(
                "kind = \"blob_quota\"\nscope = \"world\"\nmax_total_bytes = 10\nmax_object_bytes = 11\naccess = \"public_dedup\"\n"
            )
            .unwrap_err(),
            StorageNeedsError::ObjectExceedsTotal { need: "n".into() }
        );
    }

    #[test]
    fn session_scratch_never_survives_a_restart() {
        assert_eq!(
            need("kind = \"ephemeral_session_scratch\"\nmax_bytes = 1\nsurvives_restart = true\n")
                .unwrap_err(),
            StorageNeedsError::ScratchSurvivesRestart { need: "n".into() }
        );
        let scratch =
            need("kind = \"ephemeral_session_scratch\"\nmax_bytes = 1\nsurvives_restart = false\n")
                .unwrap();
        assert_eq!(
            scratch.spec,
            NeedSpec::EphemeralSessionScratch { max_bytes: 1 }
        );
        let only_scratch = storage_needs_from_app_toml(
            "[storage.needs.buf]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = 1\n",
        )
        .unwrap();
        assert!(only_scratch.is_ephemeral_only());
    }

    #[test]
    fn need_names_are_lowercase_identifiers() {
        for good in ["a", "match_log", "v2_cache"] {
            assert!(validate_name(good).is_ok(), "{good}");
        }
        let long = "a".repeat(MAX_NEED_NAME_BYTES + 1);
        for bad in ["", "Match", "2cache", "match-log", "_x", long.as_str()] {
            assert_eq!(
                validate_name(bad),
                Err(StorageNeedsError::InvalidName(bad.into())),
                "{bad:?}"
            );
        }
        assert!(matches!(
            storage_needs_from_app_toml("[storage.needs.\"Bad Name\"]\nkind = \"kv_scoped\"\n")
                .unwrap_err(),
            StorageNeedsError::InvalidName(_)
        ));
    }

    #[test]
    fn malformed_sections_are_refused() {
        assert!(matches!(
            storage_needs_from_app_toml("storage = 1\n").unwrap_err(),
            StorageNeedsError::NotATable("storage")
        ));
        assert!(matches!(
            storage_needs_from_app_toml("[storage]\nneeds = [1]\n").unwrap_err(),
            StorageNeedsError::NotATable("storage.needs")
        ));
        assert!(matches!(
            storage_needs_from_app_toml("[storage.needs]\nlog = \"journal\"\n").unwrap_err(),
            StorageNeedsError::NeedNotATable(_)
        ));
        assert!(matches!(
            storage_needs_from_app_toml("[storage.needs\n").unwrap_err(),
            StorageNeedsError::Toml(_)
        ));
    }

    #[test]
    fn kind_names_round_trip() {
        for kind in NeedKind::ALL {
            assert_eq!(NeedKind::parse(kind.as_str()), Some(kind));
            assert_eq!(kind.to_string(), kind.as_str());
        }
        assert_eq!(NeedKind::parse("blob"), None);
        assert!(!NeedKind::EphemeralSessionScratch.is_durable());
        assert!(NeedKind::DurableJournal.is_durable());
        assert_eq!(STORAGE_NEEDS_SCHEMA, "id.storage-needs/v1");
    }
}
