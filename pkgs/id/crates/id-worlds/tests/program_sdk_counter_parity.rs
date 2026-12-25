#![cfg(feature = "sandbox-exec")]
//! Cross-guest parity test executing the checked-in `roc-counter`,
//! `rust-counter`, and `zig-counter` `.wasm` modules through `id-worlds`'
//! Wasmtime `Sandbox` and `WorldProgram` interface.
//!
//! Oracle: the Plaza ABI v1 contract in `pkgs/id/examples/roc-world/ABI.md`
//! and the canonical counter specification shared by all three examples.
//! Any real behavioral divergence in the checked-in `.wasm` binaries (such as
//! whitespace handling in `restore`) is asserted explicitly rather than hidden.

use std::error::Error;

use id_worlds::sandbox::{Sandbox, SandboxLimits};
use id_worlds::world::{Participant, WorldEvent, WorldEventKind, WorldProgram};

const ROC_COUNTER_WASM: &[u8] = include_bytes!("../../../examples/roc-counter/counter.wasm");
const RUST_COUNTER_WASM: &[u8] = include_bytes!("../../../examples/rust-counter/counter.wasm");
const ZIG_COUNTER_WASM: &[u8] = include_bytes!("../../../examples/zig-counter/counter.wasm");

const MODULES: [(&str, &[u8]); 3] = [
    ("roc-counter", ROC_COUNTER_WASM),
    ("rust-counter", RUST_COUNTER_WASM),
    ("zig-counter", ZIG_COUNTER_WASM),
];

#[derive(Debug, PartialEq, Eq)]
struct Trace {
    init_view: Vec<u8>,
    init_snapshot: Option<Vec<u8>>,
    after_inc_view: Vec<u8>,
    after_trimmed_inc_view: Vec<u8>,
    after_dec_view: Vec<u8>,
    layout_30x3: Vec<u8>,
    layout_20x3: Vec<u8>,
    records: Option<Vec<u8>>,
    wants: Option<Vec<u8>>,
    snapshot: Option<Vec<u8>>,
    restored_view: Vec<u8>,
    restored_snapshot: Option<Vec<u8>>,
    restored_junk_snapshot: Option<Vec<u8>>,
    view_hash: [u8; 32],
    snapshot_hash: [u8; 32],
}

fn run_canonical_trace(wasm: &[u8]) -> Result<Trace, Box<dyn Error>> {
    let sandbox = Sandbox::compile(wasm, SandboxLimits::default())?;
    let mut world = sandbox.instantiate(7)?;

    let init_view = world.view()?;
    let init_snapshot = world.snapshot()?;

    world.update(1, b"inc")?;
    let after_inc_view = world.view()?;

    world.update(1, b"  inc \n")?;
    let after_trimmed_inc_view = world.view()?;

    world.update(1, b"dec")?;
    let after_dec_view = world.view()?;

    let layout_30x3 = world.layout_at(30, 3)?;
    let layout_20x3 = world.layout_at(20, 3)?;
    let records = world.records()?;
    let wants = world.wants()?;
    let snapshot = world.snapshot()?;
    let snap_bytes = snapshot.as_deref().ok_or("missing plaza_snapshot output")?;

    let mut restored = sandbox.instantiate(7)?;
    restored.restore(snap_bytes)?;
    let restored_view = restored.view()?;
    let restored_snapshot = restored.snapshot()?;

    let mut junk = sandbox.instantiate(7)?;
    junk.restore(b"junk")?;
    let restored_junk_snapshot = junk.snapshot()?;

    let view_hash = *blake3::hash(&after_dec_view).as_bytes();
    let snapshot_hash = *blake3::hash(snap_bytes).as_bytes();

    Ok(Trace {
        init_view,
        init_snapshot,
        after_inc_view,
        after_trimmed_inc_view,
        after_dec_view,
        layout_30x3,
        layout_20x3,
        records,
        wants,
        snapshot,
        restored_view,
        restored_snapshot,
        restored_junk_snapshot,
        view_hash,
        snapshot_hash,
    })
}

#[test]
fn counter_twins_match_byte_for_byte_on_canonical_trace() -> Result<(), Box<dyn Error>> {
    // Oracle: roc-counter, rust-counter, and zig-counter must produce
    // byte-identical outputs and blake3 state/view hashes for canonical inputs.
    let roc = run_canonical_trace(ROC_COUNTER_WASM)?;
    let rust = run_canonical_trace(RUST_COUNTER_WASM)?;
    let zig = run_canonical_trace(ZIG_COUNTER_WASM)?;

    assert_eq!(rust, roc, "rust-counter diverged from roc-counter");
    assert_eq!(zig, roc, "zig-counter diverged from roc-counter");

    assert_eq!(roc.init_snapshot.as_deref(), Some(b"0".as_slice()));
    assert_eq!(roc.snapshot.as_deref(), Some(b"2".as_slice()));
    assert_eq!(roc.restored_snapshot.as_deref(), Some(b"2".as_slice()));
    assert_eq!(roc.restored_junk_snapshot.as_deref(), Some(b"0".as_slice()));
    assert_eq!(roc.records.as_deref(), Some(b"{\"count\":2}".as_slice()));
    assert_eq!(roc.wants.as_deref(), Some(b"{}".as_slice()));
    assert_eq!(roc.restored_view, roc.after_dec_view);

    let layout_wide = &roc.layout_30x3;
    let layout_narrow = &roc.layout_20x3;
    assert!(std::str::from_utf8(layout_wide)?.contains("\"width\":30"));
    assert!(std::str::from_utf8(layout_narrow)?.contains("\"width\":20"));

    // Verify the WorldProgram trait surface matches across all three guests.
    let viewer = Participant {
        id: 1,
        display_name: "tester".to_owned(),
    };
    let ev_inc = WorldEvent {
        sequence: 1,
        participant_id: 1,
        kind: WorldEventKind::Input(b"inc".to_vec()),
    };
    let ev_trimmed_inc = WorldEvent {
        sequence: 2,
        participant_id: 1,
        kind: WorldEventKind::Input(b"  inc \n".to_vec()),
    };
    let mut program_snapshots = Vec::new();
    for (label, wasm) in MODULES {
        let sandbox = Sandbox::compile(wasm, SandboxLimits::default())?;
        let mut instance = sandbox.instantiate(7)?;
        let prog: &mut dyn WorldProgram = &mut instance;
        prog.update(&ev_inc)?;
        prog.update(&ev_trimmed_inc)?;
        let view = prog
            .view(&viewer)?
            .ok_or(format!("{label}: missing view"))?;
        let snap = prog
            .snapshot()?
            .ok_or(format!("{label}: missing snapshot"))?;
        assert_eq!(
            view.as_bytes(),
            roc.after_trimmed_inc_view.as_slice(),
            "{label}: WorldProgram::view mismatch"
        );
        assert_eq!(snap, "2", "{label}: WorldProgram::snapshot mismatch");
        program_snapshots.push((label, *blake3::hash(snap.as_bytes()).as_bytes()));
    }
    assert_eq!(program_snapshots[0].1, program_snapshots[1].1);
    assert_eq!(program_snapshots[0].1, program_snapshots[2].1);
    Ok(())
}

#[test]
fn counter_twins_restore_whitespace_behavior_is_explicitly_checked() -> Result<(), Box<dyn Error>> {
    // Oracle: document actual checked-in .wasm restore behavior on ASCII and
    // Unicode whitespace without concealing real twin divergences.
    let mut ascii_results = Vec::new();
    let mut nbsp_results = Vec::new();

    for (label, wasm) in MODULES {
        let sandbox = Sandbox::compile(wasm, SandboxLimits::default())?;

        let mut ascii = sandbox.instantiate(7)?;
        ascii.restore(b" 2 ")?;
        let ascii_snap = ascii
            .snapshot()?
            .ok_or(format!("{label}: missing snapshot"))?;
        ascii_results.push((label, String::from_utf8(ascii_snap)?));

        let mut nbsp = sandbox.instantiate(7)?;
        nbsp.restore("\u{00a0}2".as_bytes())?;
        let nbsp_snap = nbsp
            .snapshot()?
            .ok_or(format!("{label}: missing snapshot"))?;
        nbsp_results.push((label, String::from_utf8(nbsp_snap)?));
    }

    assert_eq!(
        ascii_results,
        vec![
            ("roc-counter", "0".to_string()),
            ("rust-counter", "2".to_string()),
            ("zig-counter", "2".to_string()),
        ],
        "unexpected checked-in restore(' 2 ') behavior"
    );
    assert_eq!(
        nbsp_results,
        vec![
            ("roc-counter", "0".to_string()),
            ("rust-counter", "2".to_string()),
            ("zig-counter", "0".to_string()),
        ],
        "unexpected checked-in restore('\\u{{00a0}}2') behavior"
    );
    Ok(())
}
