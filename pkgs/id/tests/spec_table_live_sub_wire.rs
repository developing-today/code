//! Spec-derived test table: Live Subscription Wire Framing & Client Mirror (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/graph/live_sub_wire.rs`.
//!
//! - `ClientFrame::encode`/`decode` and `HostFrame::encode`/`decode` round-trip
//!   wire frames deterministically and reject empty, wrong-version, and
//!   oversized (`> MAX_FRAME_BYTES`) payloads with `WireError`.
//! - `HostSession::handle` maps denied `CapVerifier` lookups to
//!   `Refusal::Unavailable`, `page_rows == 0` to `Refusal::Malformed`, and
//!   tracks owned subscription IDs across `Register` and `Cancel`.
//! - `ClientMirror` syncs from `SnapshotPage`, applies `Delta` frames in order,
//!   rejects frames for other subscriptions (`MirrorError::OtherSub`) and
//!   pre-sync deltas (`MirrorError::NotSynced`), and records `EndReason`.
//!
//! Coverage statement: covers `WIRE_VERSION`, `MAX_FRAME_BYTES`, `MAX_PAGE_ROWS`,
//! `PUMP_BUDGET`, `SubRegister`, `ClientFrame`, `HostFrame`, `Refusal`,
//! `WireError`, `HostSession`, `ClientMirror`, and `MirrorError`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::live_sub::{
    Change, EndReason, HostConfig, LiveSubHost, Support, VisKey,
};
use id_core::graph::live_sub_wire::{
    ClientFrame, ClientMirror, HostFrame, HostSession, MAX_FRAME_BYTES, MAX_PAGE_ROWS,
    MirrorError, PUMP_BUDGET, Refusal, SubRegister, WIRE_VERSION, WireError,
};

fn sup(env: u8, index: u32) -> Support {
    Support {
        envelope: [env; 32],
        index,
    }
}

#[test]
fn frame_codec_roundtrip_and_wire_error_table() {
    assert_eq!(WIRE_VERSION, 1);
    assert_eq!(MAX_FRAME_BYTES, 4 * 1024 * 1024);
    assert_eq!(MAX_PAGE_ROWS, 1024);
    assert_eq!(PUMP_BUDGET, 64);

    let reg = ClientFrame::Register(SubRegister {
        query_ir: vec![1, 2, 3],
        cap_proof: vec![4, 5],
        resume: None,
        initial_credits: 8,
        page_rows: 16,
    });
    let encoded = reg.encode().unwrap();
    assert_eq!(ClientFrame::decode(&encoded).unwrap(), reg);

    let cancel = ClientFrame::Cancel { sub_id: 42 };
    let c_bytes = cancel.encode().unwrap();
    assert_eq!(ClientFrame::decode(&c_bytes).unwrap(), cancel);

    let host_reg = HostFrame::Registered { sub_id: 7 };
    assert_eq!(host_reg.sub_id(), Some(7));
    let h_bytes = host_reg.encode().unwrap();
    assert_eq!(HostFrame::decode(&h_bytes).unwrap(), host_reg);

    // Empty and wrong-version frames rejected
    assert!(matches!(ClientFrame::decode(&[]), Err(WireError::Empty)));
    assert!(matches!(
        ClientFrame::decode(&[WIRE_VERSION + 1, 0]),
        Err(WireError::UnsupportedVersion(_))
    ));
    assert!(matches!(HostFrame::decode(&[]), Err(WireError::Empty)));
}

#[test]
fn host_session_and_client_mirror_end_to_end_table() {
    let vis: VisKey = [0x21; 32];
    let mut host = LiveSubHost::new(HostConfig {
        store_epoch: 1,
        retention: 16,
        ring_cap: 16,
    });
    let mut session = HostSession::new();
    let allow = |_: &[u8], cap: &[u8]| -> Option<VisKey> {
        if cap == b"ok" { Some(vis) } else { None }
    };

    // Unauthorized register -> Refusal::Unavailable
    let denied = session.handle(
        &mut host,
        &allow,
        ClientFrame::Register(SubRegister {
            query_ir: b"q".to_vec(),
            cap_proof: b"bad".to_vec(),
            resume: None,
            initial_credits: 4,
            page_rows: 10,
        }),
    );
    assert!(matches!(
        denied.as_slice(),
        [HostFrame::Refused {
            reason: Refusal::Unavailable,
            ..
        }]
    ));

    // Zero page_rows -> Refusal::Malformed
    let malformed = session.handle(
        &mut host,
        &allow,
        ClientFrame::Register(SubRegister {
            query_ir: b"q".to_vec(),
            cap_proof: b"ok".to_vec(),
            resume: None,
            initial_credits: 4,
            page_rows: 0,
        }),
    );
    assert!(matches!(
        malformed.as_slice(),
        [HostFrame::Refused {
            reason: Refusal::Malformed,
            ..
        }]
    ));

    // Valid register + initial snapshot sync
    let frames = session.handle(
        &mut host,
        &allow,
        ClientFrame::Register(SubRegister {
            query_ir: b"q".to_vec(),
            cap_proof: b"ok".to_vec(),
            resume: None,
            initial_credits: 4,
            page_rows: 10,
        }),
    );
    let sub_id = match frames.first().unwrap() {
        HostFrame::Registered { sub_id } => *sub_id,
        other => panic!("expected Registered, got {other:?}"),
    };
    assert!(session.owned().contains(&sub_id));

    let mut mirror = ClientMirror::new(sub_id, None, vec![]);
    for f in &frames {
        if !matches!(f, HostFrame::Registered { .. }) {
            mirror.apply(f).unwrap();
        }
    }
    assert!(!mirror.needs_snapshot());
    assert!(mirror.rows().is_empty());

    // Foreign sub_id frame rejected by ClientMirror
    let foreign = HostFrame::Ended {
        sub_id: sub_id + 999,
        reason: EndReason::Cancelled,
    };
    assert_eq!(
        mirror.apply(&foreign),
        Err(MirrorError::OtherSub(sub_id + 999))
    );

    // Commit change on host, pump session, and apply to mirror
    host.commit(
        &vis,
        vec![Change::Assert {
            key: b"k".to_vec(),
            value: b"v".to_vec(),
            support: sup(1, 0),
        }],
    )
    .unwrap();
    let pumped = session.pump(&mut host, sub_id);
    for f in &pumped {
        mirror.apply(f).unwrap();
    }
    assert_eq!(mirror.rows().len(), 1);
    assert_eq!(mirror.rows()[0].key, b"k");
    assert_eq!(mirror.rows()[0].value, b"v");

    // Cancel removes ownership and ends mirror
    let end_frames = session.handle(&mut host, &allow, ClientFrame::Cancel { sub_id });
    assert!(!session.owned().contains(&sub_id));
    for f in &end_frames {
        mirror.apply(f).unwrap();
    }
    assert_eq!(mirror.ended(), Some(EndReason::Cancelled));
}
