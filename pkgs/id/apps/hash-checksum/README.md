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
- `example`, `help` and `reset` work across hosts.

Text is hashed as UTF-8, exactly as typed after the command and one space, so further spaces count. A command line holds at most 16384 UTF-8 bytes (`limit = 16384` in `core/App.roc`) and one line. MD5 and SHA-1 are marked weak because collisions for them are practical, and CRC32 is marked as a checksum: all three catch accidental damage but not deliberate tampering, for which SHA-256 or BLAKE3 should be used.

The hashes come from the pure Roc package [id-hash](../../packages/id-hash/README.md), checked against their published test vectors; `test-web.mjs` checks the app against Node's own MD5, SHA-1, SHA-256 and CRC32 and an independent JavaScript BLAKE3. It makes no network requests.

## Platforms and build

`app.toml` declares `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]` with `default_surface = "semantic"`, `line_mode = true`, web route `/hash-checksum`, `wasm_bundle = "web/hash-checksum-web.wasm"`, `purity = "pure"`, and `permissions = []` (`wants = |_model| "{}"`).

Run these commands in the pinned ID build environment, starting in this app's directory:

```sh
roc test core/main.roc        # 23 expect checks in core/App.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```
