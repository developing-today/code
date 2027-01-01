# id-tui-shell

Terminal (TUI) shell for `id` — more-shells v2 slice 2 (issue
#12818; design `doc/2026-11-23T03-17-14Z_design_more_shells_v2/`,
§2, from the native TUI client idea, issue #1071). A ratatui
client speaking the F13.1 shell contract
(`pkgs/id/contract/shell-contract.v1.json`): it covers the full
text-native workflow of a world session — join, read, act,
reconnect under the v1 history-identity rule — at parity with
the browser shell's text surface. It adds no frame kinds and
needs no host change.

This crate is a workspace member but deliberately **not** a
default member, like the other shells, so the ordinary `id`
build never acquires this shell's dependencies:

```sh
cargo build -p id            # no TUI shell — default members only
cargo build -p id-tui-shell  # the TUI shell
cargo test -p id-tui-shell   # full TUI shell, default-view, and world-mux test suite
```

## Status

- **Capability statement — recorded** (this slice, per decision
  D3 of the v2 outline: the claimed subset is recorded before
  implementation starts). See the section below.
- **Frame builders, session fold and reconnect — landed**
  (`src/frames.rs`, `src/session.rs`), with the recorded
  sessions `contract/sessions/tui.jsonl` and
  `tui-reconnect.jsonl` checked against the shell suite.
- **Three-panel text projection — landed** (`src/present.rs`):
  room/object selector, room/document and chatroom (#1071),
  a pure function of the session fold with every host string
  made escape-free. `tests/present.rs` pins the panels for the
  recorded sessions.
- **Renderer — landed** (`src/render.rs`): ratatui draws the
  three panels and the input line, with the chat kept on its
  newest lines and the cursor after the typed text.
  `tests/render.rs` checks the recorded session on ratatui's
  test backend.
- **Key handling — landed** (`src/keys.rs`): Tab moves focus
  between the panels; chat focus edits a line and Enter sends
  `chat`, document focus sends keys as `input` bytes and pastes
  as `paste`, all through the frame builders.
- **Session loop and terminal — landed** (`src/app.rs`,
  `src/term.rs`, `src/main.rs`): the `id-tui-shell` binary dials
  the world host the way `id world join` does, joins with the
  capability, and folds host frames and keys through `App`. When
  the stream drops it redials and resumes from its last applied
  sequence; a host refusal ends the session. `tests/app.rs`
  drives `App` with the recorded sessions.
- **Form answers — landed** (`src/form.rs`): while a form is in
  force, a chat line that is `/cancel` or a JSON object
  `{"action": "<id>", "values": {...}}` answers it, as in the
  SSH terminal presenter. The answer is checked against the
  form's field model before it is sent, and a rejection with a
  fresh token re-presents the form.
- **Release preflight — landed** (`src/release.rs`): a host with an
  active module admits only joins that name it (#19253). Before each
  connection's join the shell sends an `info` query and verifies the
  `module_info` reply the way the browser shell verifies its release
  proof: a signed bundle whose publisher the host's trust list
  accepted, valid bundle and release-proof signatures, and one module
  named throughout. The join on the same stream then names the module
  hash and release identity. A world running anything else is
  refused unless `--module-hash` pins the module.
  `tests/release_preflight.rs` checks this against a live host.
- **5-region Default View — landed** (`src/default_view.rs`): coordinates the
  five default workspace regions (`[1:Explore+Graph]`, `[2:Stream]`,
  `[3:Discover]`, `[4:Apps/BG]`, `[5:QOTD]`) across responsive column
  breakpoints (`XL >= 120`, `LG >= 90`, `MD >= 60`, `SM < 60`), switching
  pages on keys `'1'`..`'5'` with `restarts=0`, supporting
  `WorldSurface::Semantic` projection and strict `ID_DISPLAY=text` zero-ESC
  line output.
- **Concurrent `WorldHub` pane multiplexer — landed** (`src/world_mux.rs`,
  `src/world_mux/draw.rs`, `src/world_mux/tree.rs`, behind the default-enabled
  `world-mux` Cargo feature): bridges `DefaultViewState` with an in-process
  `WorldHub`, recursive `id_core::layout::LayoutNode` split-tree workspaces,
  `id::app_manifest::discover_apps` catalog discovery,
  `id_caps::composition_purity` `Embed` containment checks, and Tier 0–3
  layout introspection redaction. Every live child pane keeps its `WorldLease`
  and `JoinCapability` across layout/page switches and resizes
  (`restart_count == 0`). `tests/world_mux.rs` (gated on `required-features =
["world-mux"]`) exercises the multiplexer.
- **Full integration test suite — landed (36 suites)**: `tests/app.rs`,
  `tests/app_contract.rs`, `tests/behavioral.rs`, `tests/blob_path.rs`,
  `tests/capability_statement.rs`, `tests/default_view_contract.rs`,
  `tests/form.rs`, `tests/form_contract.rs`, `tests/frames_and_session.rs`,
  `tests/frames_contract.rs`, `tests/keys.rs`, `tests/keys_contract.rs`,
  `tests/present.rs`, `tests/present_contract.rs`,
  `tests/release_contract.rs`, `tests/release_offline_replay_tests.rs`,
  `tests/release_preflight.rs`, `tests/render.rs`,
  `tests/render_contract.rs`, `tests/session_contract.rs`,
  `tests/suite_session.rs`, `tests/term.rs`, `tests/term_contract.rs`,
  `tests/tui_keys_focus_20261229_1835z.rs`, `tests/tui_keys_frames_0532z.rs`,
  `tests/tui_shell_form_parity_1921z.rs`, `tests/tui_shell_keys_1545z.rs`,
  `tests/tui_shell_keys_and_frames_1028z.rs`,
  `tests/tui_shell_keys_focus_0737z.rs`, `tests/tui_shell_parity_0243z.rs`,
  `tests/tui_shell_parity_0624z.rs`, `tests/tui_shell_parity_1245z.rs`,
  `tests/tui_shell_parity_1443z.rs`, `tests/tui_shell_parity_1530z.rs`,
  `tests/tui_shell_parity_2347z.rs`, and `tests/world_mux.rs`.

## Join a shared world

Copy just the `id://ticket/…` URI printed by `id share` into a private
file. The ticket grants access to its holder. Avoid putting the URI
in shell history or process listings.

```sh
id-tui-shell --ticket-file ./world.ticket
```

You can also pass the URI directly using `--ticket <uri>`. Both paths
accept legacy `idworld:invite:v1:` invitations. Use `--addr` to replace
a ticket's direct address hints, or `--no-relay` to disable relays.
The shell verifies the signed release and publisher for the named world
before joining and on every reconnect. Manual identity and release
flags cannot be mixed with a ticket.

## Join with a node ID and capability

```sh
cargo run -p id-tui-shell -- --node <node-id> --capability <cap> [--world <name>] \
  [--module-hash <hash> [--release-identity <id>]] \
  [--addr <ip:port>]... [--no-relay]
```

## Capability statement

Per the v2 outline (§2 and decision D3), this shell's
capability statement is recorded in
[`capability-statement.json`](capability-statement.json) before
implementation starts, stated plainly in the hardware shell's
style: the client frames it sends (`join`, `info`, `input`, `paste`,
`resize`, `chat`, `form_result`, `records`, `blob_put`), the server
frames it presents (`snapshot`, `event`, `view`, `form_result_status`,
`records`, `blob_stored`, and `error` surfaced as a session refusal), the
capability providers it declares (none — no F13.7 provider is
named for the TUI in #1071, the outline, or #12818), its
reconnect rule (history identity; divergence resolves by
re-snapshot, never by merge), and what it excludes by name
(rich rendering, media, provider offers, world hosting and
program authoring, offline reading, agent-profile surfaces).

The claimed subset is the browser shell's text surface
(`pkgs/id/web/src/world.ts`, `world-form.ts`) — the parity
anchor #12818 names — not the native GUI shell's wider one:
no screen-region subscription, no semantic diffs, no provider
frames. `tests/capability_statement.rs` pins the statement to
the contract file and to the workflow the issue names, so the
record cannot drift from the contract it is a statement
against; with the builders, session fold, and suite runner landed, the
test suite (`tests/frames_and_session.rs`, `tests/suite_session.rs`,
`tests/behavioral.rs`) exercises the same builder/fold and live-session
oracles the native shell's checks carry (#10928). The conformance run is
wired into the check — the `test-tui-shell` flake check runs
this crate's test suite.

## Using a small terminal

Below 56 columns or 12 rows, the focused panel fills the space above
the prompt. Tab and Shift-Tab cycle through Chat, Rooms and Document.
The prompt keeps the end of the draft visible. Esc quits the session.

- In Chat, Enter sends your draft. Switching panels preserves the draft.
- In Rooms, use Up and Down to scroll through the current records.
  Enter or Right requests the next page when available. Ctrl-R reloads
  the first page from any panel.
- In Document, arrows and typing go directly to the world program.

The interactive display keeps the latest 385–512 events once full.
Older events remain on the host subject to its retention policy.
A replay gap starts a fresh join and clears the previous form, room
list and participant names before showing the replacement snapshot.

## Schedule Registry

- [`.github/workflows/scripts-test.yml`](../../../../.github/workflows/scripts-test.yml)
  (**Surface 4**, `17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`,
  `5–15 min` per-job timeout, `#17379`) runs nightly source guards on
  `src/world_mux.rs` and `src/world_mux/draw.rs`.
- [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml)
  (**Surface 4**, `41 8 * * *` / daily `08:41 UTC` + `workflow_dispatch`,
  `5–60 min` per-job timeouts, `#17379`) runs the `test-tui-shell` flake check
  (`#10928`).

Both workflows are tracked in
[`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md);
update the registry whenever their schedules or coverage change.

## Living Specification Cross-References

- **Plaza Wasm ABI (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) pins the host/guest Wasm contract served by worlds that `id-tui-shell` joins.
- **Capabilities & wants protocol (`id-caps`):** [`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`](../id-caps/WANTS_PROTOCOL.md) specifies the capability and want negotiation model referenced by `id_caps::composition_purity` and shell `JoinCapability` handling.
- **Patch-series exchange contract:** [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) governs producer/consumer patch delivery and static-audit requirements for living spec updates.

## Local cartridges

Run `id-tui-shell --cartridges` to list machine IDs. For example,
`id-tui-shell --cartridge gb` starts the bundled homebrew fixture.
Use `--cartridge gb --file ./my-game.gb` to open your own supported
cartridge. The shell reads at most 16 MiB and passes the file bytes to
the shared adapter. This mode starts before any network session. It
accepts no world ticket, capability or peer arguments.

The first frame identifies the cartridge and its license. Read the
complete bundled notices with `id-tui-shell --cartridge-notices`.
Use arrows and character keys, or type commands and press Enter for
text adventures. F2 pauses, F3 steps a frame, F5 saves to an in-memory
slot, F8 restores, F9 resets and Esc exits. Closing the session discards
its slot. The adapter's format and instruction limits match the system
console. Video and keyboard input are supported. This presenter does
not play audio.

Nix packages include Node 24 and the approved local assets. For a
source build, keep the sibling `pkgs/id-explorer` directory and install
Node 24 on the executable path. A missing host, missing notice, absent
fixture or unresponsive guest is a launch or playback error.
