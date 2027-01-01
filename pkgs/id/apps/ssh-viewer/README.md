# SSH Viewer

Multi-platform Roc SSH-2.0 viewer state machine (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- RFC 4253 `SSH-2.0-id-ssh-viewer` protocol banner and `SSH_MSG_KEXINIT` (code 20) handshake state tracking.
- Host-key fingerprint store (`host -> SHA256:...`) with loud `host_key_mismatch` refusal on mismatch.
- `ID_DISPLAY` mode management (`alternate`, `primary`, `text`; default `text`) rejecting unknown modes with `ERROR: unknown_display_mode`.
- `#5902` PTY vs OSC 133 capability separation: defaults to `osc133_command_blocks` (`raw_pty_granted: false`, `instance_bound: true`), emits structured escape-free OSC 133 JSON command blocks on `exec <cmd>`, and refuses `pty raw` without an explicit raw PTY grant (`ERROR: raw_pty_capability_required`).
- Arcade **challenge mode** (`challenge`): 6 escalating multiple-choice rounds about SSH, 3 lives, streak scoring, paid hints (capped debt when broke, never free and never forgiven by restart/off/next), seed/run-rotated question and option order, and a harder banked-score run after game over. Every rejection is a loud `ERROR` + `DANGER:` notice, extra words are never silently ignored, and a failed `connect`/`pty raw` changes no session state (a refused raw-PTY connect does not pin the host key). Additive only — fresh idle seed-0 records/snapshots are byte-identical to the viewer-only format.

## Commands

- `connect <host> <fingerprint> [raw_pty=true|false] [grant_pty=true|false]`
- `pin <host> <fingerprint>`
- `display <alternate|primary|text>`
- `exec <cmd>`
- `pty raw`
- `disconnect`
- `challenge` / `challenge off` (aliases: `play`, `start`, `challenge stop`)
- `answer <1-4>` (or bare `1`–`4` / `a`–`d`; `answer a`–`d` and `answer one`–`four` also work; commands are case-insensitive)
- `hint` (once per round)
- `next`
- `restart` (re-run the current level at any time: level, banked score, hint debt, and viewer session preserved, question/option order advances; while idle it starts a fresh run)
- `status` / `help`
- `quit` (exits the challenge back to the viewer while one is active; otherwise the usual viewer quit)

## Challenge mode

Type `challenge` (or tap `[challenge]` in the idle Buttons row) to start a 6-round multiple-choice run about SSH as implemented/documented by this app: the default port (22), host-key fingerprints and the `known_hosts` pin store (including this viewer's loud `host_key_mismatch` refusal), key types (ed25519/rsa/ecdsa), authentication methods, channels, and agent-forwarding risks.

- **Goal / HUD:** while a challenge is active the view shows a `CHALLENGE goal=win>=4/6 score=… round=…/6 correct=… lives=… streak=… level=…` HUD line, the current question with four numbered options, and the declared verbatim button row `Buttons: [answer 1] [answer 2] [answer 3] [answer 4] [hint] [help] [challenge off]`, whose labels are exact commands the parser accepts, so the default-controls deck, the text box, and the Quake terminal all drive the same commands (`answer <n>`, bare `1`–`4`/`a`–`d`, case-insensitive). Idle shows `Buttons: [challenge] [help] [status] [exec ls -la] [display text]` (plus `[disconnect]` while connected); after game over `Buttons: [next] [challenge] [help] [challenge off]` — no dead buttons (`next` disappears at level 20, `[hint]` disappears once this round's hint is spent, and the semantic-JSON actions mirror the row verbatim).
- **Lives:** 3 lives, one try per round. A wrong answer costs 1 life, resets the streak, and advances to the next round; running out of lives before round 6 loses the run. On the last life the HUD shows `DANGER: last life!`.
- **Scoring:** a correct answer scores `(100 + 25 × current streak) × level` (a perfect level-1 run is 100+125+150+175+200+225 = 975). `hint` shows a hint for the current round for **−25 pts** at level 1, **once per round**, without advancing it. A hint taken while broke is not free: the shortfall becomes `hint_debt` (capped at 150×level pts of borrowing), repaid out of the next points earned (grades use the net score). Debt survives `restart`, `challenge off`/`quit`, a fresh `challenge`, and `next` — quitting never forgives it.
- **Win / lose:** finishing round 6 with **≥ 4/6 correct wins** (even if the last answer spent the last life), with grade **S** (net score ≥ 900×level), **A** (≥ 650×level), **B** (≥ 500×level), **C** (≥ 350×level), or **D** (any other win — e.g. 4/6 with a hint every round nets 325). Otherwise the run ends with a `CHALLENGE LOSE` banner at grade **F**.
- **`next`:** refused mid-game (`next_available_after_game_over`). After game over, `next` **banks** the run score (hint debt carries separately, so the net total is unchanged) and starts a harder run: level + 1 (max level 20), lives drop (level 2 → 2 lives, level 3+ → 1 life), hints cost 25×level pts, correct answers pay ×level, and the question order rotates. `challenge` after game over instead restarts fresh at level 1 with no banked score (hint debt still carries); `restart` at any time re-runs the current level preserving level/banked/debt and advancing the variant, so it cannot farm an easier level.
- **Exiting:** `challenge off`, or `quit` while a challenge is active, returns to the viewer (any SSH session state is untouched). Viewer commands keep working during a challenge.
- **Question order:** the app seed plus the count of runs started rotates both the 6-question order and the option order within each question, and `next`/`restart` rotate them again, so replays are not the memorised sequence or answer slots (spamming help/junk cannot farm a chosen variant). Seed 0 / variant 0 is the original order.
- **Rejections:** empty input, unknown commands, invalid answers, repeated hints, mid-game `next`, extra words (`answer 2 junk`), and unknown/duplicated/non-boolean `connect` params are all rejected loudly with `ERROR: <code> DANGER: …` plus the current Buttons row, without advancing state. `disconnect` with no session is `ERROR: not_connected`.
- **Persistence:** challenge state is included in `records`/`snapshot` only while a challenge is active or carried hint debt/run count remains (additive `variant`/`hint_round`/`hint_debt`/`runs` keys; a nonzero `seed` key is appended only when seeded), so fresh idle seed-0 records and snapshots are byte-identical to the viewer-only format and legacy snapshots restore exactly (challenge idle, no debt). Restored challenge state is clamped to reachable values (level ≤ 20, score ≤ 975×level, lives/streaks/hints bounded, debt ≤ 3000, `won` only for a finished ≥4/6 run), and a disconnected snapshot cannot restore as verified/raw-PTY.

## Manifest, Platforms & Build

- **Manifest:** `pkgs/id/apps/ssh-viewer/app.toml` (`id = "ssh-viewer"`, `name = "SSH Viewer"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program] kind = "roc-world"` with `source = "program/"`, `[interfaces.web] mode = "adapter"` at `route = "/ssh-viewer"`).
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/ssh-viewer-web.wasm"`).
- **Purity & permissions (code-level discrepancy):** `app.toml` declares `purity = "impure"` and `permissions = ["net.connect"]`, whereas `core/App.roc:157` unconditionally returns `wants = |_model| "{}"` with zero runtime `net.connect` capability requests.
- **Entrypoints, build outputs & tests:** `program/build.sh` emits `program/ssh-viewer.wasm`, `web/build.sh` emits `web/ssh-viewer-web.wasm`, and `stdio/build.sh` emits `stdio/ssh-viewer-stdio`; `core/App.roc` carries 17 inline `expect` checks (including full button-only challenge win/lose paths, S/D/F grades, hint cost/capped debt surviving restart/off/next, state-aware Buttons-row commands verbatim, extra-word rejection, seed-rotated question/option order, forged-snapshot clamping, `next`-after-game-over banking, restart preserving level/banked, failed-connect zero-state-change, mid-challenge and carried-debt snapshot round-trips, and legacy snapshot restore).

From the repository root using the pinned `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/ssh-viewer/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/ssh-viewer/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/ssh-viewer/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/ssh-viewer/stdio/build.sh
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capability protocol (`core/App.roc:157`)**: `wants = |_model| "{}"`
  emits no runtime capability requests under
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  (code-level discrepancy: `app.toml` declares `purity = "impure"` and
  `permissions = ["net.connect"]`).

## Manifest Drift Audit

- **Audit Anchor:** `83413049c149` (`origin/main`)
- **Manifest (`app.toml`):** `id = "ssh-viewer"`, `name = "SSH Viewer"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres` = [`productivity`, `dev-tool`], `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/ssh-viewer"`), `[platforms]` (all 8 standard targets, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/ssh-viewer-web.wasm"`, `purity = "impure"`, `permissions = ["net.connect"]`).
- **Source Verification:** `core/App.roc` (1985 lines) exports `program` (`L89-99`) and `stdio_program` (`L101-110`), defines `wants = |_model| "{}"` (`L156-157`, no `lib.RocCap` import or `net.connect` requests), and contains 17 inline `expect` assertions (`L1526-1923`). Entrypoints `program/main.roc:L10` (`App.program`), `web/main.roc:L10` (`App.program`), and `stdio/main.roc:L10` (`App.stdio_program`) match the manifest.
- **Drift Status:** 1 code-level discrepancy flagged (`app.toml` declares `purity = "impure"` and `permissions = ["net.connect"]`, while `core/App.roc:156-157` unconditionally returns `wants = |_model| "{}"` with zero runtime `net.connect` requests; tracked in bundle `EXPOSITION.md` and `PROPOSED_ISSUES.md`; static producer audit; `compiled_by_producer: false`).
