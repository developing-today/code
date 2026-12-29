//! The #5808 postcard wire schema v1 outer frame, and the carrier
//! framings that carry its exact bytes (first slice of #21548, ID-ENV/1).
//!
//! The decision record `doc/2026-11-16_decision_id5808_postcard_wire_schema_v1.md`
//! fixes the frame as the postcard encoding of eleven positional fields
//! (D1): `major, minor, kind, flags, sender, recipient, stream_id,
//! sequence, timestamp_ms, extensions, payload`. This module is that
//! frame and nothing more:
//!
//! - [`FrameV1::encode`] writes the one canonical encoding, refusing a
//!   frame over the 1 MiB cap (D5).
//! - [`FrameV1::decode`] is the exact, deterministic decode of D3: the
//!   cap is checked before any parsing, every byte must be consumed, and
//!   the decoded value must re-encode to the very same bytes, so a
//!   non-minimal varint (a second spelling of one frame) is refused.
//! - [`FrameV1::endpoint_kind`] applies the D2 discriminator table at an
//!   endpoint; a relay forwards a frame whose kind it does not know
//!   without asking.
//! - [`carrier`] holds the stream, message, text and IDBUNDLE/1 archive
//!   framings. Each preserves the same canonical frame bytes.
//!
//! The D6 golden vectors are pinned in `tests/id_env_v1.rs`.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// The schema major this module reads and writes.
pub const SCHEMA_MAJOR: u16 = 1;

/// The whole-frame cap of D5: 1 MiB, header included.
pub const MAX_FRAME_BYTES: usize = 1 << 20;

/// Flag bit 0 (D4): the payload is compressed.
pub const FLAG_COMPRESSED: u8 = 0x01;
/// Flag bit 1 (D4): the payload is end-to-end encrypted.
pub const FLAG_ENCRYPTED: u8 = 0x02;
/// Flag bit 2 (D4): provenance only, the payload was carried as checked
/// chunks and reassembled before decode.
pub const FLAG_FRAGMENTED: u8 = 0x04;

/// The D2 discriminators assigned in v1. Append-only: a value is never
/// reused or renumbered, which `tests/id_env_v1.rs` pins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FrameKind {
    /// 0: capability negotiation.
    CapabilityNegotiation,
    /// 1: handshake / identity.
    Handshake,
    /// 2: direct message.
    Direct,
    /// 3: relayed message.
    Relayed,
    /// 4: control / keepalive.
    Control,
    /// 5: error (first payload byte is an [`ErrorCode`]).
    Error,
    /// 6: diagnostic / trace.
    Diagnostic,
}

impl FrameKind {
    /// The wire value of this kind.
    #[must_use]
    pub const fn wire(self) -> u16 {
        match self {
            Self::CapabilityNegotiation => 0,
            Self::Handshake => 1,
            Self::Direct => 2,
            Self::Relayed => 3,
            Self::Control => 4,
            Self::Error => 5,
            Self::Diagnostic => 6,
        }
    }

    /// The kind with this wire value, if v1 assigns one.
    #[must_use]
    pub const fn from_wire(value: u16) -> Option<Self> {
        Some(match value {
            0 => Self::CapabilityNegotiation,
            1 => Self::Handshake,
            2 => Self::Direct,
            3 => Self::Relayed,
            4 => Self::Control,
            5 => Self::Error,
            6 => Self::Diagnostic,
            _ => return None,
        })
    }
}

/// The D2 error-kind codes, the first payload byte of an error frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorCode {
    /// 0x01: unsupported version.
    UnsupportedVersion = 0x01,
    /// 0x02: unknown message type.
    UnknownType = 0x02,
    /// 0x03: truncated frame.
    TruncatedFrame = 0x03,
    /// 0x04: oversized frame.
    OversizedFrame = 0x04,
    /// 0x05: no common version.
    NoCommonVersion = 0x05,
}

/// Why a frame was refused. Every refusal maps to a D2 error code, so an
/// endpoint can always answer with an error frame where a reply is
/// possible (no silent coercion, D3 rule 4).
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum FrameError {
    /// The encoded frame is over [`MAX_FRAME_BYTES`].
    #[error("frame of {0} bytes is over the 1 MiB cap")]
    Oversized(usize),
    /// A framed carrier unit is over its carrier-specific size limit.
    #[error("carrier unit of {length} bytes exceeds its {limit} byte cap")]
    OversizedCarrier { length: usize, limit: usize },
    /// The bytes end before the last field does.
    #[error("frame is truncated")]
    Truncated,
    /// Bytes remain after the eleventh field.
    #[error("{0} trailing bytes after the frame")]
    Trailing(usize),
    /// The bytes decode, but not in their one canonical spelling (for
    /// example a non-minimal varint).
    #[error("frame is not in its canonical encoding")]
    NonCanonical,
    /// Any other malformed field.
    #[error("malformed frame: {0}")]
    Malformed(String),
    /// The frame's major is not [`SCHEMA_MAJOR`].
    #[error("unsupported schema major {0}")]
    UnsupportedMajor(u16),
    /// The kind is outside the v1 table (an endpoint-level refusal).
    #[error("unassigned frame kind {0}")]
    UnknownKind(u16),
    /// An extension used the reserved type 0x0000.
    #[error("extension type 0x0000 is reserved")]
    ReservedExtension,
}

impl FrameError {
    /// The D2 error code an endpoint answers this refusal with.
    #[must_use]
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::Oversized(_) | Self::OversizedCarrier { .. } => ErrorCode::OversizedFrame,
            Self::UnsupportedMajor(_) => ErrorCode::UnsupportedVersion,
            Self::UnknownKind(_) => ErrorCode::UnknownType,
            Self::Truncated
            | Self::Trailing(_)
            | Self::NonCanonical
            | Self::Malformed(_)
            | Self::ReservedExtension => ErrorCode::TruncatedFrame,
        }
    }
}

/// One #5808 v1 frame. Field order is the wire format (D1): postcard
/// encodes struct fields in declaration order with no names or padding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrameV1 {
    /// Schema major (1).
    pub major: u16,
    /// Schema minor.
    pub minor: u16,
    /// D2 discriminator, kept as the raw wire value so a relay can carry
    /// a kind it does not know.
    pub kind: u16,
    /// D4 flag bits.
    pub flags: u8,
    /// The sender's endpoint ID.
    pub sender: [u8; 32],
    /// The addressed recipient, or none for broadcast / relay-routed.
    pub recipient: Option<[u8; 32]>,
    /// Stream ID, 0 for a single-frame exchange.
    pub stream_id: u64,
    /// Per-stream sequence.
    pub sequence: u64,
    /// Unix epoch milliseconds, 0 when the sender asserts no clock.
    pub timestamp_ms: u64,
    /// The TLV area: `(type, bytes)` in carried order.
    pub extensions: Vec<(u16, Vec<u8>)>,
    /// The opaque payload, typed only by `kind`.
    pub payload: Vec<u8>,
}

impl FrameV1 {
    /// The one canonical encoding of this frame.
    ///
    /// # Errors
    ///
    /// [`FrameError::Oversized`] when the encoding is over the cap, and
    /// [`FrameError::ReservedExtension`] for an extension of type 0.
    pub fn encode(&self) -> Result<Vec<u8>, FrameError> {
        let mut min_bytes = self.payload.len();
        for (kind, value) in &self.extensions {
            if *kind == 0 {
                return Err(FrameError::ReservedExtension);
            }
            min_bytes = min_bytes.saturating_add(value.len());
        }
        if min_bytes > MAX_FRAME_BYTES {
            return Err(FrameError::Oversized(min_bytes));
        }
        let bytes =
            postcard::to_allocvec(self).map_err(|err| FrameError::Malformed(err.to_string()))?;
        if bytes.len() > MAX_FRAME_BYTES {
            return Err(FrameError::Oversized(bytes.len()));
        }
        Ok(bytes)
    }

    /// The exact, canonical decode of D3. A relay uses this alone; an
    /// endpoint follows it with [`Self::endpoint_kind`].
    ///
    /// # Errors
    ///
    /// Oversized input before any parsing, then truncation, trailing
    /// bytes, a non-canonical spelling, a major other than 1, or a
    /// reserved extension type.
    pub fn decode(bytes: &[u8]) -> Result<Self, FrameError> {
        if bytes.len() > MAX_FRAME_BYTES {
            return Err(FrameError::Oversized(bytes.len()));
        }
        let (frame, rest) = postcard::take_from_bytes::<Self>(bytes).map_err(map_postcard)?;
        if !rest.is_empty() {
            return Err(FrameError::Trailing(rest.len()));
        }
        if frame.major != SCHEMA_MAJOR {
            return Err(FrameError::UnsupportedMajor(frame.major));
        }
        if frame.encode()? != bytes {
            return Err(FrameError::NonCanonical);
        }
        Ok(frame)
    }

    /// The frame's kind under the v1 table, as an endpoint reads it.
    ///
    /// # Errors
    ///
    /// [`FrameError::UnknownKind`] for a value v1 does not assign; the
    /// endpoint answers with error code 0x02.
    pub fn endpoint_kind(&self) -> Result<FrameKind, FrameError> {
        FrameKind::from_wire(self.kind).ok_or(FrameError::UnknownKind(self.kind))
    }

    /// The bytes of the one extension of `kind`, if present.
    ///
    /// # Errors
    ///
    /// [`FrameError::Malformed`] when the extension appears more than
    /// once, since two values for one routing field have no single
    /// meaning.
    pub fn extension(&self, kind: u16) -> Result<Option<&[u8]>, FrameError> {
        let mut found = None;
        for (entry_kind, value) in &self.extensions {
            if *entry_kind == kind {
                if found.is_some() {
                    return Err(FrameError::Malformed(format!(
                        "extension {kind:#06x} appears more than once"
                    )));
                }
                found = Some(value.as_slice());
            }
        }
        Ok(found)
    }
}

fn map_postcard(err: postcard::Error) -> FrameError {
    match err {
        postcard::Error::DeserializeUnexpectedEnd => FrameError::Truncated,
        other => FrameError::Malformed(other.to_string()),
    }
}

/// The carrier classes of the Track E layering contract (Layer 1). Each
/// wraps the exact frame bytes and gives them back unchanged; no carrier
/// re-encodes a frame.
pub mod carrier {
    use base64::Engine as _;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;

    use super::FrameV1;

    use super::{FrameError, MAX_FRAME_BYTES};

    /// The class a named carrier belongs to.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub enum CarrierClass {
        /// Stream carriers: `u32` big-endian length, then the frame.
        Stream,
        /// Message carriers: one frame per carrier message, as is.
        Message,
        /// Text carriers: base64url without padding (RFC 4648 §5).
        Text,
        /// Archive carrier: one verified IDBUNDLE/1 entry containing the frame.
        IdBundle,
    }

    /// The one entry name used by the ID-ENV/1 IDBUNDLE carrier profile.
    pub const IDBUNDLE_FRAME_ENTRY: &str = "id-env/1/frame.bin";
    /// The media type recorded for the canonical #5808 frame entry.
    pub const IDBUNDLE_FRAME_MEDIA_TYPE: &str = "application/vnd.id-env.v1-frame";

    const MAX_IDBUNDLE_BYTES: usize = MAX_FRAME_BYTES * 5 + 64 * 1024;

    /// The class of each carrier the ID-ENV/1 parity vectors cover.
    #[must_use]
    pub fn class_of(carrier: &str) -> Option<CarrierClass> {
        Some(match carrier {
            "quic" | "tor" => CarrierClass::Stream,
            "wss" | "mqtt" => CarrierClass::Message,
            "rest" | "email" => CarrierClass::Text,
            "idbundle" => CarrierClass::IdBundle,
            _ => return None,
        })
    }

    /// The security tier of a registered carrier, on the scale the
    /// whole id stack uses (`id-worlds`' `CarrierKind::security_tier`:
    /// 0 = plaintext, 1 = signed offline, 2 = TLS/TOFU, 3 = mutually
    /// authenticated E2E). This table is the carrier registry the
    /// ID-ENV/1 `min_carrier` floor check reads (#21548): a carrier
    /// that is not registered here has no tier a floor can be checked
    /// against, so floor checks fail closed on it.
    ///
    /// The assignments follow what each carrier is: Iroh QUIC and Tor
    /// onion services are end-to-end authenticated (3); `wss`, `rest`
    /// and `https-sse` are HTTPS/TLS, and `mqtt` is registered in its
    /// TLS profile (2); `email` and `idbundle` are store-and-forward
    /// carriers whose protection is the signed payload itself (1).
    #[must_use]
    pub fn security_tier_of(carrier: &str) -> Option<u8> {
        Some(match carrier {
            "quic" | "tor" => 3,
            "wss" | "mqtt" | "rest" | "https-sse" => 2,
            "email" | "idbundle" => 1,
            _ => return None,
        })
    }

    /// Wraps frame bytes for a carrier class.
    ///
    /// # Errors
    ///
    /// [`FrameError::Oversized`] for bytes over the frame or archive cap.
    pub fn wrap(class: CarrierClass, frame: &[u8]) -> Result<Vec<u8>, FrameError> {
        if frame.len() > MAX_FRAME_BYTES {
            return Err(FrameError::Oversized(frame.len()));
        }
        Ok(match class {
            CarrierClass::Stream => {
                let length = u32::try_from(frame.len())
                    .ok()
                    .ok_or(FrameError::Oversized(frame.len()))?;
                let mut out = Vec::with_capacity(frame.len() + 4);
                out.extend_from_slice(&length.to_be_bytes());
                out.extend_from_slice(frame);
                out
            }
            CarrierClass::Message => frame.to_vec(),
            CarrierClass::Text => URL_SAFE_NO_PAD.encode(frame).into_bytes(),
            CarrierClass::IdBundle => {
                let decoded = FrameV1::decode(frame)?;
                let bundle_id = bundle_id(frame);
                let author = sender_text(&decoded.sender);
                let archive = id_core::idbundle::IdBundleV1::pack(
                    bundle_id,
                    author,
                    vec![(
                        IDBUNDLE_FRAME_ENTRY.to_owned(),
                        IDBUNDLE_FRAME_MEDIA_TYPE.to_owned(),
                        frame.to_vec(),
                    )],
                )
                .map_err(|error| bundle_error("pack", error))?;
                let bytes = archive
                    .to_bytes()
                    .map_err(|error| bundle_error("encode", error))?;
                if bytes.len() > MAX_IDBUNDLE_BYTES {
                    return Err(FrameError::OversizedCarrier {
                        length: bytes.len(),
                        limit: MAX_IDBUNDLE_BYTES,
                    });
                }
                bytes
            }
        })
    }

    /// Recovers the exact frame bytes from one carrier unit.
    ///
    /// # Errors
    ///
    /// A length prefix that disagrees with the unit, malformed text armor,
    /// or an invalid IDBUNDLE/1 archive.
    pub fn unwrap(class: CarrierClass, unit: &[u8]) -> Result<Vec<u8>, FrameError> {
        match class {
            CarrierClass::Stream => {
                let (prefix, body) = unit.split_at_checked(4).ok_or(FrameError::Truncated)?;
                let mut length = [0_u8; 4];
                length.copy_from_slice(prefix);
                let length = usize::try_from(u32::from_be_bytes(length))
                    .map_err(|err| FrameError::Malformed(format!("length prefix: {err}")))?;
                if length > MAX_FRAME_BYTES {
                    return Err(FrameError::Oversized(length));
                }
                if body.len() < length {
                    return Err(FrameError::Truncated);
                }
                if body.len() > length {
                    return Err(FrameError::Trailing(body.len() - length));
                }
                Ok(body.to_vec())
            }
            CarrierClass::Message => {
                if unit.len() > MAX_FRAME_BYTES {
                    return Err(FrameError::Oversized(unit.len()));
                }
                Ok(unit.to_vec())
            }
            CarrierClass::Text => {
                // Four text characters carry three bytes, so the cap on
                // the decoded frame bounds the text before decoding; verify
                // the exact decoded byte cap as well so 1..2 extra bytes from
                // the ceiling rounding cannot slip through.
                if unit.len() > MAX_FRAME_BYTES.div_ceil(3) * 4 {
                    return Err(FrameError::Oversized(unit.len()));
                }
                let decoded = URL_SAFE_NO_PAD
                    .decode(unit)
                    .map_err(|err| FrameError::Malformed(format!("text armor: {err}")))?;
                if decoded.len() > MAX_FRAME_BYTES {
                    return Err(FrameError::Oversized(decoded.len()));
                }
                Ok(decoded)
            }
            CarrierClass::IdBundle => {
                if unit.len() > MAX_IDBUNDLE_BYTES {
                    return Err(FrameError::OversizedCarrier {
                        length: unit.len(),
                        limit: MAX_IDBUNDLE_BYTES,
                    });
                }
                let archive = id_core::idbundle::IdBundleV1::from_bytes_verified(unit)
                    .map_err(|error| bundle_error("verify", error))?;
                if archive.entries.len() != 1 {
                    return Err(FrameError::Malformed(format!(
                        "IDBUNDLE/1 carrier requires one frame entry, got {}",
                        archive.entries.len()
                    )));
                }
                let entry = &archive.entries[0];
                if entry.name != IDBUNDLE_FRAME_ENTRY
                    || entry.media_type != IDBUNDLE_FRAME_MEDIA_TYPE
                {
                    return Err(FrameError::Malformed(
                        "IDBUNDLE/1 carrier entry name or media type is invalid".to_owned(),
                    ));
                }
                let decoded = FrameV1::decode(&entry.bytes)?;
                if archive.bundle_id != bundle_id(&entry.bytes)
                    || archive.author != sender_text(&decoded.sender)
                {
                    return Err(FrameError::Malformed(
                        "IDBUNDLE/1 carrier metadata does not match its frame".to_owned(),
                    ));
                }
                Ok(entry.bytes.clone())
            }
        }
    }

    fn bundle_id(frame: &[u8]) -> String {
        format!("id-env/v1/{}", blake3::hash(frame).to_hex())
    }

    fn sender_text(sender: &[u8; 32]) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut out = String::with_capacity(64);
        for &byte in sender {
            out.push(char::from(HEX[usize::from(byte >> 4)]));
            out.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
        out
    }

    fn bundle_error(action: &str, error: impl std::fmt::Display) -> FrameError {
        FrameError::Malformed(format!("IDBUNDLE/1 {action}: {error}"))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod idbundle_carrier_tests {
    use super::{FrameV1, carrier};
    use id_core::idbundle::IdBundleV1;
    use proptest::prelude::*;

    fn frame_bytes(payload: Vec<u8>) -> Vec<u8> {
        FrameV1 {
            major: 1,
            minor: 0,
            kind: 2,
            flags: 0,
            sender: [7; 32],
            recipient: Some([9; 32]),
            stream_id: 0,
            sequence: 4,
            timestamp_ms: 1_700_000_000_000,
            extensions: Vec::new(),
            payload,
        }
        .encode()
        .unwrap()
    }

    #[test]
    fn idbundle_carrier_is_a_verified_archive_entry() {
        // Oracle: the verified archive must expose the exact canonical frame
        // bytes, and the carrier decoder must return those same bytes.
        let frame = frame_bytes(b"signed-envelope-vector".to_vec());

        let class = carrier::class_of("idbundle").expect("registered IDBUNDLE carrier");
        let archive_bytes = carrier::wrap(class, &frame).unwrap();
        let archive = IdBundleV1::from_bytes_verified(&archive_bytes).unwrap();

        assert_eq!(archive.entries.len(), 1);
        assert_eq!(archive.entries[0].name, "id-env/1/frame.bin");
        assert_eq!(
            archive.entries[0].media_type,
            "application/vnd.id-env.v1-frame"
        );
        assert_eq!(archive.entries[0].bytes, frame);
        assert_eq!(carrier::unwrap(class, &archive_bytes).unwrap(), frame);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(128))]

        #[test]
        fn idbundle_preserves_every_canonical_frame_payload(payload in proptest::collection::vec(any::<u8>(), 0..2048)) {
            // Oracle: carrier decode is byte-for-byte identity for every generated frame.
            let frame = frame_bytes(payload);
            let class = carrier::class_of("idbundle").expect("registered IDBUNDLE carrier");
            let bundled = carrier::wrap(class, &frame).expect("frame fits IDBUNDLE profile");
            let recovered = carrier::unwrap(class, &bundled).expect("verified frame entry");
            prop_assert_eq!(recovered, frame);
        }
    }

    #[test]
    fn idbundle_rejects_tampered_entry_bytes() {
        let frame = frame_bytes(b"signed-envelope-vector".to_vec());
        let class = carrier::class_of("idbundle").expect("registered IDBUNDLE carrier");
        let archive_bytes = carrier::wrap(class, &frame).unwrap();
        let mut archive = IdBundleV1::from_bytes_verified(&archive_bytes).unwrap();
        archive.entries[0].bytes[0] ^= 0xff;
        let tampered = archive.to_bytes().unwrap();

        assert!(carrier::unwrap(class, &tampered).is_err());
    }

    #[test]
    fn encode_rejects_oversized_payload_and_extensions_before_allocating() {
        let oversized_payload = FrameV1 {
            major: 1,
            minor: 0,
            kind: 2,
            flags: 0,
            sender: [1; 32],
            recipient: None,
            stream_id: 0,
            sequence: 0,
            timestamp_ms: 0,
            extensions: Vec::new(),
            payload: vec![0_u8; super::MAX_FRAME_BYTES + 1],
        };
        assert!(matches!(
            oversized_payload.encode(),
            Err(super::FrameError::Oversized(_))
        ));

        let oversized_ext = FrameV1 {
            major: 1,
            minor: 0,
            kind: 2,
            flags: 0,
            sender: [1; 32],
            recipient: None,
            stream_id: 0,
            sequence: 0,
            timestamp_ms: 0,
            extensions: vec![(1, vec![0_u8; super::MAX_FRAME_BYTES + 1])],
            payload: Vec::new(),
        };
        assert!(matches!(
            oversized_ext.encode(),
            Err(super::FrameError::Oversized(_))
        ));
    }

    #[test]
    fn text_carrier_unwrap_enforces_exact_max_frame_bytes() {
        use base64::Engine as _;
        use base64::engine::general_purpose::URL_SAFE_NO_PAD;

        let over_by_one = vec![0_u8; super::MAX_FRAME_BYTES + 1];
        let encoded = URL_SAFE_NO_PAD.encode(&over_by_one).into_bytes();
        assert_eq!(
            carrier::unwrap(carrier::CarrierClass::Text, &encoded),
            Err(super::FrameError::Oversized(super::MAX_FRAME_BYTES + 1))
        );
    }

    #[test]
    fn idbundle_author_is_canonical_lowercase_hex_sender() {
        let frame = frame_bytes(b"hex-check".to_vec());
        let archive_bytes = carrier::wrap(carrier::CarrierClass::IdBundle, &frame).unwrap();
        let archive = IdBundleV1::from_bytes_verified(&archive_bytes).unwrap();
        assert_eq!(archive.author, "07".repeat(32));
    }

    #[test]
    fn frame_v1_rejects_unknown_fields() {
        let frame = FrameV1::decode(&frame_bytes(b"serde-check".to_vec())).unwrap();
        let mut val = serde_json::to_value(&frame).unwrap();
        val.as_object_mut()
            .unwrap()
            .insert("smuggled".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<FrameV1>(val).is_err());
    }
}
