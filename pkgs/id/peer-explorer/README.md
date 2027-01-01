# Move changes between ID copies

Open **Compare copies** from Everyday apps. The sample opens automatically.
Choose **Missing from A**, check the list, and download the selected changes
(`id-changes.json`). The JSON includes signed event bytes and the files those
changes cite; individual attached files can also be saved as
`id-<change-id>.bin`. Use a trusted transfer method. There is no encryption in
the downloaded file.

To bring two real copies together on another device, open its bridge export
as A and the transferred JSON as B. Select **All locations** and **All changes**
to see the union. Download it to keep both sets together. Opening that download
as A and the same transfer as B should now show nothing missing from A.
The viewer always writes a separate file and leaves the originals alone.

Narrow the selection by type, then by signing key and individual change.
A saved Willow filter (`id-view.cbor`, canonical CBOR
`["id-willow/v1", "area", <DOMAIN_TAG>, [kind?, author?, id?], null, null]`
with `start` and `end` both `null`, 64-char lowercase hex for `author`/`id`,
and a 1,024-byte upload cap) carries that path but no changes or files.
Missing-from and shared status depend on the two current copies and stay
local. The filter (`.cbor`) and the transfer (`.json`) have different file
formats.

## Contract

Only the data-plane object and blob sets travel. The viewer recomputes
the canonical digest and citation list with the same producer as the hosted
Worker and verifies the generated set before download. Files are deduplicated
by hash and every cited file is included, even if the other copy already has
its bytes. Selection is by signed change ID. Conflicting changes with the
same author and sequence cannot share a download. A narrow selection can
omit earlier changes. This is an inspection and recovery file, not authority
to import a history, proof of chain completeness or a full account backup.
The transfer never includes account state, credentials or server watermarks.
Each input and output is limited to 8 MiB and 2,000 changes.

## Verification on Fleet

Run `node --experimental-transform-types --test pkgs/id/peer-explorer/view.test.ts`
with Node 24 from the repository root. The browser test in this folder uses the
existing ID Explorer build and browser tools.

Run the browser scenario on a Fleet runner from `pkgs/id-explorer`:

```sh
nix-shell starter-tools.nix --arg browser true --run '
  set -eu
  npm install --no-save --no-audit --no-fund playwright-core@1.63.0
  CHROME_BIN="$(command -v chromium)" node ../id/peer-explorer/browser.mjs
'
```

`browser.mjs` takes no arguments (any extra argument throws a usage error) and
also honours `ID_BROWSER_FONTS` (mapped to `FONTCONFIG_FILE`). The scenario
serves only `/try/peers/`, `/try/peers/view.css`, and `/try/peers/main.js`
over `GET` on `https://id.test` and rejects other requests. It transfers the
missing sample change, recombines it with the shared set, and checks an exact
filter round trip at 360×800 (phone) and 1200×800 (desktop) viewports with no
horizontal overflow or page errors.

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).

## Plaza, Web Wasm, and Stdio ABI Cross-References

Signed state exchanged between ID copies runs alongside guest modules built against the pinned Roc platform ABI contracts:

- **Plaza Wasm ABI (`roc-world`):** [`examples/roc-world/ABI.md`](../examples/roc-world/ABI.md) specifies exported linear `memory` and the 16 `plaza_*` host/guest symbols implemented across [`examples/roc-world/host/src/host.zig`](../examples/roc-world/host/src/host.zig), [`examples/roc-world/platform.roc`](../examples/roc-world/platform.roc), and [`crates/id-worlds/src/sandbox.rs`](../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI (`roc-web-wasm`):** [`examples/roc-web-wasm/ABI.md`](../examples/roc-web-wasm/ABI.md) specifies exported linear `memory` and the 14 `web_*` exports implemented across [`examples/roc-web-wasm/host/src/host.zig`](../examples/roc-web-wasm/host/src/host.zig) and [`examples/roc-web-wasm/platform.roc`](../examples/roc-web-wasm/platform.roc).
- **Stdio platform (`roc-stdio`):** [`examples/roc-stdio/platform.roc`](../examples/roc-stdio/platform.roc) exposes the 3 pure guest entrypoints (`roc_init`, `roc_update`, `roc_view`).
- **ABI version & capability governance:** `roc-world` exports `plaza_abi_version() -> 1` plus paired profile getters (`plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`), `roc-web-wasm` exports `web_abi_version() -> 1`, both expose 8 `roc_*` callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), and runtime capability negotiation (`roc_wants`) is governed by [`WANTS_PROTOCOL.md`](../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../examples/roc-world/ABI.md#capability-protocol).
