#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Additive integration tests for `id-wire` varint encoding, exact room/label
//! boundary lengths, DisplayStrip bounds, and ThinQos/ThinSyncState coverage
//! (Refs #27689).
//!
//! ABI drift-audit scope (Run 231, 2026-12-31T20:18:27Z):
//! Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` at `15a61b64e1b3`.
//! This file is a pure Rust `id-wire` varint and thin-frame integration test suite with no FFI exports,
//! host shims, or Roc platform bindings; zero ABI drift found (Refs #20792, Refs #20785).

use id_wire::{
    THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_LABEL_BYTES, THIN_MAX_PRESENCE_ITEMS,
    THIN_MAX_ROOM_ID_BYTES, ThinMessage, ThinQos, ThinSyncState, ThinWireError, decode_thin_frame,
    push_varint, validate_label, validate_message, validate_room_id,
};

#[test]
fn room_id_and_label_accept_exact_max_bytes_and_reject_one_over() {
    let exact_room = "r".repeat(THIN_MAX_ROOM_ID_BYTES);
    let over_room = "r".repeat(THIN_MAX_ROOM_ID_BYTES + 1);
    assert!(validate_room_id(&exact_room).is_ok());
    assert!(validate_room_id(&over_room).is_err());

    let exact_label = "L".repeat(THIN_MAX_LABEL_BYTES);
    let over_label = "L".repeat(THIN_MAX_LABEL_BYTES + 1);
    assert!(validate_label(&exact_label).is_ok());
    assert!(validate_label(&over_label).is_err());
}

#[test]
fn snapshot_join_and_display_strip_enforce_exact_mcu_bounds() {
    let exact_presence = ThinMessage::SnapshotJoin {
        room_id: "lobby-0952z".to_owned(),
        epoch: 7,
        head_seq: 42,
        presence: (0..THIN_MAX_PRESENCE_ITEMS)
            .map(|i| format!("peer-{i}"))
            .collect(),
        resume_token: vec![0xAA, 0xBB],
    };
    assert!(validate_message(&exact_presence).is_ok());

    let over_strip = ThinMessage::DisplayStrip {
        room_id: "lobby-0952z".to_owned(),
        frame_id: 9,
        strip_index: 0,
        strip_count: 1,
        y_offset: 0,
        width: 1,
        height: 1,
        rgb565_bytes: vec![0u8; THIN_MAX_DISPLAY_STRIP_BYTES + 1],
    };
    assert_eq!(
        validate_message(&over_strip),
        Err(ThinWireError::Oversized(THIN_MAX_DISPLAY_STRIP_BYTES + 1))
    );
}

#[test]
fn push_varint_and_empty_frame_decode_behave_predictably() {
    let mut buf = Vec::new();
    push_varint(0, &mut buf);
    assert_eq!(buf, vec![0]);

    buf.clear();
    push_varint(127, &mut buf);
    assert_eq!(buf, vec![127]);

    buf.clear();
    push_varint(128, &mut buf);
    assert_eq!(buf.len(), 2);

    assert!(decode_thin_frame(&[]).is_err());
    assert_eq!(ThinQos::from_wire(0), Some(ThinQos::ControlCritical));
    assert_eq!(ThinSyncState::from_wire(0), Some(ThinSyncState::Live));
}
