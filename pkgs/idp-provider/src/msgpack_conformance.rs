//! MessagePack shortest-encoding and Timestamp (-1)
//! conformance model (issue #25350, msgpack spec).
//!
//! Oracles: integers MUST be examined for their shortest
//! representation — a conforming encoder emits the
//! minimal-width form (fixint before uint8 before uint16 …),
//! and a strict decoder flags wider-than-needed encodings
//! instead of accepting them silently. Timestamp ext type
//! -1 packs nanoseconds that MUST satisfy
//! `0 <= nanos <= 999_999_999` in the 32-, 64- and 96-bit
//! layouts; a decoder that trusts the field can be panicked
//! (or wrap) on a crafted value such as 2^30-1 in timestamp
//! 64, so out-of-range nanoseconds are a hard error, never
//! a panic and never a silent truncation. v4 `str` payloads
//! and v5 `bin` payloads share the length-prefixed shape:
//! str 8 (0xd9) data is readable where bin 8 (0xc4) is
//! expected by legacy readers only through the explicit
//! family check this module models.

/// Largest legal nanosecond field in any timestamp layout.
pub const MAX_NANOS: u32 = 999_999_999;

/// Ways a wire value can fail conformance. Decoding never
/// panics: every failure is one of these.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MsgpackError {
    /// The buffer ended before the value did.
    UnexpectedEof,
    /// A marker byte this model does not decode.
    UnknownMarker(u8),
    /// An integer used a wider form than its value needs.
    NonShortestEncoding,
    /// Timestamp nanoseconds outside `0..=999_999_999`.
    NanosOutOfRange(u32),
    /// A timestamp payload of a length other than 4, 8 or 12.
    BadTimestampLength(usize),
    /// A str/bin header from the wrong family was presented
    /// where the other family was required.
    FamilyMismatch,
}

/// Encode a signed integer in its shortest MessagePack form.
pub fn encode_int(value: i64) -> Vec<u8> {
    if value >= 0 {
        return encode_uint(value as u64);
    }
    if value >= -32 {
        return vec![(value as i8) as u8];
    }
    if value >= i64::from(i8::MIN) {
        return vec![0xd0, (value as i8) as u8];
    }
    if value >= i64::from(i16::MIN) {
        let mut out = vec![0xd1];
        out.extend_from_slice(&(value as i16).to_be_bytes());
        return out;
    }
    if value >= i64::from(i32::MIN) {
        let mut out = vec![0xd2];
        out.extend_from_slice(&(value as i32).to_be_bytes());
        return out;
    }
    let mut out = vec![0xd3];
    out.extend_from_slice(&value.to_be_bytes());
    out
}

/// Encode an unsigned integer in its shortest form.
pub fn encode_uint(value: u64) -> Vec<u8> {
    if value <= 0x7f {
        return vec![value as u8];
    }
    if value <= u64::from(u8::MAX) {
        return vec![0xcc, value as u8];
    }
    if value <= u64::from(u16::MAX) {
        let mut out = vec![0xcd];
        out.extend_from_slice(&(value as u16).to_be_bytes());
        return out;
    }
    if value <= u64::from(u32::MAX) {
        let mut out = vec![0xce];
        out.extend_from_slice(&(value as u32).to_be_bytes());
        return out;
    }
    let mut out = vec![0xcf];
    out.extend_from_slice(&value.to_be_bytes());
    out
}

/// Decode one integer at the start of `bytes`, returning the
/// value and the bytes consumed. With `strict` set, a
/// wider-than-shortest encoding is `NonShortestEncoding`.
pub fn decode_int(bytes: &[u8], strict: bool) -> Result<(i64, usize), MsgpackError> {
    let marker = *bytes.first().ok_or(MsgpackError::UnexpectedEof)?;
    let (value, used): (i64, usize) = match marker {
        0x00..=0x7f => (i64::from(marker), 1),
        0xe0..=0xff => ((marker as i8) as i64, 1),
        0xcc => (
            i64::from(*bytes.get(1).ok_or(MsgpackError::UnexpectedEof)?),
            2,
        ),
        0xcd => (
            i64::from(u16::from_be_bytes([
                *bytes.get(1).ok_or(MsgpackError::UnexpectedEof)?,
                *bytes.get(2).ok_or(MsgpackError::UnexpectedEof)?,
            ])),
            3,
        ),
        0xce => (
            i64::from(u32::from_be_bytes([
                *bytes.get(1).ok_or(MsgpackError::UnexpectedEof)?,
                *bytes.get(2).ok_or(MsgpackError::UnexpectedEof)?,
                *bytes.get(3).ok_or(MsgpackError::UnexpectedEof)?,
                *bytes.get(4).ok_or(MsgpackError::UnexpectedEof)?,
            ])),
            5,
        ),
        0xcf => {
            let raw = read_u64(bytes, 1)?;
            if raw > i64::MAX as u64 {
                return Err(MsgpackError::UnknownMarker(marker));
            }
            (raw as i64, 9)
        }
        0xd0 => (
            (*bytes.get(1).ok_or(MsgpackError::UnexpectedEof)? as i8) as i64,
            2,
        ),
        0xd1 => (
            i64::from(i16::from_be_bytes([
                *bytes.get(1).ok_or(MsgpackError::UnexpectedEof)?,
                *bytes.get(2).ok_or(MsgpackError::UnexpectedEof)?,
            ])),
            3,
        ),
        0xd2 => (
            i64::from(i32::from_be_bytes([
                *bytes.get(1).ok_or(MsgpackError::UnexpectedEof)?,
                *bytes.get(2).ok_or(MsgpackError::UnexpectedEof)?,
                *bytes.get(3).ok_or(MsgpackError::UnexpectedEof)?,
                *bytes.get(4).ok_or(MsgpackError::UnexpectedEof)?,
            ])),
            5,
        ),
        0xd3 => (read_u64(bytes, 1)? as i64, 9),
        other => return Err(MsgpackError::UnknownMarker(other)),
    };
    if strict && encode_int(value) != bytes[..used] {
        return Err(MsgpackError::NonShortestEncoding);
    }
    Ok((value, used))
}

fn read_u64(bytes: &[u8], at: usize) -> Result<u64, MsgpackError> {
    let mut buf = [0u8; 8];
    for (i, slot) in buf.iter_mut().enumerate() {
        *slot = *bytes.get(at + i).ok_or(MsgpackError::UnexpectedEof)?;
    }
    Ok(u64::from_be_bytes(buf))
}

/// A MessagePack Timestamp (ext type -1).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Timestamp {
    pub seconds: i64,
    pub nanos: u32,
}

impl Timestamp {
    /// Construct a timestamp, rejecting out-of-range
    /// nanoseconds instead of storing a value that would
    /// corrupt every later comparison.
    pub fn new(seconds: i64, nanos: u32) -> Result<Timestamp, MsgpackError> {
        if nanos > MAX_NANOS {
            return Err(MsgpackError::NanosOutOfRange(nanos));
        }
        Ok(Timestamp { seconds, nanos })
    }

    /// Encode in the smallest layout that fits: timestamp
    /// 32 when nanos is 0 and seconds fits u32, timestamp 64
    /// when seconds fits 34 bits, else timestamp 96.
    pub fn encode(&self) -> Vec<u8> {
        if self.nanos == 0 && self.seconds >= 0 && self.seconds <= i64::from(u32::MAX) {
            let mut out = vec![0xd6, 0xff];
            out.extend_from_slice(&(self.seconds as u32).to_be_bytes());
            return out;
        }
        if self.seconds >= 0 && self.seconds < (1i64 << 34) {
            let packed = (u64::from(self.nanos) << 34) | (self.seconds as u64);
            let mut out = vec![0xd7, 0xff];
            out.extend_from_slice(&packed.to_be_bytes());
            return out;
        }
        let mut out = vec![0xc7, 12, 0xff];
        out.extend_from_slice(&self.nanos.to_be_bytes());
        out.extend_from_slice(&self.seconds.to_be_bytes());
        out
    }

    /// Decode a timestamp from its ext payload (the bytes
    /// after the type byte): 4, 8 or 12 bytes. Crafted
    /// nanosecond fields are rejected, never panicked on.
    pub fn decode_payload(payload: &[u8]) -> Result<Timestamp, MsgpackError> {
        match payload.len() {
            4 => {
                let seconds = u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]);
                Timestamp::new(i64::from(seconds), 0)
            }
            8 => {
                let packed = read_u64(payload, 0)?;
                let nanos = (packed >> 34) as u32;
                let seconds = (packed & ((1u64 << 34) - 1)) as i64;
                Timestamp::new(seconds, nanos)
            }
            12 => {
                let nanos = u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]);
                let mut buf = [0u8; 8];
                buf.copy_from_slice(&payload[4..12]);
                Timestamp::new(i64::from_be_bytes(buf), nanos)
            }
            other => Err(MsgpackError::BadTimestampLength(other)),
        }
    }
}

/// Which length-prefixed family a header marker opens.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Family {
    Str,
    Bin,
}

/// Decode a str or bin header, returning the family, the
/// payload length and the header size. fixstr, str 8/16/32
/// and bin 8/16/32 are covered; anything else is
/// `UnknownMarker`.
pub fn decode_bytes_header(bytes: &[u8]) -> Result<(Family, usize, usize), MsgpackError> {
    let marker = *bytes.first().ok_or(MsgpackError::UnexpectedEof)?;
    let len_at = |at: usize| bytes.get(at).ok_or(MsgpackError::UnexpectedEof);
    match marker {
        0xa0..=0xbf => Ok((Family::Str, usize::from(marker & 0x1f), 1)),
        0xd9 => Ok((Family::Str, usize::from(*len_at(1)?), 2)),
        0xda => Ok((
            Family::Str,
            usize::from(u16::from_be_bytes([*len_at(1)?, *len_at(2)?])),
            3,
        )),
        0xdb => Ok((
            Family::Str,
            read_u64(
                &[
                    0,
                    0,
                    0,
                    0,
                    *len_at(1)?,
                    *len_at(2)?,
                    *len_at(3)?,
                    *len_at(4)?,
                ],
                0,
            )
            .unwrap_or(0) as usize,
            5,
        )),
        0xc4 => Ok((Family::Bin, usize::from(*len_at(1)?), 2)),
        0xc5 => Ok((
            Family::Bin,
            usize::from(u16::from_be_bytes([*len_at(1)?, *len_at(2)?])),
            3,
        )),
        0xc6 => Ok((
            Family::Bin,
            read_u64(
                &[
                    0,
                    0,
                    0,
                    0,
                    *len_at(1)?,
                    *len_at(2)?,
                    *len_at(3)?,
                    *len_at(4)?,
                ],
                0,
            )
            .unwrap_or(0) as usize,
            5,
        )),
        other => Err(MsgpackError::UnknownMarker(other)),
    }
}

/// The v4/v5 interoperability check: a reader that requires
/// `expected` must reject a header of the other family
/// (a v4 str payload is not a v5 bin payload, even though
/// the shapes rhyme).
pub fn expect_family(bytes: &[u8], expected: Family) -> Result<(usize, usize), MsgpackError> {
    let (family, len, used) = decode_bytes_header(bytes)?;
    if family != expected {
        return Err(MsgpackError::FamilyMismatch);
    }
    Ok((len, used))
}
