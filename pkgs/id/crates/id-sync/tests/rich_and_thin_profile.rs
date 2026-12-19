//! Tests for `S3.18` (`rich_profile`) and `S3.16` (`thin_codec`) including
//! pinned cross-crate golden hex vectors shared with `id-hw-shell` and `id-firmware`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::profile_negotiation::{
    InterestScope, NegotiationConfig, ProfileSession, QosTier, SessionRole, SyncState, WireProfile,
};
use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, MAX_PREFETCH_ROOMS, PrefetchHint, RichMessage,
    RichProfileError, RichReplicaEnvelope, decode_rich_frame, encode_rich_frame,
};
use id_sync::thin_codec::{
    ESP32_MAX_FRAME_RAM_STRIP_BYTES, THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_FRAME_BYTES,
    ThinMessage, decode_thin_frame, encode_thin_frame,
};
use proptest::prelude::*;

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

fn negotiate(profile: WireProfile) -> id_sync::profile_negotiation::NegotiatedSession {
    let mut srv = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )
    .unwrap();
    let mut cli = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(profile),
        false,
    )
    .unwrap();
    let hello = cli.start_hello([1; 32], None, 1, [3; 16]).unwrap();
    srv.accept_hello_frame(&hello, [2; 32], None, 2).unwrap().0
}

const THIN_VEC_SUBSCRIBE: &str = "01000200111111111111111111111111111111111111111111111111111111111111111100010180d095ffbc3104200100210100220100230700056c6f6262790b00056c6f6262790102aabb";
const THIN_VEC_CONFIRM: &str = "010002001111111111111111111111111111111111111111111111111111111111111111000102e8d795ffbc3104200100210100220102230700056c6f6262791205056c6f6262790704646f6f72046f70656e";
const THIN_VEC_HEAD: &str = "010002002222222222222222222222222222222222222222222222222222222222222222000103d0df95ffbc3104200100210101220100230700056c6f6262790a04056c6f626279022a00";
const THIN_VEC_STRIP: &str = "010002002222222222222222222222222222222222222222222222222222222222222222000104b8e795ffbc3104200100210102220101230700056c6f6262792e06056c6f62627909001000080220f800f800f800f800f800f800f800f800f800f800f800f800f800f800f800f800";

/// Oracle: cross-crate golden wire vectors for `ThinMessage` inside `FrameV1`.
/// The exact same hex strings are pinned and asserted in
/// `id-hw-shell/src/thin_profile.rs` and `pkgs/id/firmware/src/thin_profile.rs`
/// to prove byte-for-byte identity without requiring a root `Cargo.toml` /
/// `Cargo.lock` edit.
#[test]
fn thin_golden_vectors_match_pinned_cross_crate_hex() {
    let subscribe_msg = ThinMessage::SubscribeRoom {
        room_id: "lobby".to_owned(),
        resume_token: Some(vec![0xAA, 0xBB]),
    };
    let subscribe = encode_thin_frame(
        [0x11; 32],
        1,
        1,
        1_700_000_000_000,
        QosTier::ControlCritical,
        SyncState::Live,
        &subscribe_msg,
    )
    .unwrap();
    let confirm_msg = ThinMessage::ConfirmAct {
        room_id: "lobby".to_owned(),
        correlation_seq: 7,
        form_id: "door".to_owned(),
        action_id: "open".to_owned(),
    };
    let confirm = encode_thin_frame(
        [0x11; 32],
        1,
        2,
        1_700_000_001_000,
        QosTier::ControlCritical,
        SyncState::OfflineAuthored,
        &confirm_msg,
    )
    .unwrap();
    let head_msg = ThinMessage::JournalHead {
        room_id: "lobby".to_owned(),
        epoch: 2,
        head_seq: 42,
        sync_state: SyncState::Live.wire(),
    };
    let head = encode_thin_frame(
        [0x22; 32],
        1,
        3,
        1_700_000_002_000,
        QosTier::StateReliable,
        SyncState::Live,
        &head_msg,
    )
    .unwrap();
    let strip_msg = ThinMessage::DisplayStrip {
        room_id: "lobby".to_owned(),
        frame_id: 9,
        strip_index: 0,
        strip_count: 16,
        y_offset: 0,
        width: 8,
        height: 2,
        rgb565_bytes: vec![0xF8, 0x00].repeat(16),
    };
    let strip = encode_thin_frame(
        [0x22; 32],
        1,
        4,
        1_700_000_003_000,
        QosTier::PresenceBestEffort,
        SyncState::Stale,
        &strip_msg,
    )
    .unwrap();

    for (name, bytes, expected_hex, expected_msg) in [
        ("THIN_VEC_SUBSCRIBE", &subscribe, THIN_VEC_SUBSCRIBE, &subscribe_msg),
        ("THIN_VEC_CONFIRM", &confirm, THIN_VEC_CONFIRM, &confirm_msg),
        ("THIN_VEC_HEAD", &head, THIN_VEC_HEAD, &head_msg),
        ("THIN_VEC_STRIP", &strip, THIN_VEC_STRIP, &strip_msg),
    ] {
        assert!(bytes.len() <= THIN_MAX_FRAME_BYTES, "{name} exceeded limit");
        assert_eq!(hex(bytes), expected_hex, "{name} encoded hex drifted");
        let (_, _, decoded) = decode_thin_frame(bytes).unwrap();
        assert_eq!(&decoded, expected_msg, "{name} decoded message drifted");
    }
    assert_eq!(THIN_MAX_DISPLAY_STRIP_BYTES, 768);
    assert_eq!(ESP32_MAX_FRAME_RAM_STRIP_BYTES, 9_600);

    // Oversized strip (>768 B) rejected before producing wire bytes.
    let err = encode_thin_frame(
        [0x22; 32],
        1,
        5,
        0,
        QosTier::PresenceBestEffort,
        SyncState::Live,
        &ThinMessage::DisplayStrip {
            room_id: "lobby".to_owned(),
            frame_id: 1,
            strip_index: 0,
            strip_count: 1,
            y_offset: 0,
            width: 20,
            height: 20,
            rgb565_bytes: vec![0; 800],
        },
    );
    assert!(err.is_err());

    // Pre-parse >1024 B rejection.
    assert!(decode_thin_frame(&vec![0_u8; THIN_MAX_FRAME_BYTES + 1]).is_err());
}

/// Oracle: `rich_profile` enforces 30–60 Hz interpolation cadence, strict HTTPS-only
/// asset URLs (rejecting http/javascript/data/file/userinfo/BiDi/control/CRLF MIME),
/// bounded prefetch hints, BLAKE3 digest verification, and rejects `Thin`/`Standard`.
#[test]
fn rich_profile_validation_and_negative_cases() {
    let rich = negotiate(WireProfile::Rich);
    let thin = negotiate(WireProfile::Thin);
    let std_sess = negotiate(WireProfile::Standard);

    // Cadence bounds: 29 and 61 rejected; 30 and 60 accepted.
    assert!(
        InterpolationCadence {
            target_hz: 29,
            tick_rate_hz: 20,
            max_extrapolation_ms: 100,
            jitter_buffer_frames: 2
        }
        .validate()
        .is_err()
    );
    assert!(
        InterpolationCadence {
            target_hz: 61,
            tick_rate_hz: 20,
            max_extrapolation_ms: 100,
            jitter_buffer_frames: 2
        }
        .validate()
        .is_err()
    );
    let cadence = InterpolationCadence {
        target_hz: 60,
        tick_rate_hz: 20,
        max_extrapolation_ms: 150,
        jitter_buffer_frames: 3,
    };
    cadence.validate().unwrap();

    let env = RichReplicaEnvelope::new(
        "arcade".to_owned(),
        1,
        0,
        5,
        true,
        SyncState::Live,
        cadence,
        42,
        b"snapshot-bytes".to_vec(),
    )
    .unwrap();
    let msg = RichMessage::Replica(env.clone());

    assert!(matches!(
        encode_rich_frame(
            &thin,
            [1; 32],
            None,
            1,
            1,
            0,
            QosTier::StateReliable,
            SyncState::Live,
            Some(InterestScope::SingleRoom("arcade".to_owned())),
            &msg,
        ),
        Err(RichProfileError::ProfileDisallowed(WireProfile::Thin))
    ));
    assert!(matches!(
        encode_rich_frame(
            &std_sess,
            [1; 32],
            None,
            1,
            1,
            0,
            QosTier::StateReliable,
            SyncState::Live,
            None,
            &msg,
        ),
        Err(RichProfileError::ProfileDisallowed(WireProfile::Standard))
    ));

    let wire = encode_rich_frame(
        &rich,
        [1; 32],
        None,
        1,
        1,
        10,
        QosTier::StateReliable,
        SyncState::Live,
        Some(InterestScope::SingleRoom("arcade".to_owned())),
        &msg,
    )
    .unwrap();
    let (_, _, decoded) = decode_rich_frame(&rich, &wire).unwrap();
    assert_eq!(decoded, msg);

    // Tampered BLAKE3 digest rejected.
    let mut bad_env = env;
    bad_env.payload_blake3[0] ^= 0xFF;
    assert!(bad_env.validate().is_err());

    // Prefetch bounds and dedup.
    let too_many = PrefetchHint {
        room_ids: (0..=MAX_PREFETCH_ROOMS).map(|i| format!("r{i}")).collect(),
        cabinet_ids: vec![],
        priority: 1,
    };
    assert!(too_many.validate().is_err());
    let dup = PrefetchHint {
        room_ids: vec!["a".to_owned(), "a".to_owned()],
        cabinet_ids: vec![],
        priority: 1,
    };
    assert!(dup.validate().is_err());

    // Strict HTTPS asset URL validation.
    let good_asset = AssetDescriptor {
        asset_id: "sprite-atlas".to_owned(),
        blake3_digest: [0x55; 32],
        url: "https://cdn.example.com/assets/atlas-v1.png".to_owned(),
        byte_len: 1024,
        content_type: "image/png".to_owned(),
        immutable: true,
    };
    good_asset.validate().unwrap();

    for bad_url in [
        "http://cdn.example.com/a.png",
        "javascript:alert(1)",
        "data:image/png;base64,AA==",
        "file:///etc/passwd",
        "ftp://cdn.example.com/a.png",
        "https://user:pass@cdn.example.com/a.png",
        "https://cdn.example.com/a\u{202e}png",
        "https://cdn.example.com/has space.png",
        "https:///no-host",
    ] {
        let mut a = good_asset.clone();
        a.url = bad_url.to_owned();
        assert!(a.validate().is_err(), "expected rejection for URL: {bad_url}");
    }
    for bad_mime in ["image/png\r\nX-Inject: 1", "image/png; charset=utf-8", "nope", "a/b/c"] {
        let mut a = good_asset.clone();
        a.content_type = bad_mime.to_owned();
        assert!(a.validate().is_err(), "expected rejection for MIME: {bad_mime}");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Oracle: `RichReplicaEnvelope` encode/decode roundtrip under negotiated `Rich`
    /// session for arbitrary valid cadences (`30..=60` Hz) and payloads.
    #[test]
    fn pbt_rich_replica_roundtrip(
        target_hz in 30_u16..=60,
        tick_rate_hz in 1_u16..=120,
        max_extrapolation_ms in 0_u16..=500,
        jitter_buffer_frames in 1_u8..=16,
        payload in proptest::collection::vec(any::<u8>(), 0..2048),
    ) {
        let rich = negotiate(WireProfile::Rich);
        let env = RichReplicaEnvelope::new(
            "warehouse".to_owned(),
            2,
            10,
            11,
            false,
            SyncState::Live,
            InterpolationCadence {
                target_hz,
                tick_rate_hz,
                max_extrapolation_ms,
                jitter_buffer_frames,
            },
            7,
            payload,
        ).unwrap();
        let msg = RichMessage::Replica(env);
        let bytes = encode_rich_frame(&rich, [5; 32], None, 1, 2, 3, QosTier::StateReliable, SyncState::Live, None, &msg).unwrap();
        let (_, _, out) = decode_rich_frame(&rich, &bytes).unwrap();
        prop_assert_eq!(out, msg);
    }
}
