//! Causal resume positions for live graph subscriptions.
//!
//! A GraphSub watermark names a position in one store's append log and
//! binds that position to both the previous delta digest and the policy
//! epoch under which it was observed. It deliberately carries no wall-clock
//! time: timestamps cannot establish causal order or detect a rewritten log.

use std::fmt;

use crate::canonical_cbor::{CborError, Value, decode_canonical, encode_canonical};

/// Canonical GraphSub watermark encoding version.
pub const CAUSAL_WATERMARK_VERSION: u64 = 1;

/// A single-store causal position suitable for a snapshot boundary or
/// subscription resume cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CausalWatermark {
    store_epoch: u64,
    log_sequence: u64,
    previous_delta_digest: [u8; 32],
    policy_epoch: u64,
}

impl CausalWatermark {
    /// Builds a watermark from the store and policy epochs, log sequence,
    /// and digest of the delta immediately before that sequence.
    #[must_use]
    pub const fn new(
        store_epoch: u64,
        log_sequence: u64,
        previous_delta_digest: [u8; 32],
        policy_epoch: u64,
    ) -> Self {
        Self {
            store_epoch,
            log_sequence,
            previous_delta_digest,
            policy_epoch,
        }
    }

    /// The store incarnation that owns this log position.
    #[must_use]
    pub const fn store_epoch(self) -> u64 {
        self.store_epoch
    }

    /// The next log sequence after the represented prefix.
    #[must_use]
    pub const fn log_sequence(self) -> u64 {
        self.log_sequence
    }

    /// Digest of the delta immediately before `log_sequence`.
    #[must_use]
    pub const fn previous_delta_digest(self) -> [u8; 32] {
        self.previous_delta_digest
    }

    /// The authorization policy epoch under which this position was read.
    #[must_use]
    pub const fn policy_epoch(self) -> u64 {
        self.policy_epoch
    }

    /// Returns the canonical value for this watermark.
    #[must_use]
    pub fn to_value(self) -> Value {
        Value::Map(vec![
            (
                Value::Text("v".into()),
                Value::UInt(CAUSAL_WATERMARK_VERSION),
            ),
            (
                Value::Text("store_epoch".into()),
                Value::UInt(self.store_epoch),
            ),
            (
                Value::Text("log_sequence".into()),
                Value::UInt(self.log_sequence),
            ),
            (
                Value::Text("previous_delta_digest".into()),
                Value::Bytes(self.previous_delta_digest.to_vec()),
            ),
            (
                Value::Text("policy_epoch".into()),
                Value::UInt(self.policy_epoch),
            ),
        ])
    }

    /// Encodes the watermark as canonical CBOR.
    ///
    /// # Errors
    ///
    /// Returns [`GraphSubError::Cbor`] if the canonical encoder rejects the
    /// value (which should not occur for a watermark constructed here).
    pub fn canonical_bytes(self) -> Result<Vec<u8>, GraphSubError> {
        Ok(encode_canonical(&self.to_value())?)
    }

    /// Decodes a canonical CBOR watermark, rejecting unknown fields and
    /// wrong field types so an older reader cannot silently ignore a new
    /// security-relevant dimension.
    ///
    /// # Errors
    ///
    /// Returns an error for invalid CBOR, an unsupported version, missing,
    /// duplicate or unknown fields, and fields with the wrong type or size.
    pub fn decode(bytes: &[u8]) -> Result<Self, GraphSubError> {
        Self::from_value(&decode_canonical(bytes)?)
    }

    /// Decodes a watermark from an already-decoded canonical value.
    ///
    /// # Errors
    ///
    /// Returns an error for a non-map value, unsupported version, missing,
    /// duplicate or unknown fields, and fields with the wrong type or size.
    pub fn from_value(value: &Value) -> Result<Self, GraphSubError> {
        let Value::Map(entries) = value else {
            return Err(GraphSubError::Malformed("watermark must be a map"));
        };
        let mut version = None;
        let mut store_epoch = None;
        let mut log_sequence = None;
        let mut previous_delta_digest = None;
        let mut policy_epoch = None;

        for (key, value) in entries {
            let Value::Text(name) = key else {
                return Err(GraphSubError::Malformed("watermark keys must be text"));
            };
            match (name.as_str(), value) {
                ("v", Value::UInt(value)) => set_once(&mut version, *value, name)?,
                ("store_epoch", Value::UInt(value)) => {
                    set_once(&mut store_epoch, *value, name)?;
                }
                ("log_sequence", Value::UInt(value)) => {
                    set_once(&mut log_sequence, *value, name)?;
                }
                ("policy_epoch", Value::UInt(value)) => {
                    set_once(&mut policy_epoch, *value, name)?;
                }
                ("previous_delta_digest", Value::Bytes(value)) if value.len() == 32 => {
                    let digest: [u8; 32] = value
                        .as_slice()
                        .try_into()
                        .map_err(|_| GraphSubError::Malformed("digest must be 32 bytes"))?;
                    set_once(&mut previous_delta_digest, digest, name)?;
                }
                (
                    "v" | "store_epoch" | "log_sequence" | "previous_delta_digest" | "policy_epoch",
                    _,
                ) => {
                    return Err(GraphSubError::Malformed(
                        "watermark field has the wrong type or size",
                    ));
                }
                _ => return Err(GraphSubError::UnknownField(name.clone())),
            }
        }

        if version != Some(CAUSAL_WATERMARK_VERSION) {
            return Err(GraphSubError::Malformed(
                "unsupported or missing watermark version",
            ));
        }
        Ok(Self {
            store_epoch: store_epoch.ok_or(GraphSubError::MissingField("store_epoch"))?,
            log_sequence: log_sequence.ok_or(GraphSubError::MissingField("log_sequence"))?,
            previous_delta_digest: previous_delta_digest
                .ok_or(GraphSubError::MissingField("previous_delta_digest"))?,
            policy_epoch: policy_epoch.ok_or(GraphSubError::MissingField("policy_epoch"))?,
        })
    }
}

fn set_once<T>(slot: &mut Option<T>, value: T, name: &str) -> Result<(), GraphSubError> {
    if slot.replace(value).is_some() {
        return Err(GraphSubError::DuplicateField(name.to_owned()));
    }
    Ok(())
}

/// A malformed or unsupported GraphSub watermark.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GraphSubError {
    /// The canonical CBOR value is invalid.
    Cbor(CborError),
    /// A required field is absent.
    MissingField(&'static str),
    /// A field occurs more than once.
    DuplicateField(String),
    /// A field is not part of this version's closed schema.
    UnknownField(String),
    /// A known field has an invalid shape or version.
    Malformed(&'static str),
}

impl From<CborError> for GraphSubError {
    fn from(value: CborError) -> Self {
        Self::Cbor(value)
    }
}

impl fmt::Display for GraphSubError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cbor(error) => write!(f, "invalid canonical CBOR watermark: {error}"),
            Self::MissingField(field) => write!(f, "watermark is missing {field}"),
            Self::DuplicateField(field) => write!(f, "watermark repeats {field}"),
            Self::UnknownField(field) => write!(f, "unknown critical watermark field {field:?}"),
            Self::Malformed(reason) => f.write_str(reason),
        }
    }
}

impl std::error::Error for GraphSubError {}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

    use super::{CAUSAL_WATERMARK_VERSION, CausalWatermark, GraphSubError};
    use crate::canonical_cbor::{Value, encode_canonical};
    use proptest::prelude::*;

    fn watermark_value(
        store_epoch: u64,
        log_sequence: u64,
        digest: [u8; 32],
        policy_epoch: u64,
    ) -> Value {
        CausalWatermark::new(store_epoch, log_sequence, digest, policy_epoch).to_value()
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        #[test]
        fn canonical_round_trip_is_a_bijection(
            store_epoch in any::<u64>(),
            log_sequence in any::<u64>(),
            digest in any::<[u8; 32]>(),
            policy_epoch in any::<u64>(),
        ) {
            let expected = CausalWatermark::new(store_epoch, log_sequence, digest, policy_epoch);
            let encoded = expected.canonical_bytes().unwrap();
            prop_assert_eq!(CausalWatermark::decode(&encoded).unwrap(), expected);
        }
    }

    #[test]
    fn decoder_rejects_unknown_fields_and_non_32_byte_digests() {
        let mut value = watermark_value(1, 2, [3; 32], 4);
        let Value::Map(entries) = &mut value else {
            unreachable!()
        };
        entries.push((Value::Text("wall_clock_ms".into()), Value::UInt(99)));
        let encoded = encode_canonical(&value).unwrap();
        assert!(matches!(
            CausalWatermark::decode(&encoded),
            Err(GraphSubError::UnknownField(field)) if field == "wall_clock_ms"
        ));

        let malformed = Value::Map(vec![
            (
                Value::Text("v".into()),
                Value::UInt(CAUSAL_WATERMARK_VERSION),
            ),
            (Value::Text("store_epoch".into()), Value::UInt(1)),
            (Value::Text("log_sequence".into()), Value::UInt(2)),
            (
                Value::Text("previous_delta_digest".into()),
                Value::Bytes(vec![0; 31]),
            ),
            (Value::Text("policy_epoch".into()), Value::UInt(4)),
        ]);
        let encoded = encode_canonical(&malformed).unwrap();
        assert!(matches!(
            CausalWatermark::decode(&encoded),
            Err(GraphSubError::Malformed(_))
        ));
    }
}
