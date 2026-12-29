//! Property-based tests for `id_sync::rich_profile` (`Crate Audit 1A`, `Refs #4406`, `Refs #25105`).
//!
//! Covers `InterpolationCadence` 30–60 Hz contract, frame interval bounds, and
//! JSON serde round-trips; `PrefetchHint` count bounds, uniqueness, and
//! identifier hygiene; and `AssetDescriptor` strict `https://` scheme, URL
//! hygiene, byte-length bounds, and MIME validation.

use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, MAX_ASSET_BYTES, MAX_EXTRAPOLATION_MS,
    MAX_JITTER_BUFFER_FRAMES, MAX_PREFETCH_ROOMS, PrefetchHint, RICH_MAX_HZ, RICH_MIN_HZ,
    RichProfileError,
};
use proptest::prelude::*;

fn arb_clean_id() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![b'a'..=b'z', b'0'..=b'9', Just(b'-'), Just(b'_')],
        1..=16,
    )
    .prop_map(|bytes| bytes.into_iter().map(char::from).collect())
}

fn arb_host_label() -> impl Strategy<Value = String> {
    prop::collection::vec(b'a'..=b'z', 2..=10)
        .prop_map(|bytes| bytes.into_iter().map(char::from).collect())
}

proptest! {
    #[test]
    fn interpolation_cadence_valid_bounds_interval_and_serde(
        target_hz in RICH_MIN_HZ..=RICH_MAX_HZ,
        tick_rate_hz in 1_u16..=240_u16,
        max_extrapolation_ms in 0_u16..=MAX_EXTRAPOLATION_MS,
        jitter_buffer_frames in 1_u8..=MAX_JITTER_BUFFER_FRAMES,
    ) {
        let cadence = InterpolationCadence {
            target_hz,
            tick_rate_hz,
            max_extrapolation_ms,
            jitter_buffer_frames,
        };
        prop_assert!(cadence.validate().is_ok());

        let interval = cadence.frame_interval_ms();
        prop_assert!(interval.is_finite());
        prop_assert!((16.0..=34.0).contains(&interval));

        let encoded = match serde_json::to_string(&cadence) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("serialize failed: {err}"))),
        };
        let decoded: InterpolationCadence = match serde_json::from_str(&encoded) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("deserialize failed: {err}"))),
        };
        prop_assert_eq!(decoded, cadence);
    }

    #[test]
    fn interpolation_cadence_rejects_out_of_contract_values(
        low_hz in 0_u16..RICH_MIN_HZ,
        high_hz in (RICH_MAX_HZ + 1)..=500_u16,
        bad_extrap in (MAX_EXTRAPOLATION_MS + 1)..=5_000_u16,
        bad_jitter in (MAX_JITTER_BUFFER_FRAMES + 1)..=u8::MAX,
    ) {
        let base = InterpolationCadence {
            target_hz: 60,
            tick_rate_hz: 30,
            max_extrapolation_ms: 100,
            jitter_buffer_frames: 4,
        };

        let mut c_low = base;
        c_low.target_hz = low_hz;
        prop_assert!(matches!(c_low.validate(), Err(RichProfileError::InvalidCadence(_))));

        let mut c_high = base;
        c_high.target_hz = high_hz;
        prop_assert!(matches!(c_high.validate(), Err(RichProfileError::InvalidCadence(_))));

        let mut c_tick0 = base;
        c_tick0.tick_rate_hz = 0;
        prop_assert!(matches!(c_tick0.validate(), Err(RichProfileError::InvalidCadence(_))));

        let mut c_extrap = base;
        c_extrap.max_extrapolation_ms = bad_extrap;
        prop_assert!(matches!(c_extrap.validate(), Err(RichProfileError::InvalidCadence(_))));

        let mut c_j0 = base;
        c_j0.jitter_buffer_frames = 0;
        prop_assert!(matches!(c_j0.validate(), Err(RichProfileError::InvalidCadence(_))));

        let mut c_jhigh = base;
        c_jhigh.jitter_buffer_frames = bad_jitter;
        prop_assert!(matches!(c_jhigh.validate(), Err(RichProfileError::InvalidCadence(_))));
    }

    #[test]
    fn prefetch_hint_validates_unique_ids_and_rejects_duplicates_or_whitespace(
        room_count in 0_usize..=MAX_PREFETCH_ROOMS,
        cab_count in 0_usize..=8_usize,
        priority in any::<u8>(),
        dup_id in arb_clean_id(),
    ) {
        let room_ids: Vec<String> = (0..room_count).map(|i| format!("room-{i}")).collect();
        let cabinet_ids: Vec<String> = (0..cab_count).map(|i| format!("cab-{i}")).collect();
        let hint = PrefetchHint {
            room_ids,
            cabinet_ids,
            priority,
        };
        prop_assert!(hint.validate().is_ok());

        let encoded = match serde_json::to_string(&hint) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("serialize failed: {err}"))),
        };
        let decoded: PrefetchHint = match serde_json::from_str(&encoded) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("deserialize failed: {err}"))),
        };
        prop_assert_eq!(decoded, hint);

        // Duplicate room ID is rejected.
        let dup_hint = PrefetchHint {
            room_ids: vec![dup_id.clone(), dup_id.clone()],
            cabinet_ids: Vec::new(),
            priority,
        };
        prop_assert!(matches!(
            dup_hint.validate(),
            Err(RichProfileError::InvalidPrefetch(_))
        ));

        // Whitespace in ID is rejected.
        let ws_hint = PrefetchHint {
            room_ids: vec![format!("{dup_id} bad")],
            cabinet_ids: Vec::new(),
            priority,
        };
        prop_assert!(matches!(
            ws_hint.validate(),
            Err(RichProfileError::InvalidPrefetch(_))
        ));

        // Exceeding MAX_PREFETCH_ROOMS is rejected.
        let too_many_rooms = PrefetchHint {
            room_ids: (0..=MAX_PREFETCH_ROOMS).map(|i| format!("r-{i}")).collect(),
            cabinet_ids: Vec::new(),
            priority,
        };
        prop_assert!(matches!(
            too_many_rooms.validate(),
            Err(RichProfileError::InvalidPrefetch(_))
        ));
    }

    #[test]
    fn asset_descriptor_validates_https_mime_and_rejects_unsafe_inputs(
        asset_id in arb_clean_id(),
        host in arb_host_label(),
        path_seg in arb_clean_id(),
        blake3_digest in any::<[u8; 32]>(),
        byte_len in 1_u64..=MAX_ASSET_BYTES,
        immutable in any::<bool>(),
        excess in 1_u64..=10_000_u64,
    ) {
        let desc = AssetDescriptor {
            asset_id,
            blake3_digest,
            url: format!("https://{host}.example.com/assets/{path_seg}.bin"),
            byte_len,
            content_type: "application/octet-stream".to_owned(),
            immutable,
        };
        prop_assert!(desc.validate().is_ok());

        let encoded = match serde_json::to_string(&desc) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("serialize failed: {err}"))),
        };
        let decoded: AssetDescriptor = match serde_json::from_str(&encoded) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("deserialize failed: {err}"))),
        };
        prop_assert_eq!(&decoded, &desc);

        // Non-HTTPS scheme rejected.
        let mut http_desc = desc.clone();
        http_desc.url = format!("http://{host}.example.com/assets/{path_seg}.bin");
        prop_assert!(matches!(http_desc.validate(), Err(RichProfileError::InvalidAsset(_))));

        // Zero byte_len rejected.
        let mut zero_len = desc.clone();
        zero_len.byte_len = 0;
        prop_assert!(matches!(zero_len.validate(), Err(RichProfileError::InvalidAsset(_))));

        // Over-limit byte_len rejected.
        let mut over_len = desc.clone();
        over_len.byte_len = MAX_ASSET_BYTES.saturating_add(excess);
        if over_len.byte_len > MAX_ASSET_BYTES {
            prop_assert!(matches!(over_len.validate(), Err(RichProfileError::InvalidAsset(_))));
        }

        // Percent-encoded NUL in URL rejected.
        let mut pct_nul = desc;
        pct_nul.url = format!("https://{host}.example.com/assets/{path_seg}%00.bin");
        prop_assert!(matches!(pct_nul.validate(), Err(RichProfileError::InvalidAsset(_))));
    }
}
