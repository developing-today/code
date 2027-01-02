# Hash & Checksum Inspector

Work out the MD5, SHA-1, SHA-256, BLAKE3 and CRC32 of a line of text, check text against an expected value, and see which algorithms can be forged. `hash abc` gives the SHA-256 `ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad` that FIPS 180-4 publishes, and `crc32 123456789` gives the CRC32 check value `CBF43926`.

Commands:

- `hash <text>` shows all five; `md5`, `sha1`, `sha256`, `blake3` or `crc32` and the text shows one.
- `verify <expected> <text>` checks the text against an expected value in hex, upper or lower case. Its length names the algorithm: 8 digits for CRC32, 32 for MD5, 40 for SHA-1 and 64 for SHA-256 or BLAKE3, which are both tried.
- `verify-detail <expected> <text>` runs a constant-time hex comparison and reports the first differing hex character and byte offset on mismatch.
- `hex <bytes>` hashes bytes given as pairs of hex digits, with or without spaces, like `hex 61 62 63`.
- `hmac <key> <message>` and `hmac-hex <key-hex> <msg-hex>` compute RFC 2104 / RFC 4231 HMAC-SHA256 over UTF-8 text or even-length hex byte strings.
- `manifest-add <64-hex> <name> <content>`, `manifest-verify`, and `manifest-clear` manage and verify a batch checksum manifest of up to 32 entries (SHA-256 or BLAKE3 digests; safe 1–64 char names `[A-Za-z0-9._-]` without `..`).
- `save <name>`, `load <name>`, `presets`, `unsave <name>`, `history`, `pin`, and `unpin` manage up to 16 saved presets, 16 history entries, and workspace pinning (`id.workspace/v1` JSON snapshots).
- `example`, `help` and `reset` work across hosts. Command words are case-insensitive (`HASH abc`, `Play`, `Hint` all work) while payloads — hashed text, HMAC keys, preset/manifest names and content — keep their exact case. `reset` clears the result and any challenge but preserves the setup: seed, presets, manifest, pin and workspace history.

## Hash Challenge

`play` starts a 5-round quiz over this app's own domain: naming an algorithm from its digest length, picking a tamper-safe choice, knowing which algorithms `verify` tries at each digest length, and judging what CRC32, BLAKE3, HMAC, manifest and `verify-detail` results actually prove (no question is a digest you can simply recompute with the utility mid-game). The host seed rotates the choice order (seed 0 keeps the classic order). Rounds 1–2 offer 3 choices, rounds 3–5 offer 4, and points rise each round (100–220 in campaign 1) plus a 10-point bonus per point of current streak. Every challenge screen shows the goal line (finish 5 rounds with at least 3 correct and a life left, with the campaign's grade-A score), `DANGER:` warnings on the last life or when every remaining round must be correct, and a state-aware button row whose bracket contents are verbatim commands — idle offers `Buttons: [play] [hash abc] [help]`, a 3-choice round offers `Buttons: [1] [2] [3] [hint] [quit]` (no dead `[4]`, `[next]` or already-used `[hint]`/`[undo]`), and a finished challenge offers `Buttons: [next] [play] [undo] [quit] [hash abc]`. You have 3 lives: a wrong answer costs one and moves on (with an explanation), and finishing round 5 with lives left — at least 3 correct — wins, with a grade whose thresholds rise per campaign (campaign 1: A from 750, B from 600, C from 450, otherwise D; a perfect campaign 1 scores 870). Losing all 3 lives ends the run early.

- Answer with a bare `1`, `2`, `3` or `4`, or with `answer <n>`. Out-of-range answers (including bare `0` or `5`–`9`) get explicit feedback and cost nothing.
- `hint` narrows the current round down once per round, for 30 points in campaign 1 and 10 more per campaign after that (capped at 80). A hint you cannot yet afford becomes debt taken from your next correct answer, so it is never free.
- `undo` takes back the last answer, restoring score, lives, streak and round — including after a win or loss. Undoing a wrong answer reveals the solution, so re-answering that round earns quarter points; undo is refused after taking the current round's hint, so a hint cannot be carried back for free.
- `next` after a win escalates: campaign 2 has a harder question set (120–260 points, 1030 for a perfect run), pricier hints and a higher grade bar, and later campaigns replay it with rotated choices and a small per-answer bonus. `next` after a loss retries the same campaign (win to escalate), and `next` mid-game is refused.
- `quit` leaves the challenge; the hash utility is untouched, and utility commands also work mid-game without disturbing the round. Game state (including seed, hint debt and revealed flag) rides along in the JSON workspace snapshot (and in `records` as a `game` object); legacy plain-command, pre-game and first-pass game JSON snapshots restore exactly as before, while a forged snapshot whose round/correct/lives/score/undo state no real play could reach drops the challenge to idle and keeps the workspace.

Text is hashed as UTF-8, exactly as typed after the command and one space, so further spaces count. A command line holds at most 16384 UTF-8 bytes (`limit = 16384` in `core/App.roc`) and one line. MD5 and SHA-1 are marked weak because collisions for them are practical, and CRC32 is marked as a checksum: all three catch accidental damage but not deliberate tampering, for which SHA-256 or BLAKE3 should be used.

The hashes come from the pure Roc package [id-hash](../../packages/id-hash/README.md), checked against their published test vectors; `test-web.mjs` checks the app against Node's own MD5, SHA-1, SHA-256 and CRC32 and an independent JavaScript BLAKE3. It makes no network requests.

## Platforms and build

`app.toml` declares `id = "hash-checksum"`, `name = "Hash & Checksum Inspector"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program] kind = "roc-world"` (`source = "program/"`), `[interfaces.web] mode = "adapter"` (`route = "/hash-checksum"`), `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/hash-checksum-web.wasm"`, `purity = "pure"`, and `permissions = []` (`wants = |_model| "{}"`).

Run these commands in the pinned ID build environment, starting in this app's directory:

```sh
roc test core/main.roc        # 45 expect checks in core/App.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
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
  (`App.stdio_program`) targeting the native `x64musl`/`arm64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities & `wants` protocol (`core/App.roc:134-135`)**: defines
  `wants = |_model| "{}"` under
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  (no host subscriptions or capability requests), matching `purity = "pure"`
  and `permissions = []` in `app.toml`.

### Manifest (`app.toml`) Audit

Line-by-line verification of [`app.toml`](app.toml) against [`core/App.roc`](core/App.roc), [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), platform entrypoints, and build scripts:

| Manifest Field                              | Declared Value                                                | Source / Build Verification                                                                                    | Status  |
| :------------------------------------------ | :------------------------------------------------------------ | :------------------------------------------------------------------------------------------------------------- | :------ |
| `[app].id` / `name` / `version`             | `"hash-checksum"` / `"Hash & Checksum Inspector"` / `"0.1.0"` | Matches `app_id = "hash-checksum"` (`core/App.roc:88`) and README title                                        | Aligned |
| `[app].primary_genre` / `genres`            | `"productivity"` / `["productivity", "dev-tool"]`             | Matches multi-algorithm hash/HMAC/manifest utility in `core/App.roc`                                           | Aligned |
| `[program].kind` / `source`                 | `"roc-world"` / `"program/"`                                  | `program/main.roc:2,10` binds `roc-world` platform to `App.program` (`core/App.roc:26`)                        | Aligned |
| `[interfaces.web]`                          | `mode = "adapter"`, `route = "/hash-checksum"`                | Matches web adapter mount and `web/main.roc:2,10` (`App.program`)                                              | Aligned |
| `[platforms].supported`                     | 8 platforms (`roc-world` .. `roc-ssh`)                        | `program/`, `web/`, and `stdio/` (`stdio/main.roc:10` -> `App.stdio_program` at `core/App.roc:33`) all present | Aligned |
| `[platforms].default_surface` / `line_mode` | `"semantic"` / `true`                                         | Semantic panel layout with line commands accepted across all hosts                                             | Aligned |
| `[platforms].wasm_bundle`                   | `"web/hash-checksum-web.wasm"`                                | Matches `--output=hash-checksum-web.wasm` in `web/build.sh:16`                                                 | Aligned |
| `[platforms].purity` / `permissions`        | `"pure"` / `[]`                                               | Matches `wants = \|_model\| "{}"` (`core/App.roc:134-135`); 45 inline `expect` checks                          | Aligned |
