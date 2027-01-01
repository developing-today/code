//! Property-based tests for `id_sync::server_profile` (`ChunkHeader` canonical
//! codec, `chunk_payload` sizing/BLAKE3/sequence invariants, and profile gating).

use id_sync::profile_negotiation::{
    NegotiatedSession, NegotiationConfig, NegotiationError, ProfileSession, SessionRole,
    WireProfile,
};
use id_sync::server_profile::{
    ChunkHeader, MAX_ALLOWED_CHUNK_BYTES, ServerProfileError, chunk_payload,
};
use id_sync::wire_frame::{FLAG_FRAGMENTED, MAX_FRAME_BYTES};
use proptest::prelude::*;

fn negotiate_session(profile: WireProfile) -> Result<NegotiatedSession, NegotiationError> {
    let mut client = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(profile),
        false,
    )?;
    let mut server = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )?;
    let hello = client.start_hello([1u8; 32], None, 1_000, [9u8; 16])?;
    let (_server_session, accept) = server.accept_hello_frame(&hello, [2u8; 32], None, 1_001)?;
    client.handle_response_frame(&accept)
}

fn arb_chunk_header() -> impl Strategy<Value = ChunkHeader> {
    (
        any::<u64>(),
        any::<u32>(),
        1u32..=10_000u32,
        1u64..=100_000_000u64,
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
    )
        .prop_map(
            |(stream_id, raw_idx, total_chunks, total_bytes, full_blake3, chunk_blake3)| {
                ChunkHeader {
                    stream_id,
                    chunk_index: raw_idx % total_chunks,
                    total_chunks,
                    total_bytes,
                    full_blake3,
                    chunk_blake3,
                }
            },
        )
}

#[test]
fn chunk_payload_rejects_empty_and_out_of_range_sizes() -> Result<(), Box<dyn std::error::Error>> {
    let session = negotiate_session(WireProfile::Server)?;
    assert!(matches!(
        chunk_payload(&session, [1u8; 32], None, 1, 0, 1_000, &[], 1024),
        Err(ServerProfileError::InvalidChunkConfig(_))
    ));
    assert!(matches!(
        chunk_payload(&session, [1u8; 32], None, 1, 0, 1_000, &[42u8; 8], 0),
        Err(ServerProfileError::InvalidChunkConfig(_))
    ));
    assert!(matches!(
        chunk_payload(
            &session,
            [1u8; 32],
            None,
            1,
            0,
            1_000,
            &[42u8; 8],
            MAX_ALLOWED_CHUNK_BYTES + 1,
        ),
        Err(ServerProfileError::InvalidChunkConfig(_))
    ));
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn chunk_header_canonical_roundtrip_and_trailing_rejection(
        header in arb_chunk_header(),
        extra in any::<u8>(),
    ) {
        let encoded = header
            .encode_canonical()
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;
        let decoded = ChunkHeader::decode_canonical(&encoded)
            .map_err(|err| TestCaseError::fail(format!("decode failed: {err}")))?;
        prop_assert_eq!(&decoded, &header);

        let mut with_trailing = encoded;
        with_trailing.push(extra);
        prop_assert!(matches!(
            ChunkHeader::decode_canonical(&with_trailing),
            Err(ServerProfileError::InvalidChunkHeader(_))
        ));
    }

    #[test]
    fn chunk_payload_preserves_bytes_sequences_and_frame_caps(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        start_seq in 0u64..1_000_000u64,
        timestamp_ms in any::<u64>(),
        data in prop::collection::vec(any::<u8>(), 1..=8_192),
        max_chunk in 64usize..=1_024usize,
    ) {
        let session = negotiate_session(WireProfile::Server)
            .map_err(|err| TestCaseError::fail(format!("negotiate failed: {err}")))?;
        let frames = chunk_payload(
            &session,
            sender,
            None,
            stream_id,
            start_seq,
            timestamp_ms,
            &data,
            max_chunk,
        )
        .map_err(|err| TestCaseError::fail(format!("chunk_payload failed: {err}")))?;

        prop_assert!(!frames.is_empty());
        let session_cap = session.max_frame_bytes().min(MAX_FRAME_BYTES);
        let mut reassembled = Vec::with_capacity(data.len());
        let expected_full_hash = *blake3::hash(&data).as_bytes();

        for (idx, frame) in frames.iter().enumerate() {
            prop_assert_eq!(frame.flags, FLAG_FRAGMENTED);
            prop_assert_eq!(frame.sender, sender);
            prop_assert_eq!(frame.stream_id, stream_id);
            prop_assert_eq!(
                frame.sequence,
                start_seq.saturating_add(u64::try_from(idx).unwrap_or(0))
            );
            let encoded = frame
                .encode()
                .map_err(|err| TestCaseError::fail(format!("frame encode failed: {err}")))?;
            prop_assert!(encoded.len() <= session_cap);
            reassembled.extend_from_slice(&frame.payload);

            // Verify ChunkHeader TLV is present and matches slice/full BLAKE3.
            let chunk_tlv = frame
                .extensions
                .iter()
                .find(|(tag, _)| *tag == id_sync::profile_negotiation::EXT_CHUNK_META)
                .map(|(_, val)| val.as_slice())
                .ok_or_else(|| TestCaseError::fail("missing EXT_CHUNK_META TLV"))?;
            let hdr = ChunkHeader::decode_canonical(chunk_tlv)
                .map_err(|err| TestCaseError::fail(format!("header decode failed: {err}")))?;
            prop_assert_eq!(hdr.stream_id, stream_id);
            prop_assert_eq!(hdr.chunk_index, u32::try_from(idx).unwrap_or(u32::MAX));
            prop_assert_eq!(hdr.total_chunks, u32::try_from(frames.len()).unwrap_or(u32::MAX));
            prop_assert_eq!(hdr.total_bytes, u64::try_from(data.len()).unwrap_or(u64::MAX));
            prop_assert_eq!(hdr.full_blake3, expected_full_hash);
            prop_assert_eq!(hdr.chunk_blake3, *blake3::hash(&frame.payload).as_bytes());
        }

        prop_assert_eq!(reassembled, data);
    }

    #[test]
    fn chunk_payload_disallows_thin_profile(
        data in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let thin = negotiate_session(WireProfile::Thin)
            .map_err(|err| TestCaseError::fail(format!("thin negotiate failed: {err}")))?;
        let res = chunk_payload(&thin, [1u8; 32], None, 1, 0, 1_000, &data, 256);
        prop_assert!(matches!(
            res,
            Err(ServerProfileError::ProfileDisallowed(WireProfile::Thin))
        ));
    }
}
