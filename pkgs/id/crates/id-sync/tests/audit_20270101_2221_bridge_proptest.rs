//! Property-based tests for `id_sync::bridge` batch codec and hash contracts.

use std::collections::BTreeSet;

use id_sync::bridge::{
    BridgeLimits, TAG_ACK, TAG_AUTH, TAG_BATCH, TAG_CHALLENGE, TAG_DONE, TAG_ERROR, TAG_HEADS,
    TAG_HELLO, TAG_HELLO_PAGED, TAG_RANGE, TAG_RESUME, TAG_RESUME_PAGED, TAG_RESUMED, TAG_TOKEN,
    TAG_WANT, TAG_WANT_END, body_hash_hex, decode_batch, encode_batch,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn batch_encode_decode_roundtrips_within_limits(
        events in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..128), 0..16),
    ) {
        let encoded = encode_batch(&events);
        let limits = BridgeLimits {
            max_event_bytes: 256,
            max_batch_events: 32,
            max_batch_bytes: 16 * 1024,
            max_want_ids: 64,
        };
        let decoded = decode_batch(&encoded, &limits);
        prop_assert!(decoded.is_ok());
        prop_assert_eq!(decoded.ok(), Some(events));
    }

    #[test]
    fn decode_batch_rejects_truncated_encoded_buffer(
        events in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 1..32), 1..6),
        cut in 1usize..64,
    ) {
        let encoded = encode_batch(&events);
        let keep = encoded.len().saturating_sub(cut);
        let truncated = encoded.get(..keep).unwrap_or_default();
        let limits = BridgeLimits::default();
        prop_assert!(decode_batch(truncated, &limits).is_err());
    }

    #[test]
    fn decode_batch_enforces_max_batch_events(
        count in 1usize..12,
    ) {
        let events: Vec<Vec<u8>> = (0..count).map(|i| vec![u8::try_from(i).unwrap_or(0)]).collect();
        let encoded = encode_batch(&events);
        let limits = BridgeLimits {
            max_event_bytes: 64,
            max_batch_events: count.saturating_sub(1),
            max_batch_bytes: 4096,
            max_want_ids: 16,
        };
        prop_assert!(decode_batch(&encoded, &limits).is_err());
    }

    #[test]
    fn body_hash_hex_is_deterministic_64_lowercase_hex(
        body in proptest::collection::vec(any::<u8>(), 0..512),
    ) {
        let h1 = body_hash_hex(&body);
        let h2 = body_hash_hex(&body);
        prop_assert_eq!(&h1, &h2);
        prop_assert_eq!(h1.len(), 64);
        prop_assert!(h1.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
    }
}

#[test]
fn bridge_frame_tags_are_pairwise_distinct() {
    let tags = [
        TAG_CHALLENGE,
        TAG_AUTH,
        TAG_HELLO,
        TAG_RANGE,
        TAG_WANT,
        TAG_BATCH,
        TAG_DONE,
        TAG_RESUME,
        TAG_RESUMED,
        TAG_TOKEN,
        TAG_ACK,
        TAG_WANT_END,
        TAG_HELLO_PAGED,
        TAG_RESUME_PAGED,
        TAG_HEADS,
        TAG_ERROR,
    ];
    let unique: BTreeSet<u8> = tags.into_iter().collect();
    assert_eq!(unique.len(), tags.len());
}
