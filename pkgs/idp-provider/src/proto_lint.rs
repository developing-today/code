//! Protobuf schema lint (issue #25432).
//!
//! Oracles: the Protocol Buffers language guide — a removed field's
//! number and name must be declared `reserved`, or a later schema can
//! reuse the number for a different field and silently corrupt the
//! wire meaning of stored data; field numbers 19000..=19999 are
//! reserved for the protobuf implementation itself and 1..=536870911
//! (2^29 - 1) is the only legal range. Signed values that are usually
//! small deltas belong in `sint32`/`sint64`, whose zigzag encoding is
//! compact for negative numbers, where plain `int32`/`int64` sign-
//! extend to a 10-byte varint. A `string` field is UTF-8-validated on
//! the wire, so arbitrary binary payloads must be `bytes`. And a
//! length-delimited field's length prefix is a varint32: no single
//! field can reach the 2 GiB wire ceiling, so a declared size budget
//! above `i32::MAX` can never be honoured.

/// One field in a message, reduced to what the rules inspect.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProtoField {
    pub number: u32,
    pub name: String,
    /// The declared scalar/message type, e.g. `"int64"`, `"string"`.
    pub ty: String,
    /// The field carries signed deltas (usually small, often negative).
    pub signed_delta: bool,
    /// The field carries arbitrary binary payload bytes.
    pub binary_payload: bool,
    /// A declared maximum payload length, when the schema states one.
    pub declared_max_len: Option<u64>,
}

/// One message: its live fields plus its retirement record.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProtoMessage {
    pub name: String,
    pub fields: Vec<ProtoField>,
    /// Field numbers retired by removal, as recorded by the author.
    pub retired_numbers: Vec<u32>,
    /// `reserved` number ranges, inclusive at both ends.
    pub reserved_numbers: Vec<(u32, u32)>,
    /// Field names retired by removal.
    pub retired_names: Vec<String>,
    /// `reserved` field names.
    pub reserved_names: Vec<String>,
}

/// The lint rules, one per acceptance criterion.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProtoRule {
    /// A retired field number has no covering `reserved` range.
    RetiredNumberNotReserved,
    /// A retired field name has no `reserved` name declaration.
    RetiredNameNotReserved,
    /// A `reserved` range covers a live field's number.
    ReservedOverlapsLiveField,
    /// A field number is outside 1..=536870911 or inside the
    /// implementation-reserved 19000..=19999 band.
    FieldNumberOutOfRange,
    /// A signed-delta field uses `int32`/`int64` instead of the
    /// zigzag-encoded `sint32`/`sint64`.
    SignedDeltaNotSInt,
    /// A binary-payload field is declared `string` (UTF-8-validated)
    /// instead of `bytes`.
    BinaryPayloadAsString,
    /// A declared maximum length exceeds the varint32 wire ceiling.
    WireSizeCeilingExceeded,
}

/// One rule violation in one message.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProtoFinding {
    pub rule: ProtoRule,
    pub detail: String,
}

/// The largest legal protobuf field number: 2^29 - 1.
pub const MAX_FIELD_NUMBER: u32 = 536_870_911;
/// The largest length a varint32 length prefix can declare.
pub const MAX_WIRE_LEN: u64 = i32::MAX as u64;

fn number_reserved(message: &ProtoMessage, number: u32) -> bool {
    message
        .reserved_numbers
        .iter()
        .any(|&(lo, hi)| lo <= number && number <= hi)
}

/// Lint one message against every rule.
#[must_use]
pub fn lint_message(message: &ProtoMessage) -> Vec<ProtoFinding> {
    let mut findings = Vec::new();
    for &number in &message.retired_numbers {
        if !number_reserved(message, number) {
            findings.push(ProtoFinding {
                rule: ProtoRule::RetiredNumberNotReserved,
                detail: format!(
                    "{}: retired field number {number} has no reserved declaration",
                    message.name
                ),
            });
        }
    }
    for name in &message.retired_names {
        if !message.reserved_names.iter().any(|r| r == name) {
            findings.push(ProtoFinding {
                rule: ProtoRule::RetiredNameNotReserved,
                detail: format!(
                    "{}: retired field name {name:?} has no reserved declaration",
                    message.name
                ),
            });
        }
    }
    for field in &message.fields {
        if number_reserved(message, field.number) {
            findings.push(ProtoFinding {
                rule: ProtoRule::ReservedOverlapsLiveField,
                detail: format!(
                    "{}: field {} ({}) is inside a reserved range",
                    message.name, field.number, field.name
                ),
            });
        }
        if field.number == 0
            || field.number > MAX_FIELD_NUMBER
            || (19_000..=19_999).contains(&field.number)
        {
            findings.push(ProtoFinding {
                rule: ProtoRule::FieldNumberOutOfRange,
                detail: format!(
                    "{}: field {} ({}) is not a legal protobuf field number",
                    message.name, field.number, field.name
                ),
            });
        }
        if field.signed_delta && (field.ty == "int32" || field.ty == "int64") {
            findings.push(ProtoFinding {
                rule: ProtoRule::SignedDeltaNotSInt,
                detail: format!(
                    "{}: field {} ({}) is a signed delta typed {}; use sint{}",
                    message.name,
                    field.number,
                    field.name,
                    field.ty,
                    &field.ty[3..]
                ),
            });
        }
        if field.binary_payload && field.ty == "string" {
            findings.push(ProtoFinding {
                rule: ProtoRule::BinaryPayloadAsString,
                detail: format!(
                    "{}: field {} ({}) carries binary payload as string; use bytes",
                    message.name, field.number, field.name
                ),
            });
        }
        if let Some(max) = field.declared_max_len {
            if max > MAX_WIRE_LEN {
                findings.push(ProtoFinding {
                    rule: ProtoRule::WireSizeCeilingExceeded,
                    detail: format!(
                        "{}: field {} ({}) declares max length {max}, above the {MAX_WIRE_LEN}-byte wire ceiling",
                        message.name, field.number, field.name
                    ),
                });
            }
        }
    }
    findings
}

/// Lint a whole schema (a set of messages), concatenating findings.
#[must_use]
pub fn lint_schema(messages: &[ProtoMessage]) -> Vec<ProtoFinding> {
    messages.iter().flat_map(lint_message).collect()
}
