//! External typed write pipeline core (#21521, IDEA-0569).
//!
//! This issue asks for one capability-scoped write API by which CLI
//! tools, external apps and agents submit signed records validated
//! against a versioned schema registry and routed through
//! `AppendAdmission` (idempotent, epoch-fenced). This module is the pure
//! core of that pipeline — the three checks every submission passes
//! before any store, projection or notification work happens:
//!
//! 1. **Schema registry.** A type is registered at a version with typed
//!    fields ([`SchemaRegistry::register`]). Re-registering the same
//!    version with the same definition is a no-op; with a different
//!    definition it is a conflict, so two writers can never quietly
//!    disagree about what a version means.
//! 2. **Submission validation.** [`SchemaRegistry::validate`] checks a
//!    [`Submission`] against the registered version: unknown type,
//!    unknown version, a missing required field, an undeclared field and
//!    a field of the wrong type are distinct refusals.
//! 3. **Admission ledger.** [`AdmissionLedger`] is the `AppendAdmission`
//!    contract in miniature: a submission carries an idempotency key, a
//!    payload digest and the writer epoch it was stamped in. The same
//!    key with the same digest is a duplicate and is admitted only
//!    once; the same key with a different digest is a conflict; a
//!    submission stamped in an older epoch than the ledger's current
//!    epoch is fenced off as stale. [`AdmissionLedger::advance_epoch`]
//!    only moves forward.
//!
//! Pure and I/O-free: no signing (the envelope layer's job), no HTTP or
//! CLI surface, no `WriterSet` projection and no `GraphSub` wiring — those
//! consume this core, they are not re-implemented here.

use std::collections::BTreeMap;
use std::fmt;

/// Most fields one schema version may declare.
pub const MAX_SCHEMA_FIELDS: usize = 64;
/// Longest type or field name, in bytes.
pub const MAX_NAME_BYTES: usize = 128;

/// The primitive type of one schema field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FieldType {
    /// A boolean.
    Bool,
    /// A signed 64-bit integer.
    Int,
    /// A text string.
    Text,
    /// A 32-byte key or content hash.
    Key,
}

/// One field of a schema version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldSpec {
    /// The field name.
    pub name: String,
    /// The field's type.
    pub ty: FieldType,
    /// Whether a submission must carry the field.
    pub required: bool,
}

/// One versioned type definition in the registry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchemaDef {
    /// The entity or link type name (for example `note.post`).
    pub type_name: String,
    /// The schema version. Versions start at 1.
    pub version: u32,
    /// The declared fields.
    pub fields: Vec<FieldSpec>,
}

/// Why a registration was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegisterError {
    /// The definition itself is malformed.
    Malformed(&'static str),
    /// This version is already registered with a different definition.
    VersionConflict {
        /// The type name.
        type_name: String,
        /// The conflicting version.
        version: u32,
    },
}

impl fmt::Display for RegisterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed(what) => write!(f, "malformed schema: {what}"),
            Self::VersionConflict { type_name, version } => {
                write!(
                    f,
                    "schema {type_name} v{version} already registered differently"
                )
            }
        }
    }
}

impl std::error::Error for RegisterError {}

/// A value in a submission, tagged with its primitive type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// A boolean value.
    Bool(bool),
    /// An integer value.
    Int(i64),
    /// A text value.
    Text(String),
    /// A 32-byte key or hash.
    Key([u8; 32]),
}

impl Value {
    /// The primitive type of this value.
    #[must_use]
    pub const fn ty(&self) -> FieldType {
        match self {
            Self::Bool(_) => FieldType::Bool,
            Self::Int(_) => FieldType::Int,
            Self::Text(_) => FieldType::Text,
            Self::Key(_) => FieldType::Key,
        }
    }
}

/// One typed record submitted through the external write API.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Submission {
    /// The entity or link type name.
    pub type_name: String,
    /// The schema version the writer used.
    pub version: u32,
    /// The submitted fields, by name.
    pub fields: BTreeMap<String, Value>,
}

/// Why a submission failed validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidateError {
    /// No schema is registered under this type name.
    UnknownType(String),
    /// The type is registered, but not at this version.
    UnknownVersion {
        /// The type name.
        type_name: String,
        /// The requested version.
        version: u32,
    },
    /// A required field is absent.
    MissingRequired(String),
    /// A field was submitted that the schema does not declare.
    UnknownField(String),
    /// A field's value has the wrong primitive type.
    TypeMismatch {
        /// The field name.
        field: String,
        /// The declared type.
        want: FieldType,
        /// The submitted type.
        got: FieldType,
    },
}

impl fmt::Display for ValidateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownType(t) => write!(f, "unknown type: {t}"),
            Self::UnknownVersion { type_name, version } => {
                write!(f, "unknown version: {type_name} v{version}")
            }
            Self::MissingRequired(name) => write!(f, "missing required field: {name}"),
            Self::UnknownField(name) => write!(f, "unknown field: {name}"),
            Self::TypeMismatch { field, want, got } => {
                write!(f, "field {field}: want {want:?}, got {got:?}")
            }
        }
    }
}

impl std::error::Error for ValidateError {}

/// The versioned schema registry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SchemaRegistry {
    types: BTreeMap<String, BTreeMap<u32, SchemaDef>>,
}

impl SchemaRegistry {
    /// An empty registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Register one schema version.
    ///
    /// # Errors
    ///
    /// [`RegisterError::Malformed`] for an empty or over-long type or
    /// field name, version 0, no fields, too many fields, or a repeated
    /// field name; [`RegisterError::VersionConflict`] when the version
    /// is already registered with a different definition.
    pub fn register(&mut self, def: SchemaDef) -> Result<(), RegisterError> {
        if def.type_name.is_empty() || def.type_name.len() > MAX_NAME_BYTES {
            return Err(RegisterError::Malformed("bad type name"));
        }
        if def.version == 0 {
            return Err(RegisterError::Malformed("version starts at 1"));
        }
        if def.fields.is_empty() || def.fields.len() > MAX_SCHEMA_FIELDS {
            return Err(RegisterError::Malformed("bad field count"));
        }
        let mut names = std::collections::BTreeSet::new();
        for field in &def.fields {
            if field.name.is_empty() || field.name.len() > MAX_NAME_BYTES {
                return Err(RegisterError::Malformed("bad field name"));
            }
            if !names.insert(field.name.clone()) {
                return Err(RegisterError::Malformed("duplicate field name"));
            }
        }
        let versions = self.types.entry(def.type_name.clone()).or_default();
        if let Some(existing) = versions.get(&def.version) {
            if *existing == def {
                return Ok(());
            }
            return Err(RegisterError::VersionConflict {
                type_name: def.type_name,
                version: def.version,
            });
        }
        versions.insert(def.version, def);
        Ok(())
    }

    /// One registered schema version, if any.
    #[must_use]
    pub fn get(&self, type_name: &str, version: u32) -> Option<&SchemaDef> {
        self.types
            .get(type_name)
            .and_then(|versions| versions.get(&version))
    }

    /// Every registered version of a type, oldest first. An unknown
    /// type has none.
    pub fn versions(&self, type_name: &str) -> impl Iterator<Item = &SchemaDef> {
        self.types
            .get(type_name)
            .into_iter()
            .flat_map(BTreeMap::values)
    }

    /// The highest registered version of a type, if any.
    #[must_use]
    pub fn latest_version(&self, type_name: &str) -> Option<u32> {
        self.types
            .get(type_name)
            .and_then(|v| v.keys().next_back().copied())
    }

    /// Validate a submission against the registered schema version.
    ///
    /// # Errors
    ///
    /// The first [`ValidateError`] that applies, in the order: unknown
    /// type, unknown version, unknown field, type mismatch, missing
    /// required field.
    pub fn validate(&self, sub: &Submission) -> Result<(), ValidateError> {
        let versions = self
            .types
            .get(&sub.type_name)
            .ok_or_else(|| ValidateError::UnknownType(sub.type_name.clone()))?;
        let def = versions
            .get(&sub.version)
            .ok_or_else(|| ValidateError::UnknownVersion {
                type_name: sub.type_name.clone(),
                version: sub.version,
            })?;
        for (name, value) in &sub.fields {
            let spec = def
                .fields
                .iter()
                .find(|f| &f.name == name)
                .ok_or_else(|| ValidateError::UnknownField(name.clone()))?;
            if spec.ty != value.ty() {
                return Err(ValidateError::TypeMismatch {
                    field: name.clone(),
                    want: spec.ty,
                    got: value.ty(),
                });
            }
        }
        for spec in &def.fields {
            if spec.required && !sub.fields.contains_key(&spec.name) {
                return Err(ValidateError::MissingRequired(spec.name.clone()));
            }
        }
        Ok(())
    }
}

/// What the admission ledger decided about one submission.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdmitOutcome {
    /// First admission; the value is the admission sequence number.
    Admitted(u64),
    /// The same key and digest were admitted before; the value is the
    /// original admission sequence number. Nothing was admitted again.
    Duplicate(u64),
    /// The key was used before with a different payload digest.
    Conflict,
    /// The submission's epoch is older than the ledger's current epoch.
    StaleEpoch,
}

/// The idempotent, epoch-fenced admission ledger.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AdmissionLedger {
    epoch: u64,
    next_seq: u64,
    admitted: BTreeMap<String, (u64, u64)>,
}

impl AdmissionLedger {
    /// A ledger at epoch 0 with nothing admitted.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The ledger's current epoch.
    #[must_use]
    pub const fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Move the current epoch forward. Moving it backward (or to the
    /// same value) is refused and changes nothing.
    pub const fn advance_epoch(&mut self, next: u64) -> bool {
        if next <= self.epoch {
            return false;
        }
        self.epoch = next;
        true
    }

    /// Admit one validated submission.
    ///
    /// `idempotency_key` names the submission, `payload_digest` is a
    /// digest of its canonical payload, and `epoch` is the writer epoch
    /// the submission was stamped in.
    pub fn admit(
        &mut self,
        idempotency_key: &str,
        payload_digest: u64,
        epoch: u64,
    ) -> AdmitOutcome {
        if epoch < self.epoch {
            return AdmitOutcome::StaleEpoch;
        }
        if let Some((digest, seq)) = self.admitted.get(idempotency_key) {
            if *digest == payload_digest {
                return AdmitOutcome::Duplicate(*seq);
            }
            return AdmitOutcome::Conflict;
        }
        let seq = self.next_seq;
        self.next_seq += 1;
        self.admitted
            .insert(idempotency_key.to_owned(), (payload_digest, seq));
        AdmitOutcome::Admitted(seq)
    }

    /// How many submissions have been admitted (duplicates excluded).
    #[must_use]
    pub fn admitted_count(&self) -> usize {
        self.admitted.len()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn def(version: u32) -> SchemaDef {
        SchemaDef {
            type_name: "note.post".into(),
            version,
            fields: vec![
                FieldSpec {
                    name: "title".into(),
                    ty: FieldType::Text,
                    required: true,
                },
                FieldSpec {
                    name: "likes".into(),
                    ty: FieldType::Int,
                    required: false,
                },
            ],
        }
    }

    fn sub(version: u32) -> Submission {
        let mut fields = BTreeMap::new();
        fields.insert("title".to_owned(), Value::Text("hello".into()));
        Submission {
            type_name: "note.post".into(),
            version,
            fields,
        }
    }

    #[test]
    fn registration_is_idempotent_and_conflicts_are_refused() {
        let mut r = SchemaRegistry::new();
        r.register(def(1)).unwrap();
        r.register(def(1)).unwrap();
        let mut changed = def(1);
        changed.fields.pop();
        assert_eq!(
            r.register(changed),
            Err(RegisterError::VersionConflict {
                type_name: "note.post".into(),
                version: 1,
            })
        );
        r.register(def(2)).unwrap();
        assert_eq!(r.latest_version("note.post"), Some(2));
        assert_eq!(r.latest_version("nope"), None);
        let mut bad = def(3);
        bad.version = 0;
        assert!(r.register(bad).is_err());
    }

    #[test]
    fn validation_distinguishes_each_refusal() {
        let mut r = SchemaRegistry::new();
        r.register(def(1)).unwrap();
        assert!(r.validate(&sub(1)).is_ok());
        let mut s = sub(1);
        s.type_name = "note.unknown".into();
        assert!(matches!(r.validate(&s), Err(ValidateError::UnknownType(_))));
        let s = sub(9);
        assert!(matches!(
            r.validate(&s),
            Err(ValidateError::UnknownVersion { .. })
        ));
        let mut s = sub(1);
        s.fields.remove("title");
        assert_eq!(
            r.validate(&s),
            Err(ValidateError::MissingRequired("title".into()))
        );
        let mut s = sub(1);
        s.fields.insert("extra".into(), Value::Bool(true));
        assert_eq!(
            r.validate(&s),
            Err(ValidateError::UnknownField("extra".into()))
        );
        let mut s = sub(1);
        s.fields.insert("likes".into(), Value::Text("many".into()));
        assert_eq!(
            r.validate(&s),
            Err(ValidateError::TypeMismatch {
                field: "likes".into(),
                want: FieldType::Int,
                got: FieldType::Text,
            })
        );
    }

    #[test]
    fn ledger_admits_once_dedupes_conflicts_and_fences_epochs() {
        let mut l = AdmissionLedger::new();
        assert_eq!(l.admit("k1", 42, 0), AdmitOutcome::Admitted(0));
        assert_eq!(l.admit("k1", 42, 0), AdmitOutcome::Duplicate(0));
        assert_eq!(l.admit("k1", 43, 0), AdmitOutcome::Conflict);
        assert_eq!(l.admit("k2", 42, 0), AdmitOutcome::Admitted(1));
        assert_eq!(l.admitted_count(), 2);
        assert!(l.advance_epoch(3));
        assert!(!l.advance_epoch(3));
        assert!(!l.advance_epoch(2));
        assert_eq!(l.admit("k3", 7, 2), AdmitOutcome::StaleEpoch);
        assert_eq!(l.admit("k3", 7, 3), AdmitOutcome::Admitted(2));
        // A duplicate replayed in a later epoch is still a duplicate.
        assert_eq!(l.admit("k1", 42, 3), AdmitOutcome::Duplicate(0));
    }
}
