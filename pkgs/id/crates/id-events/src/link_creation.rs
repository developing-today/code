//! Capability-scoped typed link creation — Slice 2 of #21521 (#21933).
//!
//! This is the single write entry point for typed **link** creation
//! (entities are Slice 1, #21923). A signed link
//! submission is processed in exactly this order, and each stage
//! refuses before the next one runs:
//!
//! 1. **Capability scope** — the caller must hold [`LINK_CREATE_SCOPE`]
//!    (globally, or scoped to the link type). Refusal class:
//!    `capability_refused`.
//! 2. **Epoch fence** — the submission's epoch must equal the current
//!    admission policy epoch. Refusal class: `stale_epoch`.
//! 3. **Schema-registry validation** — the submission's endpoint types
//!    and fields are validated against the versioned [`LinkSchema`]
//!    registered for its link type. Refusals use the registry's error
//!    taxonomy ([`LinkSchemaError::class`]): `unknown_schema`,
//!    `unsupported_version`, `source_type_mismatch`,
//!    `target_type_mismatch`, `missing_required_field`,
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

/// Capability scope that authorises link creation. A caller may hold
/// this scope globally, or as `graph:link:create:<link_type>` for one
/// link type.
pub const LINK_CREATE_SCOPE: &str = "graph:link:create";

/// The capability scopes a caller presents for link creation.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Capability {
    /// Scope strings the caller holds.
    pub scopes: BTreeSet<String>,
}

impl Capability {
    /// Whether this capability authorises creating `link_type`.
    #[must_use]
    pub fn allows_link_create(&self, link_type: &str) -> bool {
        self.scopes.contains(LINK_CREATE_SCOPE)
            || self
                .scopes
                .contains(&format!("{LINK_CREATE_SCOPE}:{link_type}"))
    }
}

/// Which end of a link an endpoint-type refusal names.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Endpoint {
    /// The link's source (subject) end.
    Source,
    /// The link's target (object) end.
    Target,
}

/// One versioned schema for one link type.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LinkSchema {
    /// The link type this schema governs.
    pub link_type: String,
    /// The schema version.
    pub version: u64,
    /// Entity types a link of this type may start from.
    pub source_types: BTreeSet<String>,
    /// Entity types a link of this type may point to.
    pub target_types: BTreeSet<String>,
    /// Fields every submission of this type must carry.
    pub required_fields: BTreeSet<String>,
    /// Fields a submission of this type may carry (required fields are
    /// always allowed, whether listed here or not).
    pub allowed_fields: BTreeSet<String>,
}

/// Why link-schema-registry validation refused a submission. The
/// stable failure class of each variant is its documented taxonomy
/// class, returned by [`LinkSchemaError::class`].
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum LinkSchemaError {
    /// No schema is registered for the link type at any version.
    #[error("no schema registered for link type {link_type}")]
    UnknownSchema {
        /// The unregistered link type.
        link_type: String,
    },
    /// The link type is registered, but not at the requested version.
    #[error("link type {link_type} has no schema version {version}")]
    UnsupportedVersion {
        /// The link type.
        link_type: String,
        /// The requested version.
        version: u64,
        /// The versions that are registered for the type.
        known_versions: Vec<u64>,
    },
    /// An endpoint's entity type is not allowed by the schema.
    #[error("link type {link_type} does not allow {entity_type} at this endpoint")]
    EndpointTypeMismatch {
        /// Which end of the link was refused.
        endpoint: Endpoint,
        /// The link type.
        link_type: String,
        /// The endpoint entity type the submission carried.
        entity_type: String,
        /// The entity types the schema allows at this endpoint.
        allowed_types: Vec<String>,
    },
    /// A required field is absent from the submission.
    #[error("link type {link_type} requires field {field}")]
    MissingRequiredField {
        /// The link type.
        link_type: String,
        /// The absent required field.
        field: String,
    },
    /// A submitted field is not allowed by the schema.
    #[error("link type {link_type} does not allow field {field}")]
    UnexpectedField {
        /// The link type.
        link_type: String,
        /// The disallowed field.
        field: String,
    },
}

impl LinkSchemaError {
    /// The stable taxonomy class of this refusal: `unknown_schema`,
    /// `unsupported_version`, `source_type_mismatch`,
    /// `target_type_mismatch`, `missing_required_field`, or
    /// `unexpected_field`.
    #[must_use]
    pub const fn class(&self) -> &'static str {
        match self {
            Self::UnknownSchema { .. } => "unknown_schema",
            Self::UnsupportedVersion { .. } => "unsupported_version",
            Self::EndpointTypeMismatch {
                endpoint: Endpoint::Source,
                ..
            } => "source_type_mismatch",
            Self::EndpointTypeMismatch {
                endpoint: Endpoint::Target,
                ..
            } => "target_type_mismatch",
            Self::MissingRequiredField { .. } => "missing_required_field",
            Self::UnexpectedField { .. } => "unexpected_field",
        }
    }
}

/// The versioned schema registry link submissions validate against.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LinkSchemaRegistry {
    schemas: BTreeMap<(String, u64), LinkSchema>,
}

impl LinkSchemaRegistry {
    /// An empty registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Register (or replace) one schema, returning the replaced schema
    /// if the same type and version were already registered.
    pub fn register(&mut self, schema: LinkSchema) -> Option<LinkSchema> {
        self.schemas
            .insert((schema.link_type.clone(), schema.version), schema)
    }

    /// Validate a link of (`link_type`, `version`) between
    /// `source_type` and `target_type` carrying `fields` against the
    /// registered schema. Endpoint types are checked before fields.
    pub fn validate(
        &self,
        link_type: &str,
        version: u64,
        source_type: &str,
        target_type: &str,
        fields: &BTreeSet<String>,
    ) -> Result<&LinkSchema, LinkSchemaError> {
        let Some(schema) = self.schemas.get(&(link_type.to_owned(), version)) else {
            let known_versions: Vec<u64> = self
                .schemas
                .keys()
                .filter(|(registered_type, _)| registered_type == link_type)
                .map(|(_, registered_version)| *registered_version)
                .collect();
            return Err(if known_versions.is_empty() {
                LinkSchemaError::UnknownSchema {
                    link_type: link_type.to_owned(),
                }
            } else {
                LinkSchemaError::UnsupportedVersion {
                    link_type: link_type.to_owned(),
                    version,
                    known_versions,
                }
            });
        };
        if !schema.source_types.contains(source_type) {
            return Err(LinkSchemaError::EndpointTypeMismatch {
                endpoint: Endpoint::Source,
                link_type: link_type.to_owned(),
                entity_type: source_type.to_owned(),
                allowed_types: schema.source_types.iter().cloned().collect(),
            });
        }
        if !schema.target_types.contains(target_type) {
            return Err(LinkSchemaError::EndpointTypeMismatch {
                endpoint: Endpoint::Target,
                link_type: link_type.to_owned(),
                entity_type: target_type.to_owned(),
                allowed_types: schema.target_types.iter().cloned().collect(),
            });
        }
        for field in &schema.required_fields {
            if !fields.contains(field) {
                return Err(LinkSchemaError::MissingRequiredField {
                    link_type: link_type.to_owned(),
                    field: field.clone(),
                });
            }
        }
        for field in fields {
            if !schema.required_fields.contains(field) && !schema.allowed_fields.contains(field)
            {
                return Err(LinkSchemaError::UnexpectedField {
                    link_type: link_type.to_owned(),
                    field: field.clone(),
                });
            }
        }
        Ok(schema)
    }
}

/// A signed typed-link submission, after its signature verifier has
/// run (the same contract [`AppendAdmission`] consumes).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LinkSubmission {
    /// Stable submission identity (the link's admission identity).
    pub id: String,
    /// The link type, naming its schema in the registry.
    pub link_type: String,
    /// The schema version the submission claims.
    pub schema_version: u64,
    /// Identity of the entity the link starts from.
    pub source_id: String,
    /// Entity type of the link's source.
    pub source_type: String,
    /// Identity of the entity the link points to.
    pub target_id: String,
    /// Entity type of the link's target.
    pub target_type: String,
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

/// Why link creation refused a submission, in stage order.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum LinkCreateError {
    /// The caller does not hold the link-create capability scope.
    #[error("capability does not authorise creating {link_type}")]
    CapabilityRefused {
        /// The link type creation was attempted for.
        link_type: String,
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
    Schema(LinkSchemaError),
    /// Admission refused the (schema-valid) submission.
    #[error(transparent)]
    Admission(AdmissionError),
}

impl LinkCreateError {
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

/// The link-creation entry point: a link schema registry plus the one
/// admission state machine validated submissions are routed through.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LinkCreator {
    registry: LinkSchemaRegistry,
    admission: AppendAdmission,
}

impl LinkCreator {
    /// A link creator validating against `registry`.
    #[must_use]
    pub fn new(registry: LinkSchemaRegistry) -> Self {
        Self {
            registry,
            admission: AppendAdmission::default(),
        }
    }

    /// The registry submissions validate against.
    #[must_use]
    pub const fn registry(&self) -> &LinkSchemaRegistry {
        &self.registry
    }

    /// Create one typed link from a signed submission.
    ///
    /// Capability, epoch fence, and schema validation all run before
    /// admission; a submission refused by any of them never reaches
    /// [`AppendAdmission`]. A validated submission is routed through
    /// admission exactly once.
    pub fn create_link(
        &mut self,
        submission: LinkSubmission,
        capability: &Capability,
        policy: AdmissionPolicy,
    ) -> Result<AdmissionOutcome, LinkCreateError> {
        if !capability.allows_link_create(&submission.link_type) {
            return Err(LinkCreateError::CapabilityRefused {
                link_type: submission.link_type.clone(),
            });
        }
        if submission.epoch != policy.epoch {
            return Err(LinkCreateError::StaleEpoch {
                expected: policy.epoch,
                actual: submission.epoch,
            });
        }
        self.registry
            .validate(
                &submission.link_type,
                submission.schema_version,
                &submission.source_type,
                &submission.target_type,
                &submission.fields,
            )
            .map_err(LinkCreateError::Schema)?;
        let admission_submission = AttributeSubmission {
            id: submission.id,
            idempotency_key: submission.idempotency_key,
            bytes: submission.bytes,
            signer: submission.signer,
            signature_valid: submission.signature_valid,
        };
        self.admission
            .submit(admission_submission, policy)
            .map_err(LinkCreateError::Admission)
    }

    /// Accepted link IDs in authoritative append order.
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
