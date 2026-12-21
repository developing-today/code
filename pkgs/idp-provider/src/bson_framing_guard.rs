//! BSON decoder framing guard (#25565).
//!
//! Oracle: the issue's acceptance criteria, restating the BSON
//! specification — a BSON string is an int32 byte count (the
//! count INCLUDES the trailing terminator, so it is >= 1),
//! followed by that many bytes of UTF-8 whose last byte is 0x00;
//! and BSON UTC datetime (type 0x09, an int64 of milliseconds
//! since the Unix epoch) is a different type from the internal
//! timestamp (type 0x11, a uint64 whose high 32 bits are seconds
//! since the epoch and whose low 32 bits are an incrementing
//! ordinal) — a decoder must never reinterpret one as the other.
//!
//! The guard is pure byte validation: no I/O, no allocation
//! beyond the returned string slice.

/// BSON element type byte for UTC datetime ("Date").
pub const TYPE_DATETIME: u8 = 0x09;
/// BSON element type byte for the internal timestamp.
pub const TYPE_TIMESTAMP: u8 = 0x11;
/// BSON element type byte for a string.
pub const TYPE_STRING: u8 = 0x02;

/// Why a BSON string frame was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BsonError {
    /// Fewer than 5 bytes: no room for int32 + terminator.
    TooShort,
    /// The int32 length is < 1 (it must at least cover 0x00).
    LengthTooSmall,
    /// The int32 length does not match the frame size exactly.
    LengthMismatch,
    /// The final byte is not 0x00.
    MissingTerminator,
    /// A 0x00 appears before the final byte.
    InteriorNul,
    /// The payload is not valid UTF-8.
    InvalidUtf8,
    /// A temporal type byte that is neither Date nor Timestamp.
    UnknownTemporalType,
}

/// Validate and decode a BSON string frame: `int32 length`
/// (little-endian, includes terminator) + bytes + `0x00`.
/// Returns the string payload without the terminator.
pub fn parse_bson_string(frame: &[u8]) -> Result<&str, BsonError> {
    if frame.len() < 5 {
        return Err(BsonError::TooShort);
    }
    let len = i32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]);
    if len < 1 {
        return Err(BsonError::LengthTooSmall);
    }
    let len = len as usize;
    if frame.len() - 4 != len {
        return Err(BsonError::LengthMismatch);
    }
    let payload = &frame[4..];
    if payload[len - 1] != 0x00 {
        return Err(BsonError::MissingTerminator);
    }
    let body = &payload[..len - 1];
    if body.contains(&0x00) {
        return Err(BsonError::InteriorNul);
    }
    std::str::from_utf8(body).map_err(|_| BsonError::InvalidUtf8)
}

/// A decoded BSON temporal value, kept as two distinct variants
/// so Date and Timestamp can never be silently interchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BsonTemporal {
    /// UTC datetime: milliseconds since the Unix epoch (int64).
    Date { epoch_ms: i64 },
    /// Internal timestamp: seconds since the epoch in the high
    /// 32 bits, an incrementing ordinal in the low 32 bits.
    Timestamp { seconds: u32, increment: u32 },
}

/// Decode the 8 payload bytes of a temporal element, dispatched
/// strictly on the element type byte: 0x09 is a Date (signed
/// epoch milliseconds), 0x11 is a Timestamp (unsigned seconds +
/// ordinal). Any other type byte is rejected.
pub fn decode_temporal(type_byte: u8, payload: &[u8; 8]) -> Result<BsonTemporal, BsonError> {
    match type_byte {
        TYPE_DATETIME => Ok(BsonTemporal::Date {
            epoch_ms: i64::from_le_bytes(*payload),
        }),
        TYPE_TIMESTAMP => {
            let raw = u64::from_le_bytes(*payload);
            Ok(BsonTemporal::Timestamp {
                seconds: (raw >> 32) as u32,
                increment: (raw & 0xFFFF_FFFF) as u32,
            })
        }
        _ => Err(BsonError::UnknownTemporalType),
    }
}

/// Whether a type byte names a temporal element at all.
pub fn is_temporal_type(type_byte: u8) -> bool {
    type_byte == TYPE_DATETIME || type_byte == TYPE_TIMESTAMP
}
