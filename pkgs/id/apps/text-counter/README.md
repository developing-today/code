# Text Counter

Enter `count` followed by pasted text to see its word, character, sentence, paragraph, and line counts, reading time at 200 words per minute, speaking time at 150 words per minute, and the most frequent word. For example, `count The quick brown fox jumps over the lazy dog. The dog was not amused.` reports 14 words, 68 characters, 2 sentences, 1 paragraph, 1 line, a 4.2 second reading time at 200 wpm, a 5.6 second speaking time at 150 wpm, and "the" as the top word with 3 occurrences.

Word frequency lowercases ASCII letters (`A`–`Z`) and strips edge ASCII punctuation (`.`, `,`, `!`, `?`, `;`, `:`, quotes, brackets), so "(Dog.)" and "dog" count as the same word; a token of pure punctuation keeps its form instead of collapsing to empty. Sentences are counted from tokens ending in `.`, `!`, or `?`. Characters count UTF-8 bytes across whitespace-separated tokens plus the single spaces between them. Inputs are capped at 4,000 UTF-8 bytes and multiline inputs are rejected, so each valid submission is one paragraph on one line. Invalid entries preserve the previous word list in state but clear the rendered output lines (`ok = False`) until the next valid command.

## Hosts and checks

Use `example` to try it, `help` to show usage, and `reset` to start over. Each host uses the same pure Roc program and requests no permissions (`wants` returns `"{}"`). A host can save the snapshot string, which is `""` when empty or `"count "` followed by the single-space-joined tokens (`restore` replays strings starting with `"count "` and resets otherwise). Once a challenge has started, the snapshot instead encodes the full challenge state (set, round, score, banked score, tries, streak, hint/active/ok flags, guess, restart attempt, seed, any counted words, and the message) as a `challenge2|...` string that `restore` parses back exactly. Legacy `""`, `"count ..."`, and first-pass `"challenge|..."` snapshots restore unchanged (guess/attempt/seed default to 0). Restore validates the state against what play can reach — a finished set must be at round 5, score/banked must lie within the hint-only floor and perfect-play ceiling for the sets/rounds completed, tries/streak must fit the round — so a forged snapshot cannot bank points never earned; anything outside those bounds resets.

In `app.toml`, `text-counter` (`name = "Text Counter"`, `0.1.0`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`) is declared as a pure `roc-world` program (`source = "program/"`) with a web adapter (`[interfaces.web] mode = "adapter"`, `route = "/text-counter"`, `wasm_bundle = "web/text-counter-web.wasm"`), `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and 8 supported platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`. `core/App.roc` carries 25 inline `expect` checks (`wants = |_model| "{}"` at `core/App.roc:33-34`; see [WANTS_PROTOCOL.md](../../crates/id-caps/WANTS_PROTOCOL.md)).

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory (producing `program/text-counter.wasm`, `web/text-counter-web.wasm`, and `stdio/text-counter-stdio`).

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Challenge mode

The view always shows declared verbatim `Buttons:` rows that are state-aware — each bracket sends exactly the command inside it, and only commands that work in the current state are offered (`Buttons: [challenge] [example] [help] [reset]` before a run, guess/submit/hint/restart rows during a round, next/restart/challenge/help after a set). The same commands work typed in the text box / Quake terminal, and command words are case-insensitive. Two HUD lines always show the goal, score, banked score, round, tries, streak, current guess, live grade, and any `DANGER` (last try, final round below goal, or goal mathematically out of reach).

- `challenge` — start a fresh arcade run: 5 rounds, each asking how many words, characters, or sentences are in a fixed text (counted with the same logic as the lab readout). Typing it mid-round is a free rejection, not a silent wipe. The text bank rotates with set, seed, and restart attempt, so later sets and replays are not the memorised answers again.
- `answer <n>` — guess the count directly. `guess +1` / `guess +10` / `guess -1` / `guess -10` / `guess <n>` step a visible guess for free, and `submit` spends a try on it — the button-only path, with no option list to brute-force. Each round allows 3 tries (2 from set 4), scoring 100 points on the first try, 60 on the second, and 30 on the third, plus a streak bonus of 10 points per consecutive correct round already in the streak. Running out of tries reveals the answer and moves on.
- `hint` — once per round, costs points (25 in set 1, rising 5 per set to a 50 cap) and gives a range the answer lies in plus a first counting step, without revealing the answer. Re-asking re-shows it with no extra charge.
- `restart` — replay the current set preserving the setup (set, banked score, seed, lab words, workspace); only the unbanked score is discarded and the texts rotate.
- `next` — after a set finishes, bank its score and start a harder set: the goal rises 300 → 350 → 400 → 450 → 500 → 550 (cap), the hint price rises, and tries drop to 2 from set 4. Set 99 is the last.

Reach the set goal by the end of round 5 for the `WIN` banner; finishing round 5 below it shows the `LOSE` banner. Either way the score earns a grade that shifts with the goal (set 1: S at 500+, A at 400+, B at 300+, C at 200+, D below).

Anti-oracle / anti-farming rules: the lab `count` and `example` are paused during a round (they would count the challenge text with the exact grading logic), and preset save/load plus undo/redo are paused once a challenge has started (they restore whole snapshots and would farm tries or roll back banked score); read-only history/presets/pin/compare/export still work and no longer hide the question. Every rejection — unknown command, extra words, malformed answer/guess, hint/next/restart in the wrong state, guess out of bounds — is a visible notice that consumes no try and leaves the question on screen.

## Workspace commands

- `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets` — manage named presets.
- `history`, `history clear` — list recent calculations (newest first) or clear history.
- `pin a`, `pin b`, `compare` — pin calculations to A/B slots and compare them side by side.
- `undo`, `redo` — step backward and forward through committed calculations.
- `export csv`, `export md`, `export json`, `export graph` — export workspace state.

## Manifest & Platforms

- **Manifest (`app.toml`):** `id = "text-counter"`, `name = "Text Counter"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`.
- **Program:** `[program]` `kind = "roc-world"`, `source = "program/"`.
- **Web interface:** `[interfaces.web]` `mode = "adapter"`, `route = "/text-counter"`, `wasm_bundle = "web/text-counter-web.wasm"`.
- **Platforms:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`.
- **Purity & permissions:** `purity = "pure"`, `permissions = []`; verified against `core/App.roc:33-34` (`wants : Model -> Str` / `wants = |_model| "{}"`; see [WANTS_PROTOCOL.md](../../crates/id-caps/WANTS_PROTOCOL.md)).
- **Verification commands (from repo root):**
  - `nix develop ./pkgs/id --command roc test pkgs/id/apps/text-counter/core/main.roc` (25 inline `expect` checks in `core/App.roc`)
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/text-counter/program/build.sh`
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/text-counter/web/build.sh`
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/text-counter/stdio/build.sh`

## Host ABI & Platform Contracts

See [`roc-world/ABI.md`](../../examples/roc-world/ABI.md), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md), [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig), and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) for the shared host ABI and capability-request contracts. All three standalone `build.sh` scripts reject arguments with exit `2`.

- **`program/main.roc` (`roc-world`):** Binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) with `program = App.program` (`core/App.roc:9-19`; `Panel.keep_status` over `init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`). Built by standalone `program/build.sh` (`--target=wasm32 --wasm-memory=8454144`, `wasm-opt -Os --all-features`, `wasm-tools strip` & `validate`) to `program/text-counter.wasm`.
- **`web/main.roc` (`roc-web-wasm`):** Binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) with `program = App.program` targeting [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md). Built by standalone `web/build.sh` (`--target=wasm32 --wasm-memory=8454144`, `wasm-opt -Os --all-features`, `wasm-tools strip` & `validate`, and `wasm_size_budget`) to `web/text-counter-web.wasm`, matching `app.toml` `wasm_bundle`.
- **`stdio/main.roc` (`roc-stdio`):** Binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) with `program = App.stdio_program` (`core/App.roc:21-30`) targeting the native `x64musl` 3-callback stdio host (`roc_init`, `roc_update`, `roc_view`; see [`roc-stdio/README.md`](../../examples/roc-stdio/README.md) and [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)). Built by standalone `stdio/build.sh` (`--target=x64musl`) to `stdio/text-counter-stdio`.
- **Semantic-surface adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`):** Hosted through the shared `roc-world` program with `default_surface = "semantic"` and `line_mode = true`.
