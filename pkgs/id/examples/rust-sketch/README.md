# Rust Sketch guest

This standalone crate implements the domain portion of
`sketch/redo-as-new-stroke` (#13608) on the [Plaza ABI v1](../roc-world/ABI.md) Rust SDK (`plaza_sdk::plaza_guest!`, exporting the 14 core `plaza_*` symbols plus `memory` and omitting the two optional paired guest-profile getters `plaza_compiler_dialect_version` and `plaza_state_codec_version` under legacy unprofiled admission). It keeps
draft vertices transient, commits immutable strokes, tombstones an owner's
undo, and copies retained geometry under a fresh ID with provenance. Runtime
participant IDs come from the host ABI; the guest never treats a user-provided
author string as a grant.

Run the independent literal-vector tests with:

```sh
cargo test
```

Build the import-free guest with `./build.sh` after installing the
`wasm32-unknown-unknown` target. The checked-in `sketch.wasm` is what the
host-side fixture `pkgs/id/tests/sketch_host_play.rs` loads: it plays the
six-step vector through the regular ID host and asserts the literal
projections, portable view, snapshot/restore and next-operation equivalence,
with draft UI state, guest-domain records and host permissions kept distinct.
Run it from `pkgs/id/` with `just test-sketch`.

## Event contract and state schemas

Verified against `Cargo.toml` (`rust-sketch`, Rust edition 2021,
`crate-type = ["cdylib", "rlib"]`, `plaza-sdk = { path = "../rust-world" }`),
`build.sh`, and `src/lib.rs`:

- **Event kinds (`SketchWorld::update`)**: JSON objects keyed by `kind`
  (any event whose `event` ID is already in `folded` is ignored):
  - `BeginDraft` (`at: [x, y]`): starts a transient draft owned by the
    host `participant`.
  - `AppendDraftVertices` (`points: [[x, y], ...]`): appends vertices
    only when `draft_owner == Some(participant)`.
  - `ConfirmStroke` (`id`, `event`): requires `draft_owner == Some(participant)`,
    non-empty draft, and unique `id`; commits an immutable `Stroke`,
    folds `event`, and clears the draft.
  - `UndoOwnStroke` (`id`, `event`): moves the matching stroke owned by
    `participant` to `retained`, appends `id` to `tombstones`, and folds
    `event`.
  - `CopyOwnStroke` (`id`, `copy_of`, `event`): requires unique `id` and
    copies `copy_of` owned by `participant` from `strokes` or `retained`
    with `copy_of: Some(source)`, folding `event`.
  - `Redeliver` (`ref`): idempotent no-op preserving folded history.
- **Outputs (`view`, `records`, `snapshot`, `restore`)**:
  - `view`: plain text `Sketch: <N> committed stroke(s)`.
  - `records`: `{"visible_strokes":[...],"tombstones":[...]}` where each
    stroke encodes `{id, author: "A", points, copy_of}`.
  - `snapshot`: extends `records` with `folded`, `retained_strokes`, and
    per-stroke numeric `owner_id` (`u32`), omitting transient draft state;
    `restore` falls back to `Sketch::default()` on invalid UTF-8 or JSON.
- **Build artifact (`build.sh`)**: compiles `wasm32-unknown-unknown`
  release and copies `target/wasm32-unknown-unknown/release/rust_sketch.wasm`
  to `sketch.wasm`.
