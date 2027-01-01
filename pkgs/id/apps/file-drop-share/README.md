# File Drop

Share a file by ticket, with a lifetime, a download limit and a BLAKE3 check of every download. `drop report.bin 1MB 1h 3` drops a 1,000,000-byte file for one hour and three downloads and gives the ticket `d1-5e82c663` with the BLAKE3 digest `5e82c663d164c54e4fcdfcd70e3ca464662228bdbad45cce2e0c2bff999064ef`. The first three `get d1-5e82c663` commands succeed, also after a snapshot and restore, and the fourth is refused.

Commands:

- `drop <name> <size> [lifetime] [limit]` drops a file of `size` bytes, written as 2048, 64KB, 1MB, 64KiB or 1MiB, up to 1 MiB. The lifetime runs from `1m` to `7d` and defaults to `1h`; the download limit runs from 1 to 100 and defaults to 3.
- `text <name> <words>` drops the words as a UTF-8 text file with the default lifetime and limit.
- `get <ticket> [digest]` downloads a drop. Each download hashes the bytes again and must match the ticket's digest, and the digest you give, if any.
- `wait <time>` moves the session clock on, from `1s` to `365d` in all.
- `revoke <ticket>`, `list` and `qr <ticket>`, which draws the ticket's `id://drop/` link as a QR code with id-qr.
- `example`, `help` and `reset` work across hosts.
- `challenge` starts Ticket Rush, the arcade mode: 5 escalating rounds about drop sizes (KB vs KiB, MB vs MiB), lifetimes and download limits, with answers computed by the same size and span parsers `drop` and `wait` use. `answer <n>` (or just `<n>`) guesses, 3 tries per round, scoring 100/60/30 by try plus a streak bonus; `hint` costs 25 points once per round and gives a range and a first step; wrong answers say too low or too high, the last try and a below-goal final round raise a DANGER warning, and reaching 300 points by the end of round 5 wins, with an S/A/B/C/D grade either way. `next` banks a finished set and starts a harder one, `again` does whichever fits, and `challenge` restarts a finished run (tapping it mid-round keeps progress instead of wiping it). The view declares a `[Challenge] [Hint] [Next] [Example] [Help] [Reset]` button row with a goal/score/round HUD, and the capitalised buttons work verbatim — only the command word is case-folded, so file and preset names keep their case. Ordinary tool commands are paused while a round is active, because `drop`, `wait` and `get` would print the very byte counts, remaining lifetimes and download counts the round asks about; `quit` forfeits the current set, keeps banked points and drops, and unpauses the tool. Seed 0 sets 1–3 are the original fixed tables; any other seed, and every set from 4 on, generates its numbers from the seed and set so a memorised answer sheet stops working.

A drop made with `drop` holds the bytes of the published BLAKE3 test vectors, where byte i is i mod 251, so its digest can be checked against any BLAKE3 tool; `text` drops hash the words themselves. A ticket names the drop's place in the session and the first eight hex digits of its digest, so a mistyped or stale ticket does not match. The lease ends exactly at its lifetime. A snapshot keeps every drop and the session clock, and restore hashes each drop again and refuses a snapshot whose bytes no longer match their digest. Once a Ticket Rush challenge has started the snapshot gains one additive `challenge` row (set, round, score, banked, tries, streak, hint and active flags; round 0 is a quit) so a run round-trips exactly, including inside the workspace JSON snapshot, and a nonzero seed adds a `seed` row; snapshots from before the challenge mode have neither row and restore unchanged with the challenge idle. Restore rejects challenge rows no real run could have produced (score or banked beyond what the finished rounds and sets allow, impossible streak/tries shapes), and a restored preset that is not a saved `drop`/`text` command is dropped rather than replayed.

The BLAKE3 hash is written in Roc (`core/Blake3.roc`) and checked against the published test vectors; `test-web.mjs` checks the app's digests against an independent JavaScript BLAKE3 for every size where the hash tree changes shape. Transfers are modelled on this device: nothing is sent, and the app makes no network requests.

## Platforms & Capabilities

Declared in `app.toml` and `core/App.roc`:

- **App ID / Metadata:** `file-drop-share` (`name = "File Drop"`, `version = "0.1.0"`, `primary_genre = "social"`, `genres = ["social", "collaboration"]`)
- **Program & Web Adapter:** `[program] kind = "roc-world"` (`source = "program/"`), `[interfaces.web] mode = "adapter"`, `route = "/file-drop-share"`
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "semantic"`, `line_mode = true`
- **Web WASM bundle:** `web/file-drop-share-web.wasm`
- **Capabilities:** `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` in `core/App.roc`; 24 inline `expect` checks in `core/App.roc` and 20 in `core/Blake3.roc`)
- **Build & test scripts:** `program/build.sh`, `web/build.sh`, `stdio/build.sh`, `test-web.mjs`

## Host ABI & Platform Contracts

- **`roc-world` ABI ([`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md)):** `program/main.roc` exposes `App.program` (`[program] kind = "roc-world"`, `source = "program/"`).
- **`roc-web-wasm` ABI ([`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md)):** `web/main.roc` exposes `App.program` (`wasm_bundle = "web/file-drop-share-web.wasm"`, web adapter route `/file-drop-share`).
- **`roc-stdio` target:** `stdio/main.roc` exposes `App.stdio_program` (`default_surface = "semantic"`, `line_mode = true`).
- **Capability & purity contract:** conforms to the [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md); `app.toml` declares `purity = "pure"` and `permissions = []`, matching `wants = |_model| "{}"` in `core/App.roc:115` (zero runtime ABI drift).

## Build and test

Run from the repository root inside the pinned `pkgs/id` Nix shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/file-drop-share/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/file-drop-share/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/file-drop-share/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/file-drop-share/stdio/build.sh
nix develop ./pkgs/id --command node pkgs/id/apps/file-drop-share/test-web.mjs
```

## Manifest Drift Audit

Audited at base `64b6f0b5b7613e24d73da6c3c1af359d9e4597ec` (run `20270101-205715z`, model `Gemini`, `2027-01-01T20:57:15Z` / `2027-01-01T14:57:15-06:00`, seed `Gemini|2027-01-01T20:57:15Z|2027-01-01T14:57:15-06:00`):

- **Manifest:** `app.toml` parses cleanly (`tomllib`).
- **Identity:** `id = "file-drop-share"`, `name = "File Drop"`, `version = "0.1.0"`.
- **Classification:** `primary_genre = "social"`, `genres = ["social", "collaboration"]`.
- **Program & Interface:** `program.kind = "roc-world"`, `program.source = "program/"`, `interfaces.web.mode = "adapter"`, `interfaces.web.route = "/file-drop-share"`.
- **Platforms:** 8 declared (`roc-world, roc-web-wasm, roc-stdio, roc-html, roc-gopher, roc-gemini, roc-telnet, roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/file-drop-share-web.wasm"`.
- **Purity & Permissions:** `purity = "pure"`, `permissions = []`.
- **Source Verification (`core/App.roc`):** `wants = |_model| "{}"` (lines 115-115); **24** inline `expect` blocks.
- **Drift Result:** **0 code/manifest drift** detected between `app.toml` and `core/App.roc`.
