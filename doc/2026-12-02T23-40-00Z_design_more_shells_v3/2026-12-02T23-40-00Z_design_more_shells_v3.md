# More shells v3 — outline: hardware shell

Issue: [#6298](https://github.com/developing-today/code/issues/6298)
(v3 — outline: hardware shell)
Core topic: [#6279](https://github.com/developing-today/code/issues/6279)
(Phase 14: More shells — research + design)
Previous rungs: v1 ([#6296](https://github.com/developing-today/code/issues/6296),
closed; record `doc/2026-11-10T20-40-00Z_design_more_shells_v1/`, PR #8243)
and v2 ([#6297](https://github.com/developing-today/code/issues/6297);
record `doc/2026-11-23T03-17-14Z_design_more_shells_v2/`, PR #12816)
Sibling rung: v4 — third-party shells
([#6299](https://github.com/developing-today/code/issues/6299))
Scope inputs: the v1 hardware spike
([#10929](https://github.com/developing-today/code/issues/10929), closed;
crate `pkgs/id/crates/id-hw-shell`, PR #12942), the embedded display
tier research ([#13630](https://github.com/developing-today/code/issues/13630),
closed; `doc/2026-11-23T18-55-21Z_research_id13630_embedded_display_tier/`),
and the ESP32 platform line design
([#5783](https://github.com/developing-today/code/issues/5783), open;
`doc/2026-11-09_design_id5783.md`)
Status: outline only. No firmware, transport or shell code is landed
or claimed by this document, and no board is recorded as owned.

## Principles (unchanged from v1, Drew 2026-11-05)

Local-first always, with a hosted version as an offloadable backstop,
never a requirement; self-hosting parity between p2p and hosted
behaviour; direct connections over iroh, every shell a first-class
client; plural publishing paths. They bind this rung identically.

## Entry condition

v2's design is written (PR #12816, merged 2026-11-23). Its three open
questions (Q1 second desktop platform, Q2 mobile-native, Q3 GA bar) are
about desktop and phone shells and do not bear on hardware, so this
rung proceeds without them. v2 names v3 only as the hardware subset of
the shared conformance suite (v2 §4), which this outline adopts.

## What already exists that v3 builds on

- **The frame core (v1 spike, #10929).** `id-hw-shell` is a
  transport-free shell over the contract's existing frames. It sends
  `join` and `form_result`. It presents `snapshot`, `event`, `view`,
  `form_result_status` and `error`. Its posture is wake-on-journal-head,
  with no live session held open. It excludes by name `rich_rendering`,
  `free_text_entry`, `world_hosting` and `provider_offers`. A live
  behavioral test runs it against a self-hosted in-process world. The
  spike names its own next slice: a transport binding to real hardware
  or a simulator, through a paired full node.
- **The presenter model (#13630, on #786's rules).** An embedded screen
  is a sibling presenter. It renders the world's view projection as a
  stack of glanceable cards and returns typed input events from a
  six-verb touch vocabulary (tap, double-tap, long-press, swipe in four
  directions). It never writes journals and never supplies device-level
  output bytes. Its first target is the Waveshare
  ESP32-S3-Touch-LCD-1.28 (round 240×240, CST816S touch). Its first
  build slice, [#13632](https://github.com/developing-today/code/issues/13632),
  is open and waits on a physical board.
- **The platform line (#5783).** One reference board class
  (ESP32-S3 devkit-class), device-owned identity enrolled by ceremony,
  flake-built signed firmware with A/B rollback, mains-first power.
- **The contract already carries what "show a screen, send input"
  needs.** `ClientFrame` has `screen_subscribe`, `resize`, `input` and
  `pointer` beside `join` and `form_result`. v3 widens the claimed
  subset inside the existing frame set. It needs no new frame kind, so
  the F11.12 gate is not reached.

## v3 scope

### 1. One hardware shell, not two lines

The spike (a shell against the contract) and the embedded presenter
(a card renderer on a panel) are two halves of the same device. v3
joins them. The device speaks contract frames, and the card stack is
its presentation of `view` and `snapshot`. The capability statement
is one document. A card that a world cannot express glanceably hands
off ("continue on another shell") as a card state, never as an error.

### 2. Show a screen: widen the claimed subset

The device subscribes to the screen and declares its viewport with
`resize` (240×240 round on the first target; the inscribed safe
square is where text and targets live). The `rich_rendering` exclusion
narrows to what the tier still cannot present: scenes, audio, media,
and anything that is not card-shaped. The statement names the card
subset it claims. Staleness is presented, not hidden: while
disconnected, the last card stays up marked stale with its age.

### 3. Send input: the six verbs onto existing frames

- Tap on a presented choice stays a `form_result`, exactly as the
  spike does it.
- The remaining verbs become typed `input` events (or `pointer` where
  the world asks for a position) that enter the world as input. Card
  navigation (swipe between cards, long-press back) stays local and
  sends nothing.
- `free_text_entry` stays excluded. A field that needs text makes the
  card hand off.

### 4. Transport: the bridge first, deletable later

Track 1 from #13630 is first. The device talks to a paired full node
it owns. The paired node is the v1 spike's "paired full node", so it
is a deployment fact, not a protocol fork. The device-facing messages
are the contract's frames, carried over a TLS-wrapped link, so the
bridge can be deleted when native iroh fits on the device. Track 2
(native iroh on the S3 with PSRAM) stays gated on a measured iroh plus
LVGL image on the target board. The MQTT and simplified HTTPS gateway
transports Drew made first-class in the #13630 amendment carry the same
frames. They are alternates for the same shell, not a second shell.

### 5. Identity and pairing

There is one ceremony. #5783's device-owned key is enrolled through the
#5884 setup ceremony, and the device's own screen shows the pairing
code and fingerprint (#13630 §4.3). The bridge is trusted for liveness,
not authority. It cannot present a device into a world its owner did
not adopt it into.

### 6. The same gate as every other shell

Done means conformance on the device's recorded session through the
v2 shared suite, plus behavioral completion checks for this workflow:
join, present a card, answer a choice, sleep, wake, and resume or
re-snapshot under the v1 history-identity rule. A hardware shell that
claims frames it cannot present is the failure mode this gate exists
to catch.

## Non-goals

- Sensors, LoRa and other device powers. Those are capability providers
  on the `id.device.v1` bridge (#2343, #5686) under the ESP32 wing epic
  (#1093), not the shell.
- The P4 tier and the Tanmatsu app system (#13630 §§9–10): larger
  panels, launchers and on-device apps.
- World hosting on the device, free text entry, and new frame kinds.
- The firmware build, signing and OTA pipeline. That is #5783's, and
  v3 consumes it.
- Third-party shells and a public shell kit (v4, #6299).

## Key decisions this iteration must settle

- **D1 — One capability statement.** The merged statement for the
  hardware shell, with the narrowed `rich_rendering` exclusion and the
  card subset, recorded before firmware work starts. A lane can settle
  this against the contract.
- **D2 — Verb-to-frame mapping.** The exact mapping of the six verbs
  onto `form_result`, `input` and `pointer`, and which stay local. A
  lane can settle this unless the mapping finds a gap in the frame set,
  which returns it to the contract and the F11.12 gate.
- **D3 — First on-hardware transport.** The bridge over WebSocket, or
  one of the MQTT or HTTPS gateway forms. #13630 recommends the bridge
  first. This is a sequencing call a lane can make.
- **D4 — Acceptance evidence.** Whether a simulator run can stand in
  for hardware at first acceptance (Q2).

## Open questions needing Drew's ruling

- **Q1 — Buying the first board.** No ESP32 board is recorded as owned,
  and every on-hardware acceptance here waits on one (#13632 already
  does). Should the Waveshare ESP32-S3-Touch-LCD-1.28 be bought, and
  who buys it? This is a spending decision, so it is Drew's.
- **Q2 — Simulator or hardware.** Can a simulated device (an ESP32
  emulator or the host-side fake device) carry v3's first acceptance,
  with on-hardware evidence following when the board exists? Or is
  hardware evidence required for done?
- **Q3 — Order against the wing epic.** The lab book records basement
  sensors feeding #1090 as the first useful ESP32 slice, while this
  rung puts the screen shell first. Which comes first when the hardware
  arrives?

## Dependencies

- #13632 (embedded presenter slice 1): open, waiting on the board.
- #5783 (platform line design): open. v3 consumes its identity and
  firmware decisions.
- The v2 suite extension (v2 follow-on 5, on #10931's packaging): the
  hardware session joins the same suite.
- The shell-contract record. Any frame gap found by D2 is proposed
  there first, never as a private extension.

## Follow-on slices (to file as linked issues when this rung starts)

1. **Transport binding (software only):** carry `id-hw-shell`'s frames
   over the bridge to a paired node, proven on the host with a fake
   device. This is the spike's named next slice and needs no hardware.
2. **Card projection:** a recorded `view` fixture folded into a card
   stack, with staleness and hand-off states. This answers #13630's
   "glanceable view contract" question.
3. **Verb mapping and capability statement:** D1 and D2 recorded,
   with tests asserting the statement against the embedded contract.
4. **Firmware on the binding:** #13632 extended to speak slice 1's
   binding on the board (blocked by Q1).
5. **Hardware session in the suite:** the device's recorded session
   and behavioral checks in the shared conformance suite (blocked by
   slices 1–4 and the v2 suite extension).
6. **Track 2 measurement:** an iroh plus LVGL image on the target
   board, sized against its flash (blocked by Q1).

Slices 1–3 need neither hardware nor a ruling, so they can start as
soon as this rung's turn comes.

## What this outline does not decide

- v4's scope (#6299). It gets its own record when its rung starts.
- The Q1–Q3 rulings, which are Drew's.
- Any frame kind, any provider protocol, or anything owned by #5783's
  platform line.
