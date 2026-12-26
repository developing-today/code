//! Schema identity, version lineage, signed cross-schema derivatives and
//! admission fan-out (#23175, IDEA-0243 and the rest of IDEA-0569).
//!
//! [`super::external_write`] holds the versioned registry, submission
//! validation and the admission ledger. This module adds the three
//! pieces that registry left out:
//!
//! 1. **Schema ids.** [`schema_id`] is the content id of a schema
//!    version's canonical encoding, so two servers that register the
//!    same definition name it the same way, and any change to a field
//!    changes the id.
//! 2. **Same-schema succession.** [`succession`] lists the `succeeds`
//!    edges between consecutive registered versions of one type. A new
//!    version of a type is never a new identity for its records; the
//!    edge is how readers find the version a record was written under.
//! 3. **Cross-schema derivatives.** Migrating a record to a different
//!    type makes a new, separately identified record. [`Derivative`]
//!    names the source record, the source and target schema ids, and
//!    the migration that produced it, and [`Derivative::sign`] wraps it
//!    in a signed envelope so its provenance is attributable. A
//!    "derivative" between two versions of the same type is refused:
//!    that is succession, not migration.
//!
//! [`WatchRegistry`] is the watcher fan-out: it maps each type to the
//! watchers that asked for it, and [`WatchRegistry::fan_out`] names the
//! watchers to notify for an admission outcome. Only a first admission
//! notifies; a duplicate, a conflict and a stale epoch change nothing a
//! watcher could see.
//!
//! [`WritePipeline`] puts the pieces in order for one submission:
//! validate against the registry, admit through the ledger under a
//! digest of the submission's canonical encoding, then fan out.
//!
//! Pure and I/O-free, like the registry: no store, transport or clock.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use ed25519_dalek::SigningKey;

use super::external_write::{
    AdmissionLedger, AdmitOutcome, FieldType, SchemaDef, SchemaRegistry, Submission, ValidateError,
    Value as FieldValue,
};
use crate::canonical_cbor::{Value, decode_canonical, encode_canonical};
use crate::hash_profile::ProfileDispatch;
use crate::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use crate::signed_envelope::{Body, Envelope, EnvelopeError, PayloadId, SUITE_ED25519};

/// Signed-envelope domain of a cross-schema derivative record.
pub const DERIVATIVE_DOMAIN: &str = "id/schema-derivative";
/// Context string of a derivative envelope.
pub const DERIVATIVE_PROFILE: &str = "schema-derivative/v1";
/// Hash profile used for schema ids and derivative payloads.
pub const LINEAGE_PROFILE: HashProfile = HashProfile::RawBlake3_256;
/// Encoding version written into every schema-id preimage and payload.
pub const LINEAGE_VERSION: u64 = 1;
/// Longest migration name, in bytes.
pub const MAX_MIGRATION_BYTES: usize = 128;

/// Why a lineage operation failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineageError {
    /// The named schema version is not registered.
    UnknownSchema {
        /// The type name.
        type_name: String,
        /// The version.
        version: u32,
    },
    /// Source and target are the same type: that is succession, not a
    /// cross-schema migration.
    SameType(String),
    /// The migration name is empty or too long.
    BadMigration,
    /// The derivative envelope is for another domain or profile.
    WrongDomain(String),
    /// The envelope is not signed by the derivative's migrator key.
    WrongSigner,
    /// The payload is not a well-formed derivative.
    Malformed(&'static str),
    /// Encoding, decoding or signature failure in the envelope layer.
    Envelope(EnvelopeError),
}

impl fmt::Display for LineageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownSchema { type_name, version } => {
                write!(f, "schema {type_name} v{version} is not registered")
            }
            Self::SameType(t) => write!(f, "{t} to {t} is succession, not a derivative"),
            Self::BadMigration => {
                write!(f, "migration name must be 1..={MAX_MIGRATION_BYTES} bytes")
            }
            Self::WrongDomain(d) => write!(f, "not a schema derivative envelope: {d}"),
            Self::WrongSigner => write!(f, "derivative is not signed by its migrator"),
            Self::Malformed(what) => write!(f, "malformed derivative: {what}"),
            Self::Envelope(error) => write!(f, "envelope: {error}"),
        }
    }
}

impl std::error::Error for LineageError {}

impl From<EnvelopeError> for LineageError {
    fn from(error: EnvelopeError) -> Self {
        Self::Envelope(error)
    }
}

const fn field_type_code(ty: FieldType) -> u64 {
    match ty {
        FieldType::Bool => 0,
        FieldType::Int => 1,
        FieldType::Text => 2,
        FieldType::Key => 3,
    }
}

/// The canonical encoding of one schema version. Fields are sorted by
/// name, so declaration order does not change the id.
///
/// # Errors
///
/// A canonical-CBOR encoding failure.
pub fn schema_preimage(def: &SchemaDef) -> Result<Vec<u8>, LineageError> {
    let mut fields: Vec<_> = def.fields.iter().collect();
    fields.sort_by(|a, b| a.name.cmp(&b.name));
    let fields = fields
        .into_iter()
        .map(|field| {
            Value::Array(vec![
                Value::Text(field.name.clone()),
                Value::UInt(field_type_code(field.ty)),
                Value::Bool(field.required),
            ])
        })
        .collect();
    let value = Value::Array(vec![
        Value::UInt(LINEAGE_VERSION),
        Value::Text(def.type_name.clone()),
        Value::UInt(u64::from(def.version)),
        Value::Array(fields),
    ]);
    encode_canonical(&value).map_err(|error| LineageError::Envelope(error.into()))
}

/// The content id of one schema version.
///
/// # Errors
///
/// An encoding or hashing failure.
pub fn schema_id(def: &SchemaDef) -> Result<ContentId, LineageError> {
    let bytes = schema_preimage(def)?;
    ContentId::of_bytes(LINEAGE_PROFILE, &bytes)
        .map_err(|error| LineageError::Envelope(error.into()))
}

fn registered<'a>(
    registry: &'a SchemaRegistry,
    type_name: &str,
    version: u32,
) -> Result<&'a SchemaDef, LineageError> {
    registry
        .get(type_name, version)
        .ok_or_else(|| LineageError::UnknownSchema {
            type_name: type_name.to_owned(),
            version,
        })
}

/// One `succeeds` edge: `to` is the next registered version of the same
/// type after `from`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Succession {
    /// The type both versions belong to.
    pub type_name: String,
    /// The earlier version.
    pub from_version: u32,
    /// The earlier version's schema id.
    pub from: ContentId,
    /// The later version.
    pub to_version: u32,
    /// The later version's schema id.
    pub to: ContentId,
}

/// The `succeeds` edges of a type, oldest first. Versions need not be
/// consecutive integers: each edge joins a version to the next one that
/// is registered. An unregistered type has no edges.
///
/// # Errors
///
/// An encoding or hashing failure.
pub fn succession(
    registry: &SchemaRegistry,
    type_name: &str,
) -> Result<Vec<Succession>, LineageError> {
    let defs: Vec<&SchemaDef> = registry.versions(type_name).collect();
    let mut edges = Vec::with_capacity(defs.len().saturating_sub(1));
    for pair in defs.windows(2) {
        let [from, to] = pair else { continue };
        edges.push(Succession {
            type_name: type_name.to_owned(),
            from_version: from.version,
            from: schema_id(from)?,
            to_version: to.version,
            to: schema_id(to)?,
        });
    }
    Ok(edges)
}

/// A record derived from another record under a different type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Derivative {
    /// Content id of the record the migration read.
    pub source_record: ContentId,
    /// Schema id the source record was written under.
    pub source_schema: ContentId,
    /// Content id of the new record the migration produced.
    pub derived_record: ContentId,
    /// Schema id the new record is written under.
    pub target_schema: ContentId,
    /// The migration's name, for example `note.post-to-article.v1`.
    pub migration: String,
    /// The key of whoever ran the migration; it signs the derivative.
    pub migrator_key: [u8; 32],
}

// Content ids are written as `[profile token, digest]`, the form the
// stream records use.
fn content_ref(id: &ContentId) -> Value {
    Value::Array(vec![
        Value::Text(id.profile().token().to_owned()),
        Value::Bytes(id.digest().to_vec()),
    ])
}

#[allow(clippy::map_err_ignore)] // intentional discard - see #30150
fn content_from(value: &Value) -> Result<ContentId, LineageError> {
    let Value::Array(parts) = value else {
        return Err(LineageError::Malformed("content id is not an array"));
    };
    let [Value::Text(token), Value::Bytes(digest)] = parts.as_slice() else {
        return Err(LineageError::Malformed(
            "content id is not [profile, digest]",
        ));
    };
    let profile =
        HashProfile::from_token(token).ok_or(LineageError::Malformed("unknown hash profile"))?;
    let digest: [u8; DIGEST_BYTES] = digest
        .as_slice()
        .try_into()
        .map_err(|_| LineageError::Malformed("content id digest is not 32 bytes"))?;
    Ok(ContentId::new(profile, digest))
}

impl Derivative {
    /// Describe a migration of `source_record` (written under
    /// `source_type` v`source_version`) to `derived_record` under
    /// `target_type` v`target_version`. Both schema versions must be
    /// registered and must be different types.
    ///
    /// # Errors
    ///
    /// [`LineageError::UnknownSchema`], [`LineageError::SameType`] or
    /// [`LineageError::BadMigration`].
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        registry: &SchemaRegistry,
        (source_type, source_version): (&str, u32),
        source_record: ContentId,
        (target_type, target_version): (&str, u32),
        derived_record: ContentId,
        migration: &str,
        migrator_key: [u8; 32],
    ) -> Result<Self, LineageError> {
        if source_type == target_type {
            return Err(LineageError::SameType(source_type.to_owned()));
        }
        if migration.is_empty() || migration.len() > MAX_MIGRATION_BYTES {
            return Err(LineageError::BadMigration);
        }
        let source_schema = schema_id(registered(registry, source_type, source_version)?)?;
        let target_schema = schema_id(registered(registry, target_type, target_version)?)?;
        Ok(Self {
            source_record,
            source_schema,
            derived_record,
            target_schema,
            migration: migration.to_owned(),
            migrator_key,
        })
    }

    /// The canonical payload bytes of this derivative.
    ///
    /// # Errors
    ///
    /// An encoding failure.
    pub fn payload_bytes(&self) -> Result<Vec<u8>, LineageError> {
        let value = Value::Array(vec![
            Value::UInt(LINEAGE_VERSION),
            content_ref(&self.source_record),
            content_ref(&self.source_schema),
            content_ref(&self.derived_record),
            content_ref(&self.target_schema),
            Value::Text(self.migration.clone()),
            Value::Bytes(self.migrator_key.to_vec()),
        ]);
        encode_canonical(&value).map_err(|error| LineageError::Envelope(error.into()))
    }

    /// Decode a derivative from its canonical payload bytes.
    ///
    /// # Errors
    ///
    /// [`LineageError::Malformed`] for anything but the exact layout
    /// [`Self::payload_bytes`] writes.
    #[allow(clippy::map_err_ignore)] // intentional discard - see #30150
    pub fn from_payload(bytes: &[u8]) -> Result<Self, LineageError> {
        let value =
            decode_canonical(bytes).map_err(|_| LineageError::Malformed("not canonical CBOR"))?;
        let Value::Array(items) = value else {
            return Err(LineageError::Malformed("not an array"));
        };
        let [
            version,
            source_record,
            source_schema,
            derived_record,
            target_schema,
            migration,
            key,
        ] = items.as_slice()
        else {
            return Err(LineageError::Malformed("wrong item count"));
        };
        if *version != Value::UInt(LINEAGE_VERSION) {
            return Err(LineageError::Malformed("unsupported version"));
        }
        let Value::Text(migration) = migration else {
            return Err(LineageError::Malformed("migration is not text"));
        };
        if migration.is_empty() || migration.len() > MAX_MIGRATION_BYTES {
            return Err(LineageError::BadMigration);
        }
        let Value::Bytes(key) = key else {
            return Err(LineageError::Malformed("migrator key is not bytes"));
        };
        let migrator_key: [u8; 32] = key
            .as_slice()
            .try_into()
            .map_err(|_| LineageError::Malformed("migrator key is not 32 bytes"))?;
        let derivative = Self {
            source_record: content_from(source_record)?,
            source_schema: content_from(source_schema)?,
            derived_record: content_from(derived_record)?,
            target_schema: content_from(target_schema)?,
            migration: migration.clone(),
            migrator_key,
        };
        if derivative.source_schema == derivative.target_schema {
            return Err(LineageError::Malformed(
                "source and target schema are the same",
            ));
        }
        Ok(derivative)
    }

    /// Sign this derivative as its migrator.
    ///
    /// # Errors
    ///
    /// [`LineageError::WrongSigner`] when `key` is not the migrator key,
    /// or an encoding or signing failure.
    pub fn sign(&self, signer_id: &str, key: &SigningKey) -> Result<Envelope, LineageError> {
        if key.verifying_key().to_bytes() != self.migrator_key {
            return Err(LineageError::WrongSigner);
        }
        let payload = self.payload_bytes()?;
        let body = Body {
            domain: DERIVATIVE_DOMAIN.to_owned(),
            context: DERIVATIVE_PROFILE.to_owned(),
            subject: Some(self.derived_record),
            graph: None,
            predecessor: None,
            signer_id: signer_id.to_owned(),
            key: self.migrator_key,
            suite: SUITE_ED25519.to_owned(),
            payload_id: PayloadId::of(LINEAGE_PROFILE, &payload).map_err(EnvelopeError::from)?,
            payload_length: payload.len() as u64,
        };
        Ok(Envelope::sign(body, payload, key)?)
    }

    /// Verify a signed derivative envelope and decode it.
    ///
    /// # Errors
    ///
    /// [`LineageError::WrongDomain`] for another domain or profile, an
    /// envelope verification failure, a malformed payload, or
    /// [`LineageError::WrongSigner`] when the envelope key is not the
    /// derivative's migrator key or its subject is not the derived record.
    pub fn open(envelope: &Envelope, dispatch: &ProfileDispatch) -> Result<Self, LineageError> {
        if envelope.body.domain != DERIVATIVE_DOMAIN {
            return Err(LineageError::WrongDomain(envelope.body.domain.clone()));
        }
        if envelope.body.context != DERIVATIVE_PROFILE {
            return Err(LineageError::WrongDomain(envelope.body.context.clone()));
        }
        envelope.verify(dispatch)?;
        let derivative = Self::from_payload(&envelope.payload)?;
        if envelope.body.key != derivative.migrator_key
            || envelope.body.subject.as_ref() != Some(&derivative.derived_record)
        {
            return Err(LineageError::WrongSigner);
        }
        Ok(derivative)
    }
}

/// A watcher's identifier, chosen by whoever registers it.
pub type WatcherId = u64;

/// One notification [`WatchRegistry::fan_out`] asks the caller to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    /// The watcher to notify.
    pub watcher: WatcherId,
    /// The admitted record's type.
    pub type_name: String,
    /// The admitted record's schema version.
    pub version: u32,
    /// The admission sequence number.
    pub seq: u64,
}

/// Which watchers want admissions of which types.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WatchRegistry {
    by_type: BTreeMap<String, BTreeSet<WatcherId>>,
}

impl WatchRegistry {
    /// An empty registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Watch admissions of `type_name`. Returns false if `watcher`
    /// already watched it.
    pub fn watch(&mut self, watcher: WatcherId, type_name: &str) -> bool {
        self.by_type
            .entry(type_name.to_owned())
            .or_default()
            .insert(watcher)
    }

    /// Stop watching `type_name`. Returns false if `watcher` was not
    /// watching it.
    pub fn unwatch(&mut self, watcher: WatcherId, type_name: &str) -> bool {
        let Some(watchers) = self.by_type.get_mut(type_name) else {
            return false;
        };
        let removed = watchers.remove(&watcher);
        if watchers.is_empty() {
            self.by_type.remove(type_name);
        }
        removed
    }

    /// The notifications one admission outcome produces, in watcher
    /// order. Only [`AdmitOutcome::Admitted`] notifies anyone.
    #[must_use]
    pub fn fan_out(&self, submission: &Submission, outcome: AdmitOutcome) -> Vec<Notification> {
        let AdmitOutcome::Admitted(seq) = outcome else {
            return Vec::new();
        };
        self.by_type
            .get(&submission.type_name)
            .map(|watchers| {
                watchers
                    .iter()
                    .map(|watcher| Notification {
                        watcher: *watcher,
                        type_name: submission.type_name.clone(),
                        version: submission.version,
                        seq,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

fn field_value(value: &FieldValue) -> Value {
    match value {
        FieldValue::Bool(b) => Value::Array(vec![Value::UInt(0), Value::Bool(*b)]),
        FieldValue::Int(i) => Value::Array(vec![
            Value::UInt(1),
            if *i < 0 {
                Value::Int(*i)
            } else {
                Value::UInt(i.unsigned_abs())
            },
        ]),
        FieldValue::Text(t) => Value::Array(vec![Value::UInt(2), Value::Text(t.clone())]),
        FieldValue::Key(k) => Value::Array(vec![Value::UInt(3), Value::Bytes(k.to_vec())]),
    }
}

/// The canonical encoding of a submission: type, version and its fields
/// in name order, each tagged with its primitive type.
///
/// # Errors
///
/// A canonical-CBOR encoding failure.
pub fn submission_bytes(submission: &Submission) -> Result<Vec<u8>, LineageError> {
    let fields = submission
        .fields
        .iter()
        .map(|(name, value)| Value::Array(vec![Value::Text(name.clone()), field_value(value)]))
        .collect();
    let value = Value::Array(vec![
        Value::UInt(LINEAGE_VERSION),
        Value::Text(submission.type_name.clone()),
        Value::UInt(u64::from(submission.version)),
        Value::Array(fields),
    ]);
    encode_canonical(&value).map_err(|error| LineageError::Envelope(error.into()))
}

/// The ledger digest of a submission: the first eight bytes of the
/// BLAKE3 hash of [`submission_bytes`], little-endian.
///
/// # Errors
///
/// An encoding or hashing failure.
pub fn submission_digest(submission: &Submission) -> Result<u64, LineageError> {
    let id = ContentId::of_bytes(LINEAGE_PROFILE, &submission_bytes(submission)?)
        .map_err(|error| LineageError::Envelope(error.into()))?;
    let mut first = [0_u8; 8];
    first.copy_from_slice(&id.digest()[..8]);
    Ok(u64::from_le_bytes(first))
}

/// Why [`WritePipeline::submit`] refused a submission before admission.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubmitError {
    /// The submission does not match its registered schema.
    Invalid(ValidateError),
    /// The submission could not be encoded for its digest.
    Lineage(LineageError),
}

impl fmt::Display for SubmitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(error) => write!(f, "invalid submission: {error}"),
            Self::Lineage(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for SubmitError {}

/// What one accepted-for-admission submission produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubmitReceipt {
    /// The ledger's decision.
    pub outcome: AdmitOutcome,
    /// The digest the ledger saw.
    pub digest: u64,
    /// The watchers to notify (empty unless the outcome is a first admission).
    pub notifications: Vec<Notification>,
}

/// The external typed write pipeline: registry, ledger and watchers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WritePipeline {
    /// The versioned schema registry submissions are checked against.
    pub registry: SchemaRegistry,
    /// The idempotent, epoch-fenced admission ledger.
    pub ledger: AdmissionLedger,
    /// The watchers fanned out to on each first admission.
    pub watches: WatchRegistry,
}

impl WritePipeline {
    /// An empty pipeline.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Validate `submission`, admit it under `idempotency_key` in the
    /// writer `epoch`, and name the watchers to notify. A submission that
    /// fails validation never reaches the ledger.
    ///
    /// # Errors
    ///
    /// [`SubmitError::Invalid`] when validation fails, or
    /// [`SubmitError::Lineage`] when the submission cannot be encoded.
    pub fn submit(
        &mut self,
        submission: &Submission,
        idempotency_key: &str,
        epoch: u64,
    ) -> Result<SubmitReceipt, SubmitError> {
        self.registry
            .validate(submission)
            .map_err(SubmitError::Invalid)?;
        let digest = submission_digest(submission).map_err(SubmitError::Lineage)?;
        let outcome = self.ledger.admit(idempotency_key, digest, epoch);
        let notifications = self.watches.fan_out(submission, outcome);
        Ok(SubmitReceipt {
            outcome,
            digest,
            notifications,
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::super::external_write::FieldSpec;
    use super::*;

    fn def(type_name: &str, version: u32, fields: &[(&str, FieldType, bool)]) -> SchemaDef {
        SchemaDef {
            type_name: type_name.to_owned(),
            version,
            fields: fields
                .iter()
                .map(|(name, ty, required)| FieldSpec {
                    name: (*name).to_owned(),
                    ty: *ty,
                    required: *required,
                })
                .collect(),
        }
    }

    fn registry() -> SchemaRegistry {
        let mut r = SchemaRegistry::new();
        r.register(def("note.post", 1, &[("title", FieldType::Text, true)]))
            .unwrap();
        r.register(def(
            "note.post",
            2,
            &[
                ("title", FieldType::Text, true),
                ("likes", FieldType::Int, false),
            ],
        ))
        .unwrap();
        r.register(def(
            "note.post",
            4,
            &[
                ("title", FieldType::Text, true),
                ("tags", FieldType::Text, false),
            ],
        ))
        .unwrap();
        r.register(def(
            "doc.article",
            1,
            &[("headline", FieldType::Text, true)],
        ))
        .unwrap();
        r
    }

    fn record(tag: &[u8]) -> ContentId {
        ContentId::of_bytes(LINEAGE_PROFILE, tag).unwrap()
    }

    #[test]
    fn schema_id_ignores_field_order_and_tracks_every_change() {
        let a = def(
            "t",
            1,
            &[("a", FieldType::Text, true), ("b", FieldType::Int, false)],
        );
        let b = def(
            "t",
            1,
            &[("b", FieldType::Int, false), ("a", FieldType::Text, true)],
        );
        assert_eq!(schema_id(&a).unwrap(), schema_id(&b).unwrap());
        for changed in [
            def(
                "t",
                2,
                &[("a", FieldType::Text, true), ("b", FieldType::Int, false)],
            ),
            def(
                "u",
                1,
                &[("a", FieldType::Text, true), ("b", FieldType::Int, false)],
            ),
            def(
                "t",
                1,
                &[("a", FieldType::Text, false), ("b", FieldType::Int, false)],
            ),
            def(
                "t",
                1,
                &[("a", FieldType::Key, true), ("b", FieldType::Int, false)],
            ),
            def("t", 1, &[("a", FieldType::Text, true)]),
        ] {
            assert_ne!(schema_id(&a).unwrap(), schema_id(&changed).unwrap());
        }
    }

    #[test]
    fn succession_joins_each_registered_version_to_the_next() {
        let r = registry();
        let edges = succession(&r, "note.post").unwrap();
        let versions: Vec<_> = edges
            .iter()
            .map(|e| (e.from_version, e.to_version))
            .collect();
        assert_eq!(versions, vec![(1, 2), (2, 4)]);
        assert_eq!(edges[0].to, edges[1].from);
        assert_eq!(
            edges[0].from,
            schema_id(r.get("note.post", 1).unwrap()).unwrap()
        );
        assert_eq!(
            succession(&r, "doc.article").unwrap(),
            [] as [crate::graph::schema_lineage::Succession; 0]
        );
        assert_eq!(
            succession(&r, "nothing").unwrap(),
            [] as [crate::graph::schema_lineage::Succession; 0]
        );
    }

    #[test]
    fn derivative_round_trips_signs_and_refuses_succession_or_strangers() {
        let r = registry();
        let migrator = SigningKey::from_bytes(&[7; 32]);
        let derivative = Derivative::new(
            &r,
            ("note.post", 2),
            record(b"post-1"),
            ("doc.article", 1),
            record(b"article-1"),
            "note.post-to-article.v1",
            migrator.verifying_key().to_bytes(),
        )
        .unwrap();
        assert_ne!(derivative.source_schema, derivative.target_schema);
        let payload = derivative.payload_bytes().unwrap();
        assert_eq!(Derivative::from_payload(&payload).unwrap(), derivative);

        let envelope = derivative.sign("migrator", &migrator).unwrap();
        let dispatch = ProfileDispatch::default();
        assert_eq!(Derivative::open(&envelope, &dispatch).unwrap(), derivative);
        // The derivative is its own record, distinct from both records it links.
        let id = envelope.id(LINEAGE_PROFILE).unwrap();
        assert_ne!(id.content_id(), &derivative.derived_record);
        assert_ne!(id.content_id(), &derivative.source_record);

        let stranger = SigningKey::from_bytes(&[8; 32]);
        assert_eq!(
            derivative.sign("stranger", &stranger),
            Err(LineageError::WrongSigner)
        );

        let mut tampered = envelope.clone();
        tampered.payload[1] ^= 0xff;
        assert!(Derivative::open(&tampered, &dispatch).is_err());

        let mut other_domain = envelope;
        other_domain.body.domain = "id/other".to_owned();
        assert!(matches!(
            Derivative::open(&other_domain, &dispatch),
            Err(LineageError::WrongDomain(_))
        ));

        let same = Derivative::new(
            &r,
            ("note.post", 1),
            record(b"post-1"),
            ("note.post", 2),
            record(b"post-1b"),
            "bump",
            migrator.verifying_key().to_bytes(),
        );
        assert_eq!(same, Err(LineageError::SameType("note.post".to_owned())));
        let unknown = Derivative::new(
            &r,
            ("note.post", 3),
            record(b"post-1"),
            ("doc.article", 1),
            record(b"article-1"),
            "m",
            migrator.verifying_key().to_bytes(),
        );
        assert!(matches!(
            unknown,
            Err(LineageError::UnknownSchema { version: 3, .. })
        ));
        let unnamed = Derivative::new(
            &r,
            ("note.post", 2),
            record(b"post-1"),
            ("doc.article", 1),
            record(b"article-1"),
            "",
            migrator.verifying_key().to_bytes(),
        );
        assert_eq!(unnamed, Err(LineageError::BadMigration));
    }

    #[test]
    fn fan_out_notifies_watchers_of_first_admissions_only() {
        let r = registry();
        let mut fields = BTreeMap::new();
        fields.insert("title".to_owned(), FieldValue::Text("hi".to_owned()));
        let submission = Submission {
            type_name: "note.post".to_owned(),
            version: 1,
            fields,
        };
        r.validate(&submission).unwrap();

        let mut watches = WatchRegistry::new();
        assert!(watches.watch(2, "note.post"));
        assert!(watches.watch(1, "note.post"));
        assert!(!watches.watch(1, "note.post"));
        assert!(watches.watch(3, "doc.article"));

        let mut ledger = AdmissionLedger::new();
        let first = ledger.admit("k1", 9, 0);
        let notified: Vec<_> = watches
            .fan_out(&submission, first)
            .iter()
            .map(|n| n.watcher)
            .collect();
        assert_eq!(notified, vec![1, 2]);
        assert_eq!(watches.fan_out(&submission, first)[0].seq, 0);
        assert_eq!(
            watches.fan_out(&submission, ledger.admit("k1", 9, 0)),
            [] as [crate::graph::schema_lineage::Notification; 0]
        );
        assert_eq!(
            watches.fan_out(&submission, ledger.admit("k1", 10, 0)),
            [] as [crate::graph::schema_lineage::Notification; 0]
        );
        ledger.advance_epoch(5);
        assert_eq!(
            watches.fan_out(&submission, ledger.admit("k2", 1, 4)),
            [] as [crate::graph::schema_lineage::Notification; 0]
        );

        assert!(watches.unwatch(2, "note.post"));
        assert!(!watches.unwatch(2, "note.post"));
        let next = ledger.admit("k3", 2, 5);
        let notified: Vec<_> = watches
            .fan_out(&submission, next)
            .iter()
            .map(|n| n.watcher)
            .collect();
        assert_eq!(notified, vec![1]);
    }

    #[test]
    fn pipeline_validates_before_admitting_and_digests_canonically() {
        let mut pipeline = WritePipeline::new();
        pipeline.registry = registry();
        pipeline.watches.watch(9, "note.post");
        let mut fields = BTreeMap::new();
        fields.insert("title".to_owned(), FieldValue::Text("hi".to_owned()));
        fields.insert("likes".to_owned(), FieldValue::Int(-3));
        let submission = Submission {
            type_name: "note.post".to_owned(),
            version: 2,
            fields,
        };

        let first = pipeline.submit(&submission, "k1", 0).unwrap();
        assert_eq!(first.outcome, AdmitOutcome::Admitted(0));
        assert_eq!(first.notifications.len(), 1);
        assert_eq!(first.digest, submission_digest(&submission).unwrap());

        let again = pipeline.submit(&submission, "k1", 0).unwrap();
        assert_eq!(again.outcome, AdmitOutcome::Duplicate(0));
        assert_eq!(
            again.notifications,
            [] as [crate::graph::schema_lineage::Notification; 0]
        );

        let mut changed = submission.clone();
        changed
            .fields
            .insert("likes".to_owned(), FieldValue::Int(3));
        assert_ne!(submission_digest(&changed).unwrap(), first.digest);
        assert_eq!(
            pipeline.submit(&changed, "k1", 0).unwrap().outcome,
            AdmitOutcome::Conflict
        );

        let mut invalid = submission;
        invalid
            .fields
            .insert("likes".to_owned(), FieldValue::Text("many".to_owned()));
        assert!(matches!(
            pipeline.submit(&invalid, "k2", 0),
            Err(SubmitError::Invalid(ValidateError::TypeMismatch { .. }))
        ));
        assert_eq!(pipeline.ledger.admitted_count(), 1);
    }
}
