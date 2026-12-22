# id-hw-shell

ESP32-class hardware shell spike for `id` — more-shells v1 slice 3
(developing-today/code#10929; design
`doc/2026-11-10T20-40-00Z_design_more_shells_v1`, §3).

The shell speaks the F13.1 shell contract
(`pkgs/id/contract/shell-contract.v1.json`) in the subset the
design says survives at this device size:

- **presence** — who/what is in the world, folded from the
  journal's system joined/left events;
- **journal-head state in compressed form** — the newest durable
  sequence, and nothing else about the journal;
- **confirm/act** — answering a presented form choice with a
  `form_result` frame (submit/cancel, choice selections, yes/no
  confirmations).

Excluded by name (see `capability_statement()` in `src/lib.rs`,
which the tests pin to the contract file and to the code):
rich rendering, free text entry, world hosting, provider offers.
Posture is wake-on-journal-head: no live session is held; resume
joins with `after`, and a non-contiguous replay marks the shell
diverged and discards folded presence until a fresh snapshot.

The crate is transport-free — pure frame builders and a fold — so
a device build pairs it with its own iroh (or paired-node)
transport. It also carries `src/thin_profile.rs` (`S3.16`, #27689),
a pure-Rust `WireProfile::Thin` postcard-v1 wire codec and
single-room client state machine matching `id_sync::thin_codec` and
`FrameV1` byte-for-byte (`THIN_MAX_FRAME_BYTES = 1024`,
`THIN_MAX_DISPLAY_STRIP_BYTES = 768`,
`ESP32_MAX_FRAME_RAM_STRIP_BYTES = 9_600`,
`THIN_MAX_RESUME_TOKEN_BYTES = 64`, `THIN_MAX_PRESENCE_ITEMS = 32`,
`THIN_MAX_ROOM_ID_BYTES = 128`, `THIN_MAX_LABEL_BYTES = 48`, TLV
keys `EXT_WIRE_PROFILE`/`EXT_QOS_TIER`/`EXT_SYNC_STATE`/
`EXT_INTEREST_SCOPE`, and `ThinQos` tiers `ControlCritical`,
`StateReliable`, and `PresenceBestEffort`, rejecting
`BulkBackfill`). That module currently uses `std` pending extraction
to a shared `#![no_std]`/`alloc` crate and is not yet wired over an
embedded radio, serial, or live iroh transport.

Tests:

- unit tests in `src/lib.rs` and `src/thin_profile.rs`: the
  capability statement against the contract and the builders, the
  presence/head fold, resume divergence, the confirm/refusal rules,
  and pinned golden hex vectors for `WireProfile::Thin`;
- `tests/live_wake.rs`: the behavioral check against a
  self-hosted world (in-process host): wake → presence + journal
  head → presented choice → confirm → the program records the
  result;
- `tests/suite_session.rs` (#10931): pins `capability_statement()`
  and the committed session `contract/sessions/hardware.jsonl`
  against `contract/shell-suite.v1.json`.

Run inside the pkgs/id dev shell:

```sh
cargo test -p id-hw-shell
```
