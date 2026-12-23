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

The crate is transport-free — pure frame builders, a session fold,
and the thin-device wire profile — so a device build pairs it with
its own iroh (or paired-node) transport.

## Modules

- `src/lib.rs`: the F13.1 shell contract adapter (`HwShell`,
  `HwUpdate`, `HwError`, `PresentedChoice`, `SelectableField`, and
  `capability_statement()`).
- `src/thin_profile.rs` (`pub mod thin_profile`, `S3.16`, #27689):
  pure-Rust `WireProfile::Thin` postcard-v1 wire codec and
  single-room client state machine, avoiding an `id-sync` dependency
  while maintaining byte-for-byte identity with
  `id_sync::thin_codec` and `FrameV1` (1 KiB `THIN_MAX_FRAME_BYTES`,
  768-byte `THIN_MAX_DISPLAY_STRIP_BYTES`, 9,600-byte
  `ESP32_MAX_FRAME_RAM_STRIP_BYTES`, 32 `THIN_MAX_PRESENCE_ITEMS`,
  and `FrameV1` TLV keys `0x0020`–`0x0023`). Currently uses `std`
  pending future `#![no_std]` / `alloc` extraction and is not yet
  wired to an embedded radio, serial, or live iroh transport.

## Tests

- unit tests in `src/lib.rs`: the capability statement against
  the contract and the builders, the presence/head fold, resume
  divergence, and the confirm/refusal rules;
- unit tests in `src/thin_profile.rs`: pinned golden hex vectors
  matching `id_sync::thin_codec`, frame/RAM bounds, and client
  state-machine transitions;
- `tests/live_wake.rs`: the behavioral check against a
  self-hosted world (in-process host): wake → presence + journal
  head → presented choice → confirm → the program records the
  result;
- `tests/suite_session.rs` (#10931): pins the crate's
  `capability_statement()` and `HwShell` frames to
  `contract/shell-suite.v1.json` and the committed
  `contract/sessions/hardware.jsonl` conformance session.

Run inside the pkgs/id dev shell:

```sh
cargo test -p id-hw-shell
```
