//! Property-based tests spanning `wire_frame` and `thin_codec`
//! (`id-sync`, Wave 2).

use id_sync::thin_codec::decode_thin_frame;
use id_sync::wire_frame::{FrameError, FrameKind, FrameV1, SCHEMA_MAJOR, carrier};
use proptest::prelude::*;

#[path = "support/property.rs"]
mod property;
use property::failed;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn wire_frame_roundtrip_extensions_and_carrier_wrap(
        kind_idx in 0_u16..7,
        sender in any::<[u8; 32]>(),
        recipient in prop::option::of(any::<[u8; 32]>()),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        ext_kind in 1_u16..=u16::MAX,
        ext_val in prop::collection::vec(any::<u8>(), 0..32),
        payload in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let kind = FrameKind::from_wire(kind_idx).ok_or_else(|| TestCaseError::fail("0..7 are known FrameKind"))?;
        prop_assert_eq!(kind.wire(), kind_idx);

        let frame = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: 0,
            kind: kind.wire(),
            flags: 0,
            sender,
            recipient,
            stream_id,
            sequence,
            timestamp_ms,
            extensions: vec![(ext_kind, ext_val.clone())],
            payload,
        };
        let encoded = frame.encode().map_err(failed("frame encodes"))?;
        let decoded = FrameV1::decode(&encoded).map_err(failed("frame decodes"))?;
        prop_assert_eq!(&decoded, &frame);
        prop_assert_eq!(decoded.endpoint_kind().map_err(failed("known kind"))?, kind);
        prop_assert_eq!(
            decoded.extension(ext_kind).map_err(failed("extension lookup"))?,
            Some(ext_val.as_slice())
        );

        if let Some(class) = carrier::class_of("https-sse") {
            let wrapped = carrier::wrap(class, &encoded).map_err(failed("carrier wraps"))?;
            let unwrapped = carrier::unwrap(class, &wrapped).map_err(failed("carrier unwraps"))?;
            prop_assert_eq!(unwrapped, encoded);
        }

        let mut reserved = frame;
        reserved.extensions.push((0, vec![1, 2]));
        prop_assert!(matches!(reserved.encode(), Err(FrameError::ReservedExtension)));
    }

    #[test]
    fn thin_codec_rejects_oversized_frames_before_parsing(
        extra in 1_usize..256,
        fill in any::<u8>(),
    ) {
        let oversized = vec![fill; 1024 + extra];
        prop_assert!(decode_thin_frame(&oversized).is_err());
    }
}
