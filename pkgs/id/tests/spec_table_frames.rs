//! Spec-derived test table for `id::frames` (Refs #20793, #20785).

use id::frames::{
    BINARY_FRAME_MARKER, Decoded, FrameBuffer, MAX_FRAME_BYTES, encode_frame, mark_binary_frame,
    unmark_binary_frame,
};

#[test]
fn frames_encode_length_prefix_and_ceiling_table() -> Result<(), String> {
    assert_eq!(MAX_FRAME_BYTES, 1024 * 1024);

    let cases: &[(&str, &[u8], [u8; 4])] = &[
        ("empty", b"", [0, 0, 0, 0]),
        ("single_byte", b"x", [0, 0, 0, 1]),
        ("json_object", b"{\"ok\":true}", [0, 0, 0, 11]),
        ("binary_bytes", &[0x00, 0x01, 0xfe, 0xff], [0, 0, 0, 4]),
    ];

    for &(label, payload, expected_prefix) in cases {
        let encoded = encode_frame(payload).map_err(|err| format!("{label}: {err}"))?;
        assert_eq!(&encoded[..4], &expected_prefix, "{label}: length prefix");
        assert_eq!(&encoded[4..], payload, "{label}: payload bytes");
    }

    let max_payload = vec![0x5a_u8; MAX_FRAME_BYTES];
    let encoded_max = encode_frame(&max_payload)
        .map_err(|err| format!("exact MAX_FRAME_BYTES must encode: {err}"))?;
    assert_eq!(encoded_max.len(), 4 + MAX_FRAME_BYTES);
    assert_eq!(&encoded_max[..4], &(MAX_FRAME_BYTES as u32).to_be_bytes());

    let oversized = vec![0x5a_u8; MAX_FRAME_BYTES + 1];
    assert!(encode_frame(&oversized).is_err());
    Ok(())
}

#[test]
fn frames_binary_marker_table() {
    assert_eq!(BINARY_FRAME_MARKER, 0_u8);

    let binary_payloads: &[&[u8]] = &[
        b"",
        b"payload",
        &[0x00, 0x00],
        b"{\"looks_like_json\":true}",
    ];
    for &payload in binary_payloads {
        let marked = mark_binary_frame(payload);
        assert_eq!(marked[0], BINARY_FRAME_MARKER);
        assert_eq!(marked.len(), 1 + payload.len());
        assert_eq!(unmark_binary_frame(&marked), Some(payload));
    }

    let text_or_unmarked: &[&[u8]] = &[b"", b"{}", b"{\"a\":1}", &[0x01, 0x00], &[0xff]];
    for &body in text_or_unmarked {
        assert_eq!(unmark_binary_frame(body), None);
    }
}

#[test]
fn frames_buffer_reassembly_and_oversized_table() -> Result<(), String> {
    let payloads: &[&[u8]] = &[b"", b"a", b"hello world", &[0, 1, 2, 3, 4, 5]];
    let mut wire = Vec::new();
    for &p in payloads {
        wire.extend_from_slice(&encode_frame(p).map_err(|err| format!("encode: {err}"))?);
    }

    for chunk_size in [1_usize, 2, 3, 5, 16, wire.len()] {
        let mut buf = FrameBuffer::default();
        let mut decoded = Vec::new();
        for chunk in wire.chunks(chunk_size) {
            buf.push(chunk);
            while let Some(item) = buf.next_frame() {
                match item {
                    Decoded::Frame(body) => decoded.push(body),
                    Decoded::Oversized => {
                        return Err(format!("unexpected Oversized for chunk_size={chunk_size}"));
                    }
                }
            }
        }
        assert_eq!(buf.buffered(), 0, "chunk_size={chunk_size}: leftover bytes");
        let expected: Vec<Vec<u8>> = payloads.iter().map(|p| p.to_vec()).collect();
        assert_eq!(decoded, expected, "chunk_size={chunk_size}: decoded frames");
    }

    let mut partial = FrameBuffer::default();
    partial.push(&[0, 0, 0]);
    assert_eq!(partial.buffered(), 3);
    assert_eq!(partial.next_frame(), None);
    partial.push(&[2, b'h']);
    assert_eq!(partial.buffered(), 5);
    assert_eq!(partial.next_frame(), None);
    partial.push(b"i");
    assert_eq!(partial.next_frame(), Some(Decoded::Frame(b"hi".to_vec())));
    assert_eq!(partial.buffered(), 0);

    let mut oversized_buf = FrameBuffer::default();
    let too_big = (MAX_FRAME_BYTES as u32 + 1).to_be_bytes();
    oversized_buf.push(&too_big);
    assert_eq!(oversized_buf.next_frame(), Some(Decoded::Oversized));
    Ok(())
}
