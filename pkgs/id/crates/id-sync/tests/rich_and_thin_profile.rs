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
        (
            "THIN_VEC_SUBSCRIBE",
            &subscribe,
            THIN_VEC_SUBSCRIBE,
            &subscribe_msg,
        ),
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
        assert!(
            a.validate().is_err(),
            "expected rejection for URL: {bad_url}"
        );
    }
    for bad_mime in [
        "image/png\r\nX-Inject: 1",
        "image/png; charset=utf-8",
        "nope",
        "a/b/c",
    ] {
        let mut a = good_asset.clone();
        a.content_type = bad_mime.to_owned();
        assert!(
            a.validate().is_err(),
            "expected rejection for MIME: {bad_mime}"
        );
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

/// Oracle: closes RICH-URL smuggling vectors, flags!=0, missing CAP_* bits,
/// thin_codec TLV allowlist/order/total-byte limits, zero-dimension strip, and
/// BiDi/ZWSP/BOM identifiers.
#[test]
fn rich_and_thin_r2_regression_guards() {
    use id_sync::profile_negotiation::{
        CAP_PREFETCH_HINTS, EXT_CHUNK_META, EXT_INTEREST_SCOPE, EXT_QOS_TIER, EXT_SYNC_STATE,
        EXT_WIRE_PROFILE,
    };
    use id_sync::wire_frame::{FLAG_COMPRESSED, FrameKind, FrameV1, SCHEMA_MAJOR};

    let good_asset = AssetDescriptor {
        asset_id: "asset-ok".to_owned(),
        blake3_digest: [0x55; 32],
        url: "https://cdn.example.com/assets/ok.png".to_owned(),
        byte_len: 128,
        content_type: "image/png".to_owned(),
        immutable: true,
    };
    for smuggled in [
        "https://[::1]:+443/a.png",
        "https://evil.com\\cdn.example.com/a.png",
        "https://cdn.example.com/a\\b.png",
        "https://cdn.example.com/a\u{061c}.png",
        "https://cdn.example.com/a\u{200b}.png",
        "https://cdn.example.com/a\u{200c}.png",
        "https://cdn.example.com/a\u{200d}.png",
        "https://cdn.example.com/a\u{feff}.png",
        "https://cdn.example.com/a%0d%0aX-Inject:1",
        "https://cdn.example.com/a%0DX-Inject:1",
        "https://cdn.example.com/a%00.png",
        "https://%61%62%63.example.com/a.png",
    ] {
        let mut a = good_asset.clone();
        a.url = smuggled.to_owned();
        assert!(
            a.validate().is_err(),
            "expected URL rejection for {smuggled:?}"
        );
    }

    // Rich decode rejects flags != 0.
    let rich = negotiate(WireProfile::Rich);
    let msg = RichMessage::Asset(good_asset.clone());
    let encoded = encode_rich_frame(
        &rich,
        [1; 32],
        None,
        1,
        1,
        1,
        QosTier::StateReliable,
        SyncState::Live,
        None,
        &msg,
    )
    .unwrap();
    let mut bad_flags = FrameV1::decode(&encoded).unwrap();
    bad_flags.flags = FLAG_COMPRESSED;
    assert!(matches!(
        decode_rich_frame(&rich, &bad_flags.encode().unwrap()),
        Err(RichProfileError::InvalidReplica(_))
    ));

    // Rich encode rejects message whose CAP_* bit was not negotiated.
    let mut cfg = NegotiationConfig::for_profile(WireProfile::Rich);
    cfg.capabilities &= !CAP_PREFETCH_HINTS;
    let mut cli_no_prefetch = ProfileSession::new(SessionRole::Initiator, cfg, false).unwrap();
    let mut srv = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )
    .unwrap();
    let hello = cli_no_prefetch
        .start_hello([1; 32], None, 1, [0x44; 16])
        .unwrap();
    let (no_prefetch_sess, _) = srv.accept_hello_frame(&hello, [2; 32], None, 2).unwrap();
    assert!(
        encode_rich_frame(
            &no_prefetch_sess,
            [1; 32],
            None,
            1,
            1,
            1,
            QosTier::StateReliable,
            SyncState::Live,
            None,
            &RichMessage::Prefetch(PrefetchHint {
                room_ids: vec!["lobby".to_owned()],
                cabinet_ids: vec![],
                priority: 1,
            }),
        )
        .is_err()
    );

    // thin_codec rejects zero-dim/empty DisplayStrip.
    for (w, h, bytes) in [(0, 0, vec![]), (0, 2, vec![])] {
        assert!(
            encode_thin_frame(
                [1; 32],
                1,
                1,
                1,
                QosTier::PresenceBestEffort,
                SyncState::Live,
                &ThinMessage::DisplayStrip {
                    room_id: "lobby".to_owned(),
                    frame_id: 1,
                    strip_index: 0,
                    strip_count: 1,
                    y_offset: 0,
                    width: w,
                    height: h,
                    rgb565_bytes: bytes,
                },
            )
            .is_err()
        );
    }

    // thin_codec rejects BiDi, ZWSP, BOM, and control chars in room_id, form_id, action_id.
    for ch in [
        '\x07', '\u{061c}', '\u{200b}', '\u{200e}', '\u{200f}', '\u{202e}', '\u{2066}', '\u{2069}',
        '\u{feff}',
    ] {
        let bad = format!("x{ch}y");
        assert!(
            encode_thin_frame(
                [1; 32],
                1,
                1,
                1,
                QosTier::ControlCritical,
                SyncState::Live,
                &ThinMessage::ConfirmAct {
                    room_id: bad.clone(),
                    correlation_seq: 1,
                    form_id: "f".to_owned(),
                    action_id: "a".to_owned(),
                },
            )
            .is_err()
        );
        assert!(
            encode_thin_frame(
                [1; 32],
                1,
                1,
                1,
                QosTier::ControlCritical,
                SyncState::Live,
                &ThinMessage::ConfirmAct {
                    room_id: "lobby".to_owned(),
                    correlation_seq: 1,
                    form_id: bad.clone(),
                    action_id: "a".to_owned(),
                },
            )
            .is_err()
        );
        assert!(
            encode_thin_frame(
                [1; 32],
                1,
                1,
                1,
                QosTier::ControlCritical,
                SyncState::Live,
                &ThinMessage::ConfirmAct {
                    room_id: "lobby".to_owned(),
                    correlation_seq: 1,
                    form_id: "f".to_owned(),
                    action_id: bad,
                },
            )
            .is_err()
        );
    }

    // thin_codec::decode_thin_frame rejects 0x0024, unknown 0x0099, and unsorted TLVs.
    let base_thin = encode_thin_frame(
        [1; 32],
        1,
        1,
        1,
        QosTier::ControlCritical,
        SyncState::Live,
        &ThinMessage::UnsubscribeRoom {
            room_id: "lobby".to_owned(),
        },
    )
    .unwrap();
    for extra_key in [EXT_CHUNK_META, 0x0099] {
        let mut f = FrameV1::decode(&base_thin).unwrap();
        f.extensions.push((extra_key, vec![1]));
        assert!(decode_thin_frame(&f.encode().unwrap()).is_err());
    }
    let mut unsorted = FrameV1::decode(&base_thin).unwrap();
    unsorted.extensions.swap(0, 1);
    assert!(decode_thin_frame(&unsorted.encode().unwrap()).is_err());

    // Sanity check TLV order constants match WireProfile::Thin requirements.
    let f_ok = FrameV1 {
        major: SCHEMA_MAJOR,
        minor: 0,
        kind: FrameKind::Direct.wire(),
        flags: 0,
        sender: [1; 32],
        recipient: None,
        stream_id: 1,
        sequence: 1,
        timestamp_ms: 1,
        extensions: vec![
            (EXT_WIRE_PROFILE, vec![0]),
            (EXT_QOS_TIER, vec![0]),
            (EXT_SYNC_STATE, vec![0]),
            (EXT_INTEREST_SCOPE, vec![0, 5, b'l', b'o', b'b', b'b', b'y']),
        ],
        payload: postcard::to_allocvec(&ThinMessage::UnsubscribeRoom {
            room_id: "lobby".to_owned(),
        })
        .unwrap(),
    };
    assert!(decode_thin_frame(&f_ok.encode().unwrap()).is_ok());
}

/// Oracle: `rich_profile` URL validator rejects invalid IPv6 literals, leading-zero
/// ports, dot-only/leading-dot/empty-label hosts, soft-hyphen (`U+00AD`), word-joiner
/// (`U+2060`), ZWNJ/ZWJ (`U+200C`/`U+200D`), and single/multi-encoded CR/LF/NUL
/// (`%250d`, `%250a`, `%2500`, `%25250d`), while accepting valid IPv6 and FQDN URLs.
#[test]
fn oracle_rich_url_and_id_r2_residual_hardening() {
    let base = AssetDescriptor {
        asset_id: "asset-ok".to_owned(),
        blake3_digest: [0x55; 32],
        url: "https://cdn.example.com/assets/ok.png".to_owned(),
        byte_len: 128,
        content_type: "image/png".to_owned(),
        immutable: true,
    };

    for valid_url in [
        "https://cdn.example.com/a.png",
        "https://cdn.example.com:443/a.png",
        "https://[::1]/a.png",
        "https://[::1]:8443/a.png",
        "https://[2001:db8::1]/a.png",
        "https://[::ffff:192.0.2.1]:443/a.png",
        "https://cdn.example.com/a%2520b.png",
    ] {
        let mut a = base.clone();
        a.url = valid_url.to_owned();
        assert!(a.validate().is_ok(), "expected valid URL: {valid_url}");
    }

    for rejected_url in [
        // Invalid IPv6 literals
        "https://[]/a.png",
        "https://[not-ipv6]/a.png",
        "https://[1.2.3.4]/a.png",
        "https://[2001:db8::1::2]/a.png",
        "https://[::1]extra/a.png",
        // Leading-zero ports (both non-IPv6 and IPv6)
        "https://cdn.example.com:0/a.png",
        "https://cdn.example.com:00/a.png",
        "https://cdn.example.com:0443/a.png",
        "https://cdn.example.com:0080/a.png",
        "https://[::1]:0443/a.png",
        "https://[::1]:0/a.png",
        // Dot-only, leading-dot, empty-label hosts
        "https://./a",
        "https://../a",
        "https://.../a",
        "https://.:443/a",
        "https://.example.com/a",
        "https://a..b.example.com/a",
        // Invisible characters: soft-hyphen, word-joiner, ZWNJ, ZWJ
        "https://cdn.example.com/a\u{00ad}b.png",
        "https://cdn.example.com/a\u{2060}b.png",
        "https://cdn.example.com/a\u{200c}b.png",
        "https://cdn.example.com/a\u{200d}b.png",
        // Double and triple percent-encoded CR/LF/NUL (mixed case)
        "https://cdn.example.com/a%250db",
        "https://cdn.example.com/a%250Db",
        "https://cdn.example.com/a%250ab",
        "https://cdn.example.com/a%250Ab",
        "https://cdn.example.com/a%2500b",
        "https://cdn.example.com/a%25250db",
        "https://cdn.example.com/a%25250ab",
    ] {
        let mut a = base.clone();
        a.url = rejected_url.to_owned();
        assert!(
            a.validate().is_err(),
            "expected URL rejection for {rejected_url:?}"
        );
    }

    // Also forbidden in asset_id, PrefetchHint IDs, and thin_codec labels/room_ids.
    for ch in ['\u{00ad}', '\u{200c}', '\u{200d}', '\u{2060}'] {
        let bad = format!("id{ch}x");
        let mut a = base.clone();
        a.asset_id = bad.clone();
        assert!(a.validate().is_err(), "asset_id allowed {ch:?}");
        assert!(
            PrefetchHint {
                room_ids: vec![bad.clone()],
                cabinet_ids: vec![],
                priority: 1,
            }
            .validate()
            .is_err(),
            "prefetch room_id allowed {ch:?}"
        );
        assert!(
            encode_thin_frame(
                [1; 32],
                1,
                1,
                1,
                QosTier::ControlCritical,
                SyncState::Live,
                &ThinMessage::ConfirmAct {
                    room_id: "lobby".to_owned(),
                    correlation_seq: 1,
                    form_id: bad,
                    action_id: "a".to_owned(),
                },
            )
            .is_err(),
            "thin_codec label allowed {ch:?}"
        );
    }
}

/// Oracle: `id-sync::thin_codec::decode_thin_frame` matches `id-hw-shell` strictness
/// by rejecting `minor != 0` and payload/TLV `sync_state` mismatches on `JournalHead`
/// and `PresenceDelta`.
#[test]
fn oracle_thin_codec_matches_hw_shell_strictness() {
    use id_sync::wire_frame::FrameV1;

    let head = encode_thin_frame(
        [1; 32],
        1,
        1,
        1,
        QosTier::StateReliable,
        SyncState::Live,
        &ThinMessage::JournalHead {
            room_id: "lobby".to_owned(),
            epoch: 1,
            head_seq: 5,
            sync_state: SyncState::Live.wire(),
        },
    )
    .unwrap();
    let mut bad_minor = FrameV1::decode(&head).unwrap();
    bad_minor.minor = 1;
    assert!(
        decode_thin_frame(&bad_minor.encode().unwrap()).is_err(),
        "thin_codec must reject schema minor != 0"
    );

    let mismatched_head = encode_thin_frame(
        [1; 32],
        1,
        2,
        2,
        QosTier::StateReliable,
        SyncState::Live,
        &ThinMessage::JournalHead {
            room_id: "lobby".to_owned(),
            epoch: 1,
            head_seq: 6,
            sync_state: SyncState::Stale.wire(),
        },
    )
    .unwrap();
    assert!(
        decode_thin_frame(&mismatched_head).is_err(),
        "thin_codec must reject JournalHead sync_state mismatch"
    );

    let mismatched_delta = encode_thin_frame(
        [1; 32],
        1,
        3,
        3,
        QosTier::StateReliable,
        SyncState::Live,
        &ThinMessage::PresenceDelta {
            room_id: "lobby".to_owned(),
            epoch: 1,
            seq: 7,
            joined: vec![],
            left: vec![],
            sync_state: SyncState::OfflineAuthored.wire(),
        },
    )
    .unwrap();
    assert!(
        decode_thin_frame(&mismatched_delta).is_err(),
        "thin_codec must reject PresenceDelta sync_state mismatch"
    );
}
