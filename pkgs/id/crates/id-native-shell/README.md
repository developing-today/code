# id-native-shell

Native reference shell for `id` — F13.6, design
`doc/2026-11-01_design_id788.md` (issue #788). A Bevy client speaking
the F13.1 shell contract (`pkgs/id/contract/shell-contract.v1.json`):
it renders the host's `view` frames and emits only client frames the
contract already names (`join`, `screen_subscribe`, `input`, `paste`,
`resize`, `chat`, `form_result`, `provider_offer`, `provider_reply`).
It adds no frame kinds and needs no host change.

This crate is a workspace member but deliberately **not** a default
member, so the ordinary `id` build never acquires Bevy or
desktop-platform dependencies:

```sh
cargo build -p id                # no Bevy — verified by the isolation rule
cargo build -p id-native-shell   # the native shell
cargo test -p id-native-shell    # unit + transcript + parity tests
```

## Status (design steps)

- **Step 1 — done** (PR #5573): isolated app package, identity /
  connection bootstrap (the CLI's own `CLIENT_KEY_FILE` +
  `load_or_create_keypair`), contract frame builders, view fallback
  rule, transcript fixture checked against the machine-readable
  contract (`tests/transcript.rs`).
- **Step 2 — done**: this crate now carries
  - the Bevy window/render feature set and the Nix system-library
    wiring it needs (below),
  - a styled render model + Bevy UI renderer for validated surfaces
    (`src/render.rs`): `Screen` surfaces render per-cell with
    xterm-256 colors; `Text`/`Form` surfaces and surface-less views
    fall back to the deterministic text projection / legacy `data`,
    exactly as the terminal shell presents them,
  - native event mapping (`src/events.rs`): key bytes, clipboard
    paste, and window-pixel resizes become the same contract frames
    the terminal builders produce (`tests/parity.rs` is the oracle),
  - the live `WorldClient` session loop (`run_session` in
    `src/session.rs`): join, validated host frames folded into
    `SessionState`, every view published to the renderer
    (`PresentedView` in the binary), outbound frames routed to the
    session's world — plus the live-host durable-outcome parity
    test that comes with it (`tests/live_session.rs`: one game
    played through both the native loop and a terminal-style raw
    client, with the host journal as the oracle).
- The later [rich-surface work (#12657)](https://github.com/developing-today/code/issues/12657)
  added three presentation plugins to the binary. A validated scene becomes
  3D entities ([scene.rs](src/scene.rs)). An audio surface produces
  scheduled cue entities and playback state ([audio.rs](src/audio.rs));
  audio device output remains a separate step. A widget surface produces
  placed controls and an initial focus marker ([widget.rs](src/widget.rs));
  keyboard and pointer activation of those controls remains future work.
- The first end-user application surface (issue #15022) is the
  world directory (`src/directory.rs`): launched at a host without
  `--world`, the app lists the host's public world directory
  ordered pinned/recent/discovered (design #5782 §3), with
  keyboard navigation, per-world sessions that coexist (leaving
  one never tears down another), and an accessible text table the
  graphical list renders line for line. Richer directory
  surfaces (presence detail, counted/uncounted writer sides)
  remain later #5782 slices.
- Additional shipped modules and tests:
  - trusted form widgets (`src/form.rs`, `tests/form_widgets.rs`,
    #8938): pure form rendering and `form_result` / presentation-token
    handling;
  - client capability provider grant and local audit adapter
    (`src/providers.rs`, `tests/provider_file_read_e2e.rs`, F13.7),
    including `FileReadExecutor` (`client.file.read`,
    `LocalBounds::DESIGN_DEFAULT`) and `NotifyExecutor` (`client.notify`,
    `LocalBounds::NOTIFY_DEFAULT`, #10930);
  - optional graph neighborhood viewer command
    (`src/commands/graph_view.rs`, `tests/graph_view.rs`, #10235);
  - request-scoped offline working-set readiness projection
    (`src/offline_working_set.rs`, `tests/offline_working_set.rs`);
  - local-only Ollama tag suggestion boundary (`src/tag_suggestions.rs`,
    `tests/tag_suggestions_contract.rs`, invoked via
    `--suggest-tags <one-file>`);
  - module contract integration suites (`tests/audio_contract.rs`,
    `tests/directory_contract.rs`, `tests/events_contract.rs`,
    `tests/form_contract.rs`, `tests/providers_contract.rs`,
    `tests/render_contract.rs`, `tests/scene_contract.rs`,
    `tests/session_contract.rs`, `tests/widget_contract.rs`);
  - frame-builder, bounds, agent-join, fallback-presentation,
    directory/audio/scene/widget, provider, tag-suggestion, and
    offline-working-set parity and adversarial suites
    (`tests/audio_20261231_1431z.rs`,
    `tests/audio_model_schedule_20261229_2325z.rs`,
    `tests/frame_bounds_0329z.rs`,
    `tests/native_offline_set_20261229_1937z.rs`,
    `tests/native_shell_form_presenter_0737z.rs`,
    `tests/native_shell_frames_1237z.rs`,
    `tests/native_shell_offline_working_set_1348z.rs`,
    `tests/native_shell_parity_0031z.rs`,
    `tests/native_shell_parity_0340z.rs`,
    `tests/native_shell_parity_0624z.rs`,
    `tests/native_shell_parity_1245z.rs`,
    `tests/native_shell_parity_1443z.rs`,
    `tests/native_shell_parity_1530z.rs`,
    `tests/native_shell_parity_1737z.rs`,
    `tests/native_shell_parity_2347z.rs`,
    `tests/native_shell_providers_1432z.rs`,
    `tests/native_shell_scene_and_form_1028z.rs`,
    `tests/native_tag_suggestions_1041z.rs`,
    `tests/offline_working_set_0319z.rs`,
    `tests/offline_working_set_0532z.rs`,
    `tests/offline_working_set_1724z.rs`,
    `tests/offline_working_set_1738z.rs`,
    `tests/offline_working_set_20261230_0131z.rs`,
    `tests/offline_working_set_offline_replay_adversarial.rs`,
    `tests/scene_parity_20261231_1623z.rs`,
    `tests/shell_frames_contract_20261229_2029z.rs`,
    `tests/tag_suggestions_0440z.rs`,
    `tests/tag_suggestions_and_offline_2145z.rs`,
    `tests/tag_suggestions_and_widget_parity_2242z.rs`).

## Recorded shells v1 capability statements

Per the shells v1 record (`doc/2026-11-10T20-40-00Z_design_more_shells_v1`,
§2 and "The one gate"), this shell's capability statement is recorded
for Linux in [`capability-statement.json`](capability-statement.json)
and for macOS in [`capability-statement.macos.json`](capability-statement.macos.json).
The target test selects its matching statement and checks that both target
records make the same contract and capability claims: the client
frames it sends (`join`, `input`, `paste`, `resize`, `chat`,
`screen_subscribe`, `form_result`, `provider_offer`, `provider_reply`),
the server frames it presents (the `SessionState` fold, with `error`
surfaced as a session refusal), the one capability provider it
declares (`client.file.read`, F13.7), and what it excludes by name
(rich surfaces, offline reading, mobile-native). These exclusions describe
the v1 profile recorded for #10928. The subsequent rich presenters are
described above. The conformance run
is wired into the check — the `test-native-shell` flake check runs
this crate's whole test suite — and
`tests/capability_statement.rs` pins the statement to the contract
and to the code's actual builders, session fold, and provider
adapter for the recorded v1 profile.
Recording the statement completes issue #10928's Done alongside the
already-landed conformance wiring and the behavioral checks
(`tests/parity.rs`, `tests/live_session.rs`).

## Build prerequisites

The window/render features link system libraries:

- Wayland: `wayland-client` (via `pkg-config`)
- X11: `libX11`, `libXcursor`, `libXrandr`, `libXi`
- `libxkbcommon`

Inside the repo, `nix develop` (pkgs/id flake) provides all of them —
they are in `buildInputs` in `pkgs/id/nix-common.nix`, with the
runtime library path exported by the shell hook. Outside Nix, install
the equivalent `-dev` packages for your distribution first.

## Running

```sh
cargo run -p id-native-shell -- [--node <node-id> --capability <cap>] [--world <name>] [--addr <ip:port>]... [--no-relay]
cargo run -p id-native-shell -- --suggest-tags <one-file>
```

With `--world` the shell joins that world directly: host views
feed the presented view as they arrive. Without `--world` it opens
the **world directory** (issue #15022, design #5782 §3): the host's
public directory (`WorldClient::directory`) listed pinned first,
then recent, then discovered. Up/Down move, Enter opens the
selected world into its own session, Esc leaves back to the list
(the session keeps running), P pins/unpins, and X closes the
selected world's session — only that one. Sessions to several
worlds coexist; switching never tears another down. Pins and
recents persist in `directory-marks.json` beside the client key
file. The graphical list renders exactly the lines of the
directory's accessible text table (`DirectoryApp::text_table`).
Without `--node`/`--capability` the window opens without a
session and the startup line on stdout says so. Passing
`--suggest-tags <one-file>` runs the separate interactive local-only
Ollama tag-suggestion mode (`src/tag_suggestions.rs`, showing a
disclosure and requiring explicit consent before sending file bytes
locally); it cannot be combined with `--node`, `--capability`,
`--world`, `--addr`, or `--no-relay`. Setting `ID_SHELL_FILE_READ_ROOT`
to a local directory opts into `client.file.read` for the joined world
under `LocalBounds::DESIGN_DEFAULT` (32 KiB, 10 reads/minute, 2 in
flight) and acknowledges that returned bytes become journaled world
data; when unset (the default), no client provider is registered,
offered, or executed.

Inside a session, key presses go to the world as the terminal's own
`input` bytes. Ctrl+Shift+V and Shift+Insert paste the system
clipboard instead, as one contract `paste` frame, the chords
terminal emulators use (a plain Ctrl+V stays the literal-next byte).
An empty clipboard sends nothing, and text over the contract's
4096-byte bound is refused with a notice on stderr rather than
split or truncated.

Each session is also kept at the window's size. Rows are drawn in
Bevy's built-in monospace face at a pinned 20 px with a 24 px line
height, so one cell is 12×24 logical pixels; the window's logical
size divided by that cell is the grid. Every live session gets a
contract `resize` frame for that grid when it opens and again
whenever the grid changes (clamped to the contract's 1..=500 ×
1..=200 bounds), so a background world already has the right size
when it comes back to the foreground.

## Recording / checking a session

The step-1 transcript harness stands in for a recorded session:
`tests/fixtures/transcript_step1.json` is a scripted frame sequence
that `tests/transcript.rs` checks against the F13.1 contract checker
(`id world contract --check` is the CLI equivalent for a transcript
file).

## Local cartridges

Run `id-native-shell --cartridges` to list machine IDs. For example,
`id-native-shell --cartridge gb` starts the bundled homebrew fixture.
Use `--cartridge gb --file ./my-game.gb` to open your own supported
cartridge. The shell reads at most 16 MiB and passes the file bytes to
the shared adapter. This mode starts before any network session. It
accepts no world ticket, capability or peer arguments.

The first frame identifies the cartridge and its license. Read the
complete bundled notices with `id-native-shell --cartridge-notices`.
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
