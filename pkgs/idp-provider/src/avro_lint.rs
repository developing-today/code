//! Avro schema and single-object framing lint (issue #25398).
//!
//! Oracles: the Apache Avro specification — a field whose `default`
//! is `null` must declare `"null"` as the *first* branch of its
//! union, because a default value is read against the first branch
//! of the union; a declared `null` default with no `"null"` branch at
//! all can never validate. And single-object encoding frames a
//! record as the two magic bytes `C3 01`, the 8-byte little-endian
//! CRC-64-AVRO fingerprint of the writer schema, then the binary
//! record — a standalone binary producer that omits the frame leaves
//! its reader no schema fingerprint to resolve against.

/// One field in a record schema, reduced to what the rules inspect.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AvroField {
    pub name: String,
    /// The union branches in declared order, when the field is a union.
    pub union: Option<Vec<String>>,
    /// The field declares `"default": null`.
    pub has_null_default: bool,
}

/// One producer's framing behaviour.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AvroProducer {
    pub name: String,
    /// Emits standalone single records (not a container file).
    pub standalone_binary: bool,
    /// Wraps records in the single-object (`C3 01`) frame.
    pub single_object_framed: bool,
}

/// The lint rules, one per acceptance criterion.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AvroRule {
    /// `"default": null` declared but `"null"` is not the first
    /// union branch.
    NullDefaultNotFirstBranch,
    /// `"default": null` declared but the union has no `"null"`
    /// branch at all.
    NullDefaultWithoutNullBranch,
    /// A standalone binary producer emits records with no
    /// single-object frame.
    UnframedStandaloneRecord,
}

/// One rule violation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AvroFinding {
    pub rule: AvroRule,
    pub detail: String,
}

/// The single-object encoding magic: the bytes `C3 01`.
pub const SINGLE_OBJECT_MAGIC: [u8; 2] = [0xC3, 0x01];
/// Header length: 2 magic bytes + the 8-byte schema fingerprint.
pub const SINGLE_OBJECT_HEADER_LEN: usize = 10;

/// Lint one field's nullable-union shape.
#[must_use]
pub fn lint_field(field: &AvroField) -> Vec<AvroFinding> {
    let mut findings = Vec::new();
    if field.has_null_default {
        match &field.union {
            Some(branches) => {
                if !branches.iter().any(|b| b == "null") {
                    findings.push(AvroFinding {
                        rule: AvroRule::NullDefaultWithoutNullBranch,
                        detail: format!(
                            "field {} declares default null but its union has no \"null\" branch",
                            field.name
                        ),
                    });
                } else if branches.first().map(String::as_str) != Some("null") {
                    findings.push(AvroFinding {
                        rule: AvroRule::NullDefaultNotFirstBranch,
                        detail: format!(
                            "field {} declares default null but \"null\" is not the first union branch",
                            field.name
                        ),
                    });
                }
            }
            None => {
                findings.push(AvroFinding {
                    rule: AvroRule::NullDefaultWithoutNullBranch,
                    detail: format!(
                        "field {} declares default null but is not a union with a \"null\" branch",
                        field.name
                    ),
                });
            }
        }
    }
    findings
}

/// Lint one producer's framing behaviour.
#[must_use]
pub fn lint_producer(producer: &AvroProducer) -> Vec<AvroFinding> {
    if producer.standalone_binary && !producer.single_object_framed {
        return vec![AvroFinding {
            rule: AvroRule::UnframedStandaloneRecord,
            detail: format!(
                "producer {} emits standalone binary records without the C3 01 single-object frame",
                producer.name
            ),
        }];
    }
    Vec::new()
}

/// Parse a single-object frame header, returning the writer schema's
/// 8-byte CRC-64-AVRO fingerprint.
///
/// # Errors
/// Returns a description when `bytes` is shorter than the header or
/// does not start with the `C3 01` magic.
pub fn parse_single_object_header(bytes: &[u8]) -> Result<[u8; 8], String> {
    if bytes.len() < SINGLE_OBJECT_HEADER_LEN {
        return Err(format!(
            "single-object frame is {} bytes, shorter than the {SINGLE_OBJECT_HEADER_LEN}-byte header",
            bytes.len()
        ));
    }
    if bytes[..2] != SINGLE_OBJECT_MAGIC {
        return Err(format!(
            "single-object frame starts with {:02x?}, not the C3 01 magic",
            &bytes[..2]
        ));
    }
    let mut fingerprint = [0u8; 8];
    fingerprint.copy_from_slice(&bytes[2..SINGLE_OBJECT_HEADER_LEN]);
    Ok(fingerprint)
}

/// Wrap a binary record in a single-object frame under `fingerprint`.
#[must_use]
pub fn wrap_single_object(fingerprint: &[u8; 8], record: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(SINGLE_OBJECT_HEADER_LEN + record.len());
    out.extend_from_slice(&SINGLE_OBJECT_MAGIC);
    out.extend_from_slice(fingerprint);
    out.extend_from_slice(record);
    out
}
