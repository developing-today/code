# Hash & Checksum Inspector

Work out the MD5, SHA-1, SHA-256, BLAKE3 and CRC32 of a line of text, check text against an expected value, and see which algorithms can be forged. `hash abc` shows all five digests of `abc`, and `crc32 123456789` gives the CRC32 check value. Command words are case-insensitive and may be bracketed as on the buttons (for example `Play` or `[Play]`); the text being hashed keeps its exact case. Extra words after a no-argument command (`help`, `reset`, `example`, `play`, `hint`, and friends) are refused with an explanation rather than acted on, and unknown commands are named in the refusal. `reset` clears only the current result: workspace, presets, manifest and any challenge are preserved (use `quit`, `manifest-clear` or `unsave` to clear those).

Commands:

- `hash <text>` shows all five; `md5`, `sha1`, `sha256`, `blake3` or `crc32` and the text shows one.
- `verify <expected> <text>` checks the text against an expected value in hex, upper or lower case. Its length names the algorithm: 8 digits for CRC32, 32 for MD5, 40 for SHA-1 and 64 for SHA-256 or BLAKE3, which are both tried.
- `verify-detail <expected> <text>` runs a constant-time hex comparison and reports the first differing hex character and byte offset on mismatch.
- `hex <bytes>` hashes bytes given as pairs of hex digits, with or without spaces, like `hex 61 62 63`.
- `hmac <key> <message>` (both parts required) and `hmac-hex <key-hex> <msg-hex>` compute RFC 2104 / RFC 4231 HMAC-SHA256 over UTF-8 text or even-length hex byte strings.
- `manifest-add <64-hex> <name> <content>`, `manifest-verify`, and `manifest-clear` manage and verify a batch checksum manifest of up to 32 entries (SHA-256 or BLAKE3 digests; safe 1–64 char names `[A-Za-z0-9._-]` without `..`).
- `save <name>`, `load <name>`, `presets`, `unsave <name>`, `history`, `pin`, and `unpin` manage up to 16 saved presets, 16 history entries, and workspace pinning (`id.workspace/v1` JSON snapshots).
- `example`, `help` and `reset` work across hosts.

## Hash Challenge

`play` starts a 5-round quiz over this app's own domain: naming an algorithm from its digest length, picking a tamper-safe choice, spotting a shortened digest among decoys, and judging what CRC32, BLAKE3, HMAC and `verify-detail` results actually prove. The goal, shown every round, is to finish round 5 with at least 3 correct and a life left; the grade is A from 750, B from 600, C from 450, otherwise D. Rounds 1–2 offer 3 choices, rounds 3–5 offer 4, and points rise each round (100–220 in campaign 1) plus a 10-point bonus per point of current streak (a perfect campaign 1 scores 870). You have 3 lives: a wrong answer costs one and moves on (with an explanation), losing all 3 ends the run early, and the view warns `DANGER` on the last life and in the final round. Choice order rotates with the host seed, so replays are not always identical. The view ends with a state-appropriate button row whose labels dispatch exactly as typed: `Buttons: [Play] [Example] [Help]` when idle, `Buttons: [1] [2] [3] [Hint] [Undo] [Quit] [Help]` in rounds 1–2 (with `[4]` added in rounds 3–5), and `Buttons: [Next] [Play] [Quit] [Help]` after a win or loss.

- Answer with a bare `1`, `2`, `3` or `4`, or with `answer <n>`. Out-of-range answers cost nothing and are explained.
- `hint` narrows the current round down for 30 points, once per round. It is never free: with a score below 30 it is refused until you have earned enough.
- Answers are final: `undo` explains that it cannot refund score, lives or hints, take back a revealed answer, or resurrect a finished challenge.
- `next` after a win or loss starts the next campaign: campaign 2 has a harder question set (120–260 points, 1030 for a perfect run), and later campaigns replay it with rotated choices and a small per-answer bonus. `next` mid-game is refused. `play` after a win, loss or quit retries the same campaign rather than dropping back to campaign 1.
- `quit` leaves the challenge and the hash utility is untouched. Utility commands (including `example`) are paused mid-round so they cannot reveal answers; `help` and `reset` still work and preserve the round. Game state rides along in the JSON workspace snapshot (and in `records` as a `game` object); legacy plain-command and pre-game JSON snapshots restore exactly as before, and restored game fields are validated/clamped to reachable states (lives re-derived from round and correct count, score capped by correct answers, inconsistent finished/active states downgraded to idle, undo state never restored).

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
  (`App.stdio_program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
