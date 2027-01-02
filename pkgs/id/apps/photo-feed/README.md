# Photo Feed

Multi-platform Roc photo & media feed (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Albums and BLAKE3 content-addressed media references.
- Strict MIME validation (`image/png`, `image/jpeg`, `image/gif`, `image/webp`) and 256 MiB max size enforcement.
- UTF-8 captions, likes, comments, Semantic JSON v1 (`Ui.render_json`), and escape-free `roc-stdio` line CLI.
- **Arcade challenge mode:** 8 escalating rounds over the upload gate and feed counters — which MIME is allowed, which upload is refused and why (bad MIME vs oversize, exact 256 MiB cap, size-checked-before-MIME), and likes/comments counting. The init seed rotates each round's choice order (seed 0, first run, keeps the canonical order) and every later run rotates again via a run variant, so a memorised or revealed digit sequence does not replay across seeds, restarts, quits, or losses. 3 lives, streak scoring (100 + 25/round step + 10/streak; a no-hint perfect run scores 1780), `hint` costs 30 score once per round (15 for a first hint on an eased retry) — any part the score cannot cover is owed from the next correct answer, so a hint is never free, re-reading it on a retry is not charged again, and no new hint is sold while a debt is outstanding (debt capped at 30, surviving restart, quit/lab, and snapshot restore). `next` advances to a harder round after a win (win escalates) and retries the same round eased after a loss (loss never escalates); a wrong answer withholds the correct choice and explanation until the round is cleared or the game is lost, so the retry is a real guess. Every view/reply shows the `GOAL`/`SCORE`/`DANGER`/`GRADE` HUD (`DANGER: last life!` on the final life, `GRADE -` until the game ends) and a state-aware button row for host default controls, the text box, and the Quake terminal — idle `Buttons: [Challenge] [List] [Help] [Quit]`, question open `Buttons: [1] [2] [3] [4] [Hint] [Lab] [Help]` (`[Hint]` omitted while a debt blocks it), feedback `Buttons: [Next] [Lab] [Help]`, won/lost `Buttons: [Challenge] [Lab] [Help]` — every bracketed label parses verbatim as a command valid in exactly that state, with no dead buttons. Win/lose grades are S/A/B/C/D/F (win: S ≥ 1700, A ≥ 1550, B ≥ 1450, else C; lose: D ≥ 600, else F).

## Arcade commands

`challenge` (or `play`/`restart`) starts a new rotated run, preserving the feed and carrying any unpaid hint debt in; answer with `answer <n>` or a bare `1`-`4` while a question is open; `hint`, `next` after answering, and `quit`/`lab` to leave the arcade back to the feed (debt and run count are kept in the idle state, so quitting launders neither; `quit` while idle still exits as before; bare digits while idle stay `unknown_command`). Commands are case-insensitive, while caption/album/comment text keeps its case. Junk or invalid input — unknown commands, stray arguments to no-argument commands, out-of-range answers, `next`/`hint` with no open question, missing caption/album/comment text, liking/commenting a missing id, unknown JSON kinds — is a loud `ERROR: …` reply with zero state change, the events (steps) counter and outcome included. All feed commands (`caption`, `album`, `like`, `comment`, `list`, `help`) and records are unchanged when idle, and feed commands during a run do not disturb it. Snapshots stay `IG1` with additive `arcade` (`phase:round:score:lives:streak:hint:last_win:hint_debt:runs`) and `seed` fields, both omitted at their defaults (idle/no-debt/no-runs, seed 0) so the default encode and canonical legacy IG1 snapshots restore and re-encode byte-identically; legacy snapshots without the fields restore to an idle arcade in the canonical seed-0 order, and the legacy 7-/8-field arcade forms restore with zero hint debt/runs. Structurally impossible arcade states in a snapshot (round outside 1–8, lives above 3, score/streak outside the reachable range for the rounds cleared, won before round 8, debt without a hint, a full streak with a life already lost, extra fields, …) restore to an idle arcade with the feed preserved instead of crashing or minting points; an idle state may carry only a hint debt and a run count.

## Platforms and verification

Declared in `app.toml` and `core/App.roc`:

- **Identity & genres:** `id = "photo-feed"`, `name = "Photo Feed"`, `version = "0.1.0"`, `primary_genre = "social"`, `genres = ["social", "collaboration"]`
- **Program & web interface:** `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/photo-feed"`), `wasm_bundle = "web/photo-feed-web.wasm"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`)
- **Purity, permissions & wants:** `app.toml:22-23` declares `purity = "impure"`, `permissions = ["media", "blob.put"]`; `core/App.roc:883-892` wraps `id_raw_wants` with `OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))` and emits `{"v":1,"subscribe":[],"requests":[]}` when `model.local_only` is true or `{"v":1,"subscribe":["media"],"requests":[]}` in live mode per [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) (subscribing to `media` events unless launched in offline preview mode, without emitting `blob.put` requests) and defines 20 inline `expect` tests (`L1118-1571`; `records` `L894-900`, `snapshot` `L915-928`, `restore` `L930-931`) (feed, MIME/size refusal, snapshot, arcade win and lose playthroughs via buttons/text, hint/next/lab, mid-challenge snapshot + legacy IG1 restore, idle preservation, plus regressions for hint debt/withheld reveal, seed rotation + seed snapshot, state-aware button labels/case-insensitive commands/rotated restart, tampered-snapshot/grade-band handling, junk-input zero-change, debt surviving restart/quit/restore with the hint cap, eased loss + revealed-answer non-replay, and byte-identical default/legacy encodes with reachable-state snapshot bounds)
- **Build scripts:** `program/build.sh`, `web/build.sh`, and `stdio/build.sh` are standalone build scripts (invoking `roc build`, `wasm-opt`/`wasm-tools`, and `wasm-size-budget.sh` directly rather than `build-midway.sh`).

From the repository root inside the pinned `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/photo-feed/core/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/photo-feed/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/photo-feed/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/photo-feed/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/photo-feed/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/photo-feed/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/photo-feed/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app photo-feed
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program`, `core/App.roc:135-145`) targeting the Wasm32 8-callback Plaza ABI v1 (16 `plaza_*` exports plus `memory`, `plaza_abi_version() -> 1`, and paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md)
  ([`#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`, `core/App.roc:135-145`) targeting the Web Wasm ABI v1 (14 `web_*` exports plus `memory`, `web_abi_version() -> 1`, 12 required and 2 optional diagnostic exports) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program`, `core/App.roc:147-152`) targeting the native `x64musl` and `arm64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capabilities (`core/App.roc:883-892`)**: wraps `id_raw_wants` with
  `OptionalCap.filter_wants_caps` and emits
  `{"v":1,"subscribe":[],"requests":[]}` when `model.local_only` is true (offline preview seed `18446744073709551615`),
  otherwise `{"v":1,"subscribe":["media"],"requests":[]}` per
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md);
  `app.toml:22-23` declares `purity = "impure"` and `permissions = ["media", "blob.put"]`
  (currently subscribing to `media` without emitting `blob.put` requests).

## Offline preview

Launch with seed `18446744073709551615` (U64 max) to use seed-zero rules without live subscriptions or requests. Try `album Travel` as participant 1. Offline snapshots carry `"local_only":true` alongside the usual saved data. Ordinary launches and older saves keep their live subscriptions.

## Scheduled CI coverage

Automated CI verification and scheduled checks for `pkgs/id/` apps are cataloged in [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md), enforced by [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (daily at `08:41 UTC` via `41 8 * * *` plus `workflow_dispatch`) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (daily at `07:17 UTC` via `17 7 * * *` plus `workflow_dispatch`), and follow [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md).

### Manifest (`app.toml`) Audit

- **Audit run:** `2027-01-02T18:11:05Z` / `2027-01-02T12:11:05-06:00` (`origin/main` `07d249ffe1dc`; model: `Gemini (executing runtime exposes only the generic model name Gemini)`; seed: `Gemini|2027-01-02T18:11:05Z|2027-01-02T12:11:05-0600`; `compiled_by_producer: false`)
- **Source parity (`core/App.roc`, 1,577 lines, 20 inline `expect` checks at `L1118-1571`):** `app.toml` identity, genres, 8 supported platforms, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/photo-feed-web.wasm"`, and standalone build scripts match source.
- **Capability note:** `app.toml:23` declares `permissions = ["media", "blob.put"]`, while `core/App.roc:883-892` (`wants` / `id_raw_wants`) only subscribes to `["media"]` and always emits `"requests":[]` (no `blob.put` request emitted; tracked in series `EXPOSITION.md` and `PROPOSED_ISSUES.md`).
