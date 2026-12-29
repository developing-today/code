//! Migration preservation records (slice 1 of #22585).
//!
//! A checksum can verify that two copies are identical; it cannot
//! explain whether a derived export preserves a notebook's cell
//! order, an embedded reference, a date's timezone, or the text
//! behind a rendered glyph. This module is the reader-visible record
//! of a format migration: what the original was, what the result is,
//! which converter (PREMIS Agent) performed the conversion (PREMIS
//! Event), with which parameters, and — per significant property —
//! whether the property was preserved, lost, unsupported, or is
//! unknown, with evidence for each outcome.
//!
//! Vocabulary follows PREMIS v3: the migrated artefact is the
//! Object, the conversion is the Event, the converter is the Agent,
//! and access to the source follows the original grant/deletion
//! rules (Rights): a denied source reference exposes no source
//! title or private fields through its reader view.
//!
//! The semantic comparison in this module compares normalised
//! property outcomes. It never claims pixel identity: two results
//! can be semantically equivalent here while differing byte for
//! byte, and byte equality is neither required nor asserted.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

/// Outcome of one significant property in a migration.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum PropertyOutcome {
    /// The property survives the migration with its meaning intact.
    Preserved,
    /// The property is intentionally or knowingly lost.
    Lost,
    /// The destination profile cannot represent the property.
    Unsupported,
    /// No evidence either way; the outcome is explicitly unknown.
    Unknown,
}

/// One significant property and its migration outcome, with the
/// evidence the outcome rests on.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PropertyRecord {
    /// Property name, stable across hosts (e.g. `cell_order`).
    pub name: String,
    /// What happened to this property.
    pub outcome: PropertyOutcome,
    /// Human-readable evidence for the outcome.
    pub evidence: String,
    /// Digest of the property's source value, when measured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_value_digest: Option<String>,
    /// Digest of the property's result value, when measured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_value_digest: Option<String>,
}

/// A reference to the migration's source object, carrying the
/// private fields only an authorised reader may see.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SourceReference {
    /// Stable source identifier.
    pub source_id: String,
    /// Whether the requesting reader holds the original grant.
    pub authorized: bool,
    /// Source title; private when the reference is denied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Private source fields; never exposed on a denied reference.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub private_fields: BTreeMap<String, String>,
}

/// The reader-visible view of a [`SourceReference`]. For a denied
/// reference this is all that exists: the identifier, and nothing
/// else — no title, no private fields.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ReaderSourceView {
    /// Stable source identifier.
    pub source_id: String,
    /// Source title, present only for an authorised reader.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Private fields, present only for an authorised reader.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub private_fields: BTreeMap<String, String>,
}

impl SourceReference {
    /// The view a reader gets under the original grant/deletion
    /// rules: authorised readers see the record as stored; denied
    /// readers see only the source identifier.
    #[must_use]
    pub fn reader_view(&self) -> ReaderSourceView {
        if self.authorized {
            ReaderSourceView {
                source_id: self.source_id.clone(),
                title: self.title.clone(),
                private_fields: self.private_fields.clone(),
            }
        } else {
            ReaderSourceView {
                source_id: self.source_id.clone(),
                title: None,
                private_fields: BTreeMap::new(),
            }
        }
    }
}

/// Why a migration record is invalid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MigrationRecordError {
    /// A required provenance field was empty.
    EmptyField(&'static str),
    /// A stored digest does not match the retained bytes.
    DigestMismatch(&'static str),
    /// The record names no properties at all.
    NoProperties,
    /// One property was recorded twice.
    DuplicateProperty(String),
    /// A property record was malformed.
    BadProperty(String),
}

impl fmt::Display for MigrationRecordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyField(field) => write!(f, "migration record field {field} is empty"),
            Self::DigestMismatch(field) => {
                write!(
                    f,
                    "migration record {field} digest does not match its bytes"
                )
            }
            Self::NoProperties => write!(f, "migration record names no properties"),
            Self::DuplicateProperty(name) => {
                write!(f, "migration record names property {name} twice")
            }
            Self::BadProperty(name) => {
                write!(f, "migration record property {name} is malformed")
            }
        }
    }
}

impl std::error::Error for MigrationRecordError {}

/// The `raw-blake3-256` digest of `bytes`, as lowercase hex — the
/// same digest [`crate::content_id::raw_content_id`] names.
#[must_use]
pub fn digest_hex(bytes: &[u8]) -> String {
    hex::encode(blake3::hash(bytes).as_bytes())
}

/// A migration preservation record: the PREMIS Event of one
/// conversion, its Agent, its Object digests, and the per-property
/// outcomes. The original bytes are retained, so an independent
/// reader can trace a derived artefact to the identified original
/// and this record offline.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MigrationRecord {
    /// Stable record identifier.
    pub record_id: String,
    /// The retained original bytes.
    pub original_bytes: Vec<u8>,
    /// Digest of `original_bytes` (see [`digest_hex`]).
    pub original_digest: String,
    /// The retained result bytes.
    pub result_bytes: Vec<u8>,
    /// Digest of `result_bytes` (see [`digest_hex`]).
    pub result_digest: String,
    /// Source format profile (e.g. `notebook-schema-v1`).
    pub source_profile: String,
    /// Destination format profile (e.g. `notebook-schema-v2`).
    pub destination_profile: String,
    /// Converter identity (the PREMIS Agent).
    pub converter_name: String,
    /// Converter version.
    pub converter_version: String,
    /// Conversion parameters, as recorded at conversion time.
    pub parameters: BTreeMap<String, String>,
    /// Conversion time, unix seconds, as recorded by the converter.
    pub converted_at_unix: i64,
    /// Per-property outcomes, sorted by property name.
    pub properties: Vec<PropertyRecord>,
    /// The source reference, under its original grant rules.
    pub source: SourceReference,
}

impl MigrationRecord {
    /// Build a record from the conversion inputs, computing both
    /// digests from the retained bytes and sorting the properties
    /// by name so two hosts recording the same conversion produce
    /// the same record.
    ///
    /// # Errors
    ///
    /// [`MigrationRecordError`] when a provenance field is empty,
    /// no property is recorded, a property is duplicated, or a
    /// property record is malformed.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        record_id: String,
        original_bytes: Vec<u8>,
        result_bytes: Vec<u8>,
        source_profile: String,
        destination_profile: String,
        converter_name: String,
        converter_version: String,
        parameters: BTreeMap<String, String>,
        converted_at_unix: i64,
        mut properties: Vec<PropertyRecord>,
        source: SourceReference,
    ) -> Result<Self, MigrationRecordError> {
        properties.sort_by(|a, b| a.name.cmp(&b.name));
        let record = Self {
            original_digest: digest_hex(&original_bytes),
            result_digest: digest_hex(&result_bytes),
            record_id,
            original_bytes,
            result_bytes,
            source_profile,
            destination_profile,
            converter_name,
            converter_version,
            parameters,
            converted_at_unix,
            properties,
            source,
        };
        record.validate()?;
        Ok(record)
    }

    /// Check the record's invariants: provenance fields present,
    /// digests matching the retained bytes, at least one property,
    /// no duplicate or malformed property.
    ///
    /// # Errors
    ///
    /// [`MigrationRecordError`] naming the first violated invariant.
    pub fn validate(&self) -> Result<(), MigrationRecordError> {
        for (field, value) in [
            ("record_id", &self.record_id),
            ("source_profile", &self.source_profile),
            ("destination_profile", &self.destination_profile),
            ("converter_name", &self.converter_name),
            ("converter_version", &self.converter_version),
        ] {
            if value.is_empty() {
                return Err(MigrationRecordError::EmptyField(field));
            }
        }
        if self.source.source_id.is_empty() {
            return Err(MigrationRecordError::EmptyField("source_id"));
        }
        if self.original_digest != digest_hex(&self.original_bytes) {
            return Err(MigrationRecordError::DigestMismatch("original"));
        }
        if self.result_digest != digest_hex(&self.result_bytes) {
            return Err(MigrationRecordError::DigestMismatch("result"));
        }
        if self.properties.is_empty() {
            return Err(MigrationRecordError::NoProperties);
        }
        // Deserialized/edited records need not retain the constructor's sort.
        let mut names = BTreeSet::new();
        for property in &self.properties {
            if !names.insert(property.name.as_str()) {
                return Err(MigrationRecordError::DuplicateProperty(
                    property.name.clone(),
                ));
            }
        }
        for property in &self.properties {
            if property.name.is_empty() || property.evidence.is_empty() {
                return Err(MigrationRecordError::BadProperty(property.name.clone()));
            }
        }
        Ok(())
    }

    /// Whether `result_digest` is this record's result — the
    /// offline trace from a derived artefact back to the identified
    /// original and conversion record.
    #[must_use]
    pub fn traces_result(&self, result_digest: &str) -> bool {
        self.result_digest == result_digest
    }

    /// The normalised semantic form two hosts compare: property
    /// name → outcome, plus the two profiles. Byte order, parameter
    /// order, and recording host are not part of it.
    #[must_use]
    pub fn normalized_semantics(&self) -> BTreeMap<String, PropertyOutcome> {
        self.properties
            .iter()
            .map(|property| (property.name.clone(), property.outcome))
            .collect()
    }

    /// Compare this record with another host's record of the same
    /// conversion, on normalised semantics. The comparison never
    /// claims pixel identity.
    #[must_use]
    pub fn compare_normalized(&self, other: &Self) -> SemanticComparison {
        let left = self.normalized_semantics();
        let right = other.normalized_semantics();
        let mut differences: Vec<PropertyDifference> = Vec::new();
        for (name, left_outcome) in &left {
            match right.get(name) {
                Some(right_outcome) if right_outcome == left_outcome => {}
                other_outcome => differences.push(PropertyDifference {
                    property: name.clone(),
                    left: Some(*left_outcome),
                    right: other_outcome.copied(),
                }),
            }
        }
        for (name, right_outcome) in &right {
            if !left.contains_key(name) {
                differences.push(PropertyDifference {
                    property: name.clone(),
                    left: None,
                    right: Some(*right_outcome),
                });
            }
        }
        differences.sort_by(|a, b| a.property.cmp(&b.property));
        let profiles_match = self.source_profile == other.source_profile
            && self.destination_profile == other.destination_profile;
        SemanticComparison {
            equivalent: differences.is_empty() && profiles_match,
            claims_pixel_identity: false,
            profiles_match,
            differences,
        }
    }
}

/// One property on which two normalised records disagree.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PropertyDifference {
    /// Property name.
    pub property: String,
    /// Outcome in the left record, if present there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<PropertyOutcome>,
    /// Outcome in the right record, if present there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<PropertyOutcome>,
}

/// The result of a normalised semantic comparison between two
/// hosts' records of one conversion.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SemanticComparison {
    /// Whether the normalised property outcomes and profiles agree.
    pub equivalent: bool,
    /// Always `false`: semantic equivalence is not pixel identity,
    /// and this comparison never claims it.
    pub claims_pixel_identity: bool,
    /// Whether source and destination profiles agree.
    pub profiles_match: bool,
    /// Per-property disagreements, sorted by property name.
    pub differences: Vec<PropertyDifference>,
}

/// What the next slices of #22585 still owe, recorded with slice 1
/// so the boundary stays visible in code: cross-host normalised
/// comparison is modelled here as data ([`MigrationRecord::
/// compare_normalized`]); wiring it into the #22041 migration
/// exercises and the #22177 export wrapper, and persisting records
/// in the event store, are the following slices. Importer ownership
/// stays in #22243.
pub const NEXT_SLICE_NOTE: &str = "slice 2: persist MigrationRecord in the event store and link \
    it from the #22041 migration exercises and the #22177 export wrapper; importer ownership \
    remains #22243";

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn fixture_properties() -> Vec<PropertyRecord> {
        vec![
            PropertyRecord {
                name: "cell_order".to_string(),
                outcome: PropertyOutcome::Preserved,
                evidence: "v2 cells carry the v1 sequence numbers verbatim".to_string(),
                source_value_digest: None,
                result_value_digest: None,
            },
            PropertyRecord {
                name: "date_timezone".to_string(),
                outcome: PropertyOutcome::Lost,
                evidence: "v2 dates are naive; the +02:00 offset is dropped by design".to_string(),
                source_value_digest: None,
                result_value_digest: None,
            },
            PropertyRecord {
                name: "custom_embed".to_string(),
                outcome: PropertyOutcome::Unsupported,
                evidence: "v2 has no embed block; the property cannot be represented".to_string(),
                source_value_digest: None,
                result_value_digest: None,
            },
        ]
    }

    fn fixture_record(authorized: bool) -> MigrationRecord {
        let mut private_fields = BTreeMap::new();
        private_fields.insert("owner_note".to_string(), "secret draft note".to_string());
        MigrationRecord::new(
            "mig-notebook-1".to_string(),
            b"notebook v1 bytes".to_vec(),
            b"notebook v2 bytes".to_vec(),
            "notebook-schema-v1".to_string(),
            "notebook-schema-v2".to_string(),
            "notebook-converter".to_string(),
            "1.4.0".to_string(),
            BTreeMap::new(),
            1_700_000_000,
            fixture_properties(),
            SourceReference {
                source_id: "notebook-42".to_string(),
                authorized,
                title: Some("Private Trip Notebook".to_string()),
                private_fields,
            },
        )
        .expect("fixture record is valid")
    }

    /// Oracle: the #22585 slice-1 fixture expectation — one lossless,
    /// one intentionally lossy, and one unsupported property, each
    /// reported with provenance and digests over the retained bytes.
    #[test]
    fn test_migration_record_provenance_and_property_outcomes() {
        let record = fixture_record(true);
        assert_eq!(record.original_digest, digest_hex(b"notebook v1 bytes"));
        assert_eq!(record.result_digest, digest_hex(b"notebook v2 bytes"));
        assert_eq!(record.converter_name, "notebook-converter");
        assert_eq!(record.converter_version, "1.4.0");
        assert_eq!(record.source_profile, "notebook-schema-v1");
        assert_eq!(record.destination_profile, "notebook-schema-v2");
        let outcomes: BTreeMap<String, PropertyOutcome> = record.normalized_semantics();
        assert_eq!(outcomes["cell_order"], PropertyOutcome::Preserved);
        assert_eq!(outcomes["date_timezone"], PropertyOutcome::Lost);
        assert_eq!(outcomes["custom_embed"], PropertyOutcome::Unsupported);
        assert!(record.traces_result(&record.result_digest));
        assert!(!record.traces_result(&record.original_digest));
    }

    /// Oracle: the #22585 privacy rule — a denied source reference
    /// exposes no source title or private fields, in the view or in
    /// its serialised form.
    #[test]
    fn test_denied_source_reference_reveals_no_title_or_private_fields() {
        let denied = fixture_record(false).source.reader_view();
        assert_eq!(denied.source_id, "notebook-42");
        assert_eq!(denied.title, None);
        assert!(denied.private_fields.is_empty());
        let serialised = serde_json::to_string(&denied).expect("view serialises");
        assert!(!serialised.contains("Private Trip Notebook"));
        assert!(!serialised.contains("secret draft note"));

        let granted = fixture_record(true).source.reader_view();
        assert_eq!(granted.title.as_deref(), Some("Private Trip Notebook"));
        assert_eq!(
            granted.private_fields.get("owner_note").map(String::as_str),
            Some("secret draft note")
        );
    }

    /// Oracle: the #22585 two-host rule — the same authorised
    /// observation recorded on two hosts, with properties supplied
    /// in a different order, compares equivalent on normalised
    /// semantics, and the comparison claims no pixel identity.
    #[test]
    fn test_compare_normalized_two_hosts_agree() {
        let host_a = fixture_record(true);
        let mut reversed = fixture_properties();
        reversed.reverse();
        let host_b = MigrationRecord::new(
            "mig-notebook-1".to_string(),
            b"notebook v1 bytes".to_vec(),
            b"notebook v2 bytes".to_vec(),
            "notebook-schema-v1".to_string(),
            "notebook-schema-v2".to_string(),
            "notebook-converter".to_string(),
            "1.4.0".to_string(),
            BTreeMap::new(),
            1_700_000_000,
            reversed,
            SourceReference {
                source_id: "notebook-42".to_string(),
                authorized: true,
                title: None,
                private_fields: BTreeMap::new(),
            },
        )
        .expect("second host record is valid");
        let comparison = host_a.compare_normalized(&host_b);
        assert!(comparison.equivalent);
        assert!(comparison.profiles_match);
        assert!(comparison.differences.is_empty());
        assert!(!comparison.claims_pixel_identity);
    }

    /// Oracle: a property whose outcome differs between hosts is a
    /// named difference, and the records are not equivalent.
    #[test]
    fn validate_rejects_nonadjacent_duplicate_property_after_serde_round_trip() {
        let mut record = fixture_record(true);
        record.properties.reverse();
        assert_eq!(record.validate(), Ok(()));
        let mut repeated = record.properties[0].clone();
        let duplicate_name = repeated.name.clone();
        repeated.outcome = PropertyOutcome::Unknown;
        record.properties.push(repeated);

        let encoded = serde_json::to_vec(&record).expect("fixture serializes");
        let decoded: MigrationRecord =
            serde_json::from_slice(&encoded).expect("fixture round trips");
        assert_eq!(
            decoded.validate(),
            Err(MigrationRecordError::DuplicateProperty(duplicate_name))
        );
    }

    #[test]
    fn test_compare_normalized_detects_difference() {
        let host_a = fixture_record(true);
        let mut changed = fixture_properties();
        changed[0].outcome = PropertyOutcome::Unknown;
        let host_b = MigrationRecord {
            properties: {
                let mut properties = changed;
                properties.sort_by(|a, b| a.name.cmp(&b.name));
                properties
            },
            ..fixture_record(true)
        };
        let comparison = host_a.compare_normalized(&host_b);
        assert!(!comparison.equivalent);
        assert_eq!(comparison.differences.len(), 1);
        assert_eq!(comparison.differences[0].property, "cell_order");
        assert_eq!(
            comparison.differences[0].left,
            Some(PropertyOutcome::Preserved)
        );
        assert_eq!(
            comparison.differences[0].right,
            Some(PropertyOutcome::Unknown)
        );
    }

    /// Oracle: the retained-bytes invariant — mutating the retained
    /// original after construction breaks validation, because the
    /// stored digest no longer matches the bytes.
    #[test]
    fn test_validate_detects_tampered_bytes() {
        let mut record = fixture_record(true);
        record.original_bytes.push(0);
        assert_eq!(
            record.validate(),
            Err(MigrationRecordError::DigestMismatch("original"))
        );
    }

    /// Oracle: property-based invariant over generated outcomes —
    /// for any outcome assignment, the normalised map round-trips
    /// exactly the assigned outcomes (model: the input map itself).
    #[test]
    fn test_normalized_semantics_round_trip_model() {
        let all = [
            PropertyOutcome::Preserved,
            PropertyOutcome::Lost,
            PropertyOutcome::Unsupported,
            PropertyOutcome::Unknown,
        ];
        for (index, outcome) in all.iter().enumerate() {
            let properties = vec![PropertyRecord {
                name: format!("property_{index}"),
                outcome: *outcome,
                evidence: "generated fixture".to_string(),
                source_value_digest: None,
                result_value_digest: None,
            }];
            let record = MigrationRecord::new(
                "mig-model".to_string(),
                b"original".to_vec(),
                b"result".to_vec(),
                "v1".to_string(),
                "v2".to_string(),
                "converter".to_string(),
                "0.1.0".to_string(),
                BTreeMap::new(),
                0,
                properties,
                SourceReference {
                    source_id: "source-1".to_string(),
                    authorized: true,
                    title: None,
                    private_fields: BTreeMap::new(),
                },
            )
            .expect("model record is valid");
            let semantics = record.normalized_semantics();
            assert_eq!(semantics.len(), 1);
            assert_eq!(semantics[&format!("property_{index}")], *outcome);
            assert!(record.compare_normalized(&record).equivalent);
        }
    }

    #[test]
    fn migration_record_types_reject_unknown_fields() {
        let source = SourceReference {
            source_id: "source-1".to_string(),
            authorized: false,
            title: None,
            private_fields: BTreeMap::new(),
        };
        let mut src_val = serde_json::to_value(&source).expect("serialize source");
        src_val
            .as_object_mut()
            .expect("source object")
            .insert("smuggled".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<SourceReference>(src_val).is_err());

        let prop = fixture_properties()
            .into_iter()
            .next()
            .expect("fixture property");
        let mut prop_val = serde_json::to_value(&prop).expect("serialize property");
        prop_val
            .as_object_mut()
            .expect("property object")
            .insert("smuggled".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<PropertyRecord>(prop_val).is_err());
    }
}
