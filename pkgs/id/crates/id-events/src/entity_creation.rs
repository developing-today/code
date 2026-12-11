//! Capability-scoped typed entity creation — Slice 1 of #21521 (#21923).
//!
//! This is the single write entry point for typed **entity** creation
//! (links are a later slice of #21521). A signed entity submission is
//! processed in exactly this order, and each stage refuses before the
//! next one runs:
//!
//! 1. **Capability scope** — the caller must hold [`ENTITY_CREATE_SCOPE`]
//!    (globally, or scoped to the entity type). Refusal class:
//!    `capability_refused`.
//! 2. **Epoch fence** — the submission's epoch must equal the current
//!    admission policy epoch. Refusal class: `stale_epoch`.
//! 3. **Schema-registry validation** — the submission's fields are
//!    validated against the versioned [`EntitySchema`] registered for
//!    its entity type. Refusals use the registry's error taxonomy
//!    ([`SchemaError::class`]): `unknown_schema`,
//!    `unsupported_version`, `missing_required_field`,
//!    `unexpected_field`. A schema-invalid submission never reaches
//!    admission: it enters neither the accepted order nor the pending
//!    set, and its idempotency key is not recorded.
//! 4. **Admission** — a validated submission is routed through
//!    [`AppendAdmission`] exactly once (there is no second admission
//!    path), which owns idempotency and epoch-adjacent policy rechecks:
//!    replaying the same idempotency key with the same bytes returns
//!    the original outcome without a duplicate admission, and reusing
//!    the key with different bytes is an `idempotency_conflict`.

use std::collections::{BTreeMap, BTreeSet};

use id_core::graph::append_list::{AdmissionOutcome, AttributeSubmission};
use thiserror::Error;

use crate::graph_admission::{AdmissionError, AdmissionPolicy, AppendAdmission};

/// Capability scope that authorises entity creation. A caller may hold
/// this scope globally, or as `graph:entity:create:<entity_type>` for
/// one entity type.
pub const ENTITY_CREATE_SCOPE: &str = "graph:entity:create";

/// The capability scopes a caller presents for entity creation.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Capability {
    /// Scope strings the caller holds.
    pub scopes: BTreeSet<String>,
}

impl Capability {
    /// Whether this capability authorises creating `entity_type`.
    #[must_use]
    pub fn allows_entity_create(&self, entity_type: &str) -> bool {
        self.scopes.contains(ENTITY_CREATE_SCOPE)
            || self
                .scopes
                .contains(&format!("{ENTITY_CREATE_SCOPE}:{entity_type}"))
    }
}

/// One versioned schema for one entity type.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EntitySchema {
    /// The entity type this schema governs.
    pub entity_type: String,
    /// The schema version.
    pub version: u64,
    /// Fields every submission of this type must carry.
    pub required_fields: BTreeSet<String>,
    /// Fields a submission of this type may carry (required fields are
    /// always allowed, whether listed here or not).
    pub allowed_fields: BTreeSet<String>,
}

/// Why schema-registry validation refused a submission. The stable
/// failure class of each variant is its documented taxonomy class,
/// returned by [`SchemaError::class`].
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum SchemaError {
    /// No schema is registered for the entity type at any version.
    #[error("no schema registered for entity type {entity_type}")]
    UnknownSchema {
        /// The unregistered entity type.
        entity_type: String,
    },
    /// The entity type is registered, but not at the requested version.
    #[error("entity type {entity_type} has no schema version {version}")]
    UnsupportedVersion {
        /// The entity type.
        entity_type: String,
        /// The requested version.
        version: u64,
        /// The versions that are registered for the type.
        known_versions: Vec<u64>,
    },
    /// A required field is absent from the submission.
    #[error("entity type {entity_type} requires field {field}")]
    MissingRequiredField {
        /// The entity type.
        entity_type: String,
        /// The absent required field.
        field: String,
    },
    /// A submitted field is not allowed by the schema.
    #[error("entity type {entity_type} does not allow field {field}")]
    UnexpectedField {
        /// The entity type.
        entity_type: String,
        /// The disallowed field.
        field: String,
    },
}

impl SchemaError {
    /// The stable taxonomy class of this refusal: `unknown_schema`,
    /// `unsupported_version`, `missing_required_field`, or
    /// `unexpected_field`.
    #[must_use]
    pub const fn class(&self) -> &'static str {
        match self {
            Self::UnknownSchema { .. } => "unknown_schema",
            Self::UnsupportedVersion { .. } => "unsupported_version",
            Self::MissingRequiredField { .. } => "missing_required_field",
            Self::UnexpectedField { .. } => "unexpected_field",
        }
    }
}

/// The versioned schema registry entity submissions validate against.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SchemaRegistry {
    schemas: BTreeMap<(String, u64), EntitySchema>,
}

impl SchemaRegistry {
    /// An empty registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Register (or replace) one schema, returning the replaced schema
    /// if the same type and version were already registered.
    pub fn register(&mut self, schema: EntitySchema) -> Option<EntitySchema> {
        self.schemas
            .insert((schema.entity_type.clone(), schema.version), schema)
    }

    /// Validate `fields` against the schema registered for
    /// (`entity_type`, `version`).
    pub fn validate(
        &self,
        entity_type: &str,
        version: u64,
        fields: &BTreeSet<String>,
    ) -> Result<&EntitySchema, SchemaError> {
        let Some(schema) = self.schemas.get(&(entity_type.to_owned(), version)) else {
            let known_versions: Vec<u64> = self
                .schemas
                .keys()
                .filter(|(registered_type, _)| registered_type == entity_type)
                .map(|(_, registered_version)| *registered_version)
                .collect();
            return Err(if known_versions.is_empty() {
                SchemaError::UnknownSchema {
                    entity_type: entity_type.to_owned(),
                }
            } else {
                SchemaError::UnsupportedVersion {
                    entity_type: entity_type.to_owned(),
                    version,
                    known_versions,
                }
            });
        };
        for field in &schema.required_fields {
            if !fields.contains(field) {
                return Err(SchemaError::MissingRequiredField {
                    entity_type: entity_type.to_owned(),
                    field: field.clone(),
                });
            }
        }
        for field in fields {
            if !schema.required_fields.contains(field) && !schema.allowed_fields.contains(field)
            {
                return Err(SchemaError::UnexpectedField {
                    entity_type: entity_type.to_owned(),
                    field: field.clone(),
                });
            }
        }
        Ok(schema)
    }
}

/// A signed typed-entity submission, after its signature verifier has
/// run (the same contract [`AppendAdmission`] consumes).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EntitySubmission {
    /// Stable submission identity (the entity's admission identity).
    pub id: String,
    /// The entity type, naming its schema in the registry.
    pub entity_type: String,
    /// The schema version the submission claims.
    pub schema_version: u64,
    /// The fields the submission carries (its triples' predicates).
    pub fields: BTreeSet<String>,
    /// Exact signed bytes, retained for idempotency conflict checks.
    pub bytes: Vec<u8>,
    /// Signer identity bound by the verified evidence.
    pub signer: String,
    /// Result of the signature/evidence verifier.
    pub signature_valid: bool,
    /// Caller-chosen idempotency key.
    pub idempotency_key: String,
    /// The admission epoch the submission was fenced at.
    pub epoch: u64,
}

/// Why entity creation refused a submission, in stage order.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum EntityCreateError {
    /// The caller does not hold the entity-create capability scope.
    #[error("capability does not authorise creating {entity_type}")]
    CapabilityRefused {
        /// The entity type creation was attempted for.
        entity_type: String,
    },
    /// The submission's epoch is not the current policy epoch.
    #[error("submission epoch {actual} is stale against current epoch {expected}")]
    StaleEpoch {
        /// The current admission policy epoch.
        expected: u64,
        /// The epoch the submission carried.
        actual: u64,
    },
    /// Schema-registry validation refused the submission; it never
    /// reached admission.
    #[error(transparent)]
    Schema(SchemaError),
    /// Admission refused the (schema-valid) submission.
    #[error(transparent)]
    Admission(AdmissionError),
}

impl EntityCreateError {
    /// A stable failure class for this refusal.
    #[must_use]
    pub fn class(&self) -> &'static str {
        match self {
            Self::CapabilityRefused { .. } => "capability_refused",
            Self::StaleEpoch { .. } => "stale_epoch",
            Self::Schema(error) => error.class(),
            Self::Admission(error) => match error {
                AdmissionError::InvalidSignature => "invalid_signature",
                AdmissionError::Closed => "closed",
                AdmissionError::IdempotencyConflict => "idempotency_conflict",
                AdmissionError::NotEligible => "not_eligible",
                AdmissionError::Revoked => "revoked",
                AdmissionError::NotFound => "not_found",
            },
        }
    }
}

/// The entity-creation entry point: a schema registry plus the one
/// admission state machine validated submissions are routed through.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct EntityCreator {
    registry: SchemaRegistry,
    admission: AppendAdmission,
}

impl EntityCreator {
    /// An entity creator validating against `registry`.
    #[must_use]
    pub fn new(registry: SchemaRegistry) -> Self {
        Self {
            registry,
            admission: AppendAdmission::default(),
        }
    }

    /// The registry submissions validate against.
    #[must_use]
    pub const fn registry(&self) -> &SchemaRegistry {
        &self.registry
    }

    /// Create one typed entity from a signed submission.
    ///
    /// Capability, epoch fence, and schema validation all run before
    /// admission; a submission refused by any of them never reaches
    /// [`AppendAdmission`]. A validated submission is routed through
    /// admission exactly once.
    pub fn create_entity(
        &mut self,
        submission: EntitySubmission,
        capability: &Capability,
        policy: AdmissionPolicy,
    ) -> Result<AdmissionOutcome, EntityCreateError> {
        if !capability.allows_entity_create(&submission.entity_type) {
            return Err(EntityCreateError::CapabilityRefused {
                entity_type: submission.entity_type.clone(),
            });
        }
        if submission.epoch != policy.epoch {
            return Err(EntityCreateError::StaleEpoch {
                expected: policy.epoch,
                actual: submission.epoch,
            });
        }
        self.registry
            .validate(
                &submission.entity_type,
                submission.schema_version,
                &submission.fields,
            )
            .map_err(EntityCreateError::Schema)?;
        let admission_submission = AttributeSubmission {
            id: submission.id,
            idempotency_key: submission.idempotency_key,
            bytes: submission.bytes,
            signer: submission.signer,
            signature_valid: submission.signature_valid,
        };
        self.admission
            .submit(admission_submission, policy)
            .map_err(EntityCreateError::Admission)
    }

    /// Accepted entity IDs in authoritative append order.
    #[must_use]
    pub fn accepted(&self) -> &[String] {
        self.admission.accepted()
    }

    /// How many submissions admission currently holds as pending.
    #[must_use]
    pub fn pending_count(&self) -> usize {
        self.admission.pending().len()
    }
}
