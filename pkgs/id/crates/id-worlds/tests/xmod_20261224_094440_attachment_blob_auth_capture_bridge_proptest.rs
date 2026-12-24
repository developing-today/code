//! Cross-module property-based tests for `attachment_dispatch`,
//! `world_blob_authorization`, and `capture_bridge` (`id-worlds` audit batch
//! `20261224-094440`).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_attach::{EntityRecord, LibraryOffer, LibraryVersion};
use id_worlds::attachment_dispatch::{AttachmentDispatch, InvocationRefusal};
use id_worlds::capture_bridge::{
    CAPTURE_SEGMENT_CODEC, CAPTURE_SEGMENT_MEDIA_TYPE, CAPTURE_SEGMENT_SCHEMA, CaptureConfig,
    CaptureError, CaptureRing, MAX_FRAME_BYTES, MAX_SEGMENT_BODY_BYTES, MAX_SEGMENT_FRAMES,
    MAX_VERIFY_BATCH_SEGMENTS, ReplayCursor, advance_state,
};
use id_worlds::world_blob_authorization::WorldBlobAccessDenied;
use proptest::prelude::*;

fn cap_set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `AttachmentDispatch` isolates staged attach/detach mutations behind explicit
    /// `begin_tick` boundaries: an attach is invisible until the next tick, and a
    /// staged detach never revokes an active snapshot or current-tick invocation.
    #[test]
    fn prop_attachment_dispatch_tick_boundary_isolation(
        entity_suffix in "[a-z0-9]{1,12}",
        lib_suffix in "[a-z0-9]{1,12}",
        major in 1u64..=9u64,
        minor in 0u64..=9u64,
        patch in 0u64..=9u64,
    ) {
        let entity_id = format!("entity-{entity_suffix}");
        let lib_id = format!("lib-{lib_suffix}");
        let ver_str = format!("{major}.{minor}.{patch}");
        let version = LibraryVersion::parse(&ver_str)
            .map_err(|err| TestCaseError::fail(format!("version parse failed: {err}")))?;

        let mut attach_capable = BTreeMap::new();
        attach_capable.insert("widget".to_owned(), cap_set(&["author-a"]));
        let mut dispatch = AttachmentDispatch::new(
            cap_set(&["chat.say", "records.read"]),
            attach_capable,
        );
        dispatch.register_entity(EntityRecord {
            entity_id: entity_id.clone(),
            class: "widget".to_owned(),
            owner: "owner-1".to_owned(),
            held_caps: cap_set(&["chat.say", "records.read"]),
        });

        let offer = LibraryOffer {
            library_id: lib_id.clone(),
            version: version.clone(),
            requirements: cap_set(&["chat.say"]),
            declares_migration: false,
        };

        // Stage attach: invisible until tick boundary.
        dispatch
            .attach("owner-1", &entity_id, offer)
            .map_err(|err| TestCaseError::fail(format!("attach failed: {err}")))?;
        prop_assert!(!dispatch.is_attached(&entity_id, &lib_id));
        prop_assert!(dispatch.resolve(&entity_id, &lib_id).is_none());
        prop_assert_eq!(
            dispatch.resolve_invocation(&entity_id, &lib_id),
            Err(InvocationRefusal::NotAttached {
                entity_id: entity_id.clone(),
                library_id: lib_id.clone(),
            })
        );

        // Apply tick boundary: attachment becomes resolvable.
        dispatch.begin_tick();
        prop_assert!(dispatch.is_attached(&entity_id, &lib_id));
        let active = dispatch
            .resolve_invocation(&entity_id, &lib_id)
            .map_err(|err| TestCaseError::fail(format!("resolve_invocation failed: {err}")))?;
        prop_assert_eq!(&active.version, &version);

        // Stage detach mid-tick: current tick and cloned snapshot stay intact.
        let in_flight_snapshot = dispatch.snapshot().clone();
        dispatch
            .detach("owner-1", &entity_id, &lib_id)
            .map_err(|err| TestCaseError::fail(format!("detach failed: {err}")))?;
        prop_assert!(dispatch.is_attached(&entity_id, &lib_id));
        prop_assert!(dispatch.resolve_invocation(&entity_id, &lib_id).is_ok());

        // Next tick applies the detach; the earlier in-flight snapshot is untouched.
        dispatch.begin_tick();
        prop_assert!(!dispatch.is_attached(&entity_id, &lib_id));
        prop_assert!(dispatch.resolve_invocation(&entity_id, &lib_id).is_err());
        prop_assert!(in_flight_snapshot.resolve(&entity_id, &lib_id).is_some());
    }

    /// `WorldBlobAccessDenied` preserves its uniform opaque refusal message and
    /// value semantics so callers cannot distinguish refusal causes.
    #[test]
    fn prop_world_blob_access_denied_opaque_contract(_seed in any::<u64>()) {
        let denied_a = WorldBlobAccessDenied;
        let denied_b = denied_a;
        prop_assert_eq!(denied_a, denied_b);
        prop_assert_eq!(format!("{denied_a}"), "world blob access denied");
    }

    /// `advance_state` is deterministic and domain-separated across sequence numbers
    /// and payloads; `ReplayCursor::resume` preserves exact sequence and state.
    #[test]
    fn prop_capture_advance_state_and_replay_cursor_invariants(
        anchor in prop::array::uniform32(any::<u8>()),
        seq in 1u64..=1_000_000u64,
        frame_a in prop::collection::vec(any::<u8>(), 0..=128),
        frame_b in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        prop_assert_eq!(CAPTURE_SEGMENT_SCHEMA, "id.capture.segment/v1");
        prop_assert_eq!(CAPTURE_SEGMENT_MEDIA_TYPE, "application/vnd.id.capture-segment");
        prop_assert_eq!(CAPTURE_SEGMENT_CODEC, "zlib");
        prop_assert!(MAX_FRAME_BYTES >= 1024);
        prop_assert!(MAX_SEGMENT_FRAMES > 0);
        prop_assert!(MAX_SEGMENT_BODY_BYTES > 0);
        prop_assert!(MAX_VERIFY_BATCH_SEGMENTS > 0);

        let next_a1 = advance_state(&anchor, seq, &frame_a);
        let next_a2 = advance_state(&anchor, seq, &frame_a);
        prop_assert_eq!(next_a1, next_a2);

        let next_seq_shifted = advance_state(&anchor, seq.saturating_add(1), &frame_a);
        prop_assert_ne!(next_a1, next_seq_shifted);

        if frame_a != frame_b {
            let next_b = advance_state(&anchor, seq, &frame_b);
            prop_assert_ne!(next_a1, next_b);
        }

        let cursor = ReplayCursor::resume(seq.saturating_add(1), next_a1);
        prop_assert_eq!(cursor.next_seq(), seq.saturating_add(1));
        prop_assert_eq!(cursor.state(), next_a1);
    }

    /// `CaptureRing::create`, `append`, `flush`, and `recover` preserve exact frame
    /// payloads, sequence numbers, and BLAKE3 state chain across crash recovery,
    /// while `should_seal` triggers monotonically on frame-count or elapsed-time caps.
    #[test]
    fn prop_capture_ring_append_and_recover_roundtrip(
        mac_key in prop::array::uniform32(any::<u8>()),
        anchor in prop::array::uniform32(any::<u8>()),
        first_seq in 1u64..=500u64,
        start_ms in 1_000u64..=1_000_000u64,
        seal_every_frames in 1u32..=16u32,
        seal_every_ms in 10u64..=5_000u64,
        frames in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=96), 1..=8),
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let ring_path = dir.path().join("capture.ring");
        let cfg = CaptureConfig {
            seal_every_frames,
            seal_every_ms,
        };

        let mut ring = CaptureRing::create(&ring_path, mac_key, cfg, first_seq, anchor)
            .map_err(|err| TestCaseError::fail(format!("create ring failed: {err}")))?;
        prop_assert!(!ring.should_seal(start_ms));

        let mut expected_state = anchor;
        let mut expected_seq = first_seq;
        for (idx, frame) in frames.iter().enumerate() {
            let now = start_ms.saturating_add(u64::try_from(idx).unwrap_or(0));
            let assigned = ring
                .append(frame, now)
                .map_err(|err| TestCaseError::fail(format!("append failed: {err}")))?;
            prop_assert_eq!(assigned, expected_seq);
            expected_state = advance_state(&expected_state, expected_seq, frame);
            expected_seq = expected_seq.saturating_add(1);
        }

        let frame_count = u32::try_from(frames.len()).unwrap_or(u32::MAX);
        if frame_count >= seal_every_frames {
            prop_assert!(ring.should_seal(start_ms));
        }
        prop_assert!(ring.should_seal(start_ms.saturating_add(seal_every_ms)));

        ring.flush()
            .map_err(|err| TestCaseError::fail(format!("flush failed: {err}")))?;
        prop_assert_eq!(ring.next_seq(), expected_seq);
        prop_assert_eq!(ring.state(), expected_state);
        prop_assert_eq!(ring.pending(), frames.as_slice());

        let (recovered, report) = CaptureRing::recover(&ring_path, mac_key, cfg, start_ms)
            .map_err(|err| TestCaseError::fail(format!("recover failed: {err}")))?;
        prop_assert_eq!(recovered.next_seq(), expected_seq);
        prop_assert_eq!(recovered.state(), expected_state);
        prop_assert_eq!(recovered.pending(), frames.as_slice());
        prop_assert_eq!(report.frames_recovered, frames.len() as u32);
        prop_assert_eq!(report.torn_bytes_dropped, 0);

        // Wrong MAC key must fail recovery cleanly (zero frames kept or error).
        let mut wrong_key = mac_key;
        wrong_key[0] ^= 0xFF;
        let wrong_res = CaptureRing::recover(&ring_path, wrong_key, cfg, start_ms);
        match wrong_res {
            Ok((bad_ring, _)) => prop_assert!(bad_ring.pending().is_empty()),
            Err(err) => prop_assert!(!err.class().is_empty()),
        }

        // Oversized frames must be rejected with FrameTooLarge.
        let mut ring_for_cap = CaptureRing::create(&ring_path, mac_key, cfg, first_seq, anchor)
            .map_err(|err| TestCaseError::fail(format!("recreate ring failed: {err}")))?;
        let oversized = vec![0u8; MAX_FRAME_BYTES.saturating_add(1)];
        let over_err = ring_for_cap.append(&oversized, start_ms);
        prop_assert!(matches!(over_err, Err(CaptureError::FrameTooLarge { .. })), "expected Err");
    }
}
