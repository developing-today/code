# kitty golden fixtures (#13623)

Test-owned, bounded inputs for the presenter-side stills pipeline golden
tests (`../kitty_golden.rs`). No guest or world bytes: both files are
generated once by a lane and checked in.

## Files

- `gradient-16x8.png` (120 bytes): 16x8 RGB gradient, red rising left to
  right (`R = x*255//15, G = 0, B = 128`). Generated with only the Python
  stdlib so no image tooling is needed to reproduce it:

  ```python
  import zlib, struct
  W, H = 16, 8
  rows = []
  for _ in range(H):
      px = bytearray()
      for x in range(W):
          px += bytes([x * 255 // (W - 1), 0, 128])
      rows.append(b"\x00" + bytes(px))
  raw = b"".join(rows)
  def chunk(tag, data):
      body = tag + data
      return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))
  png = (b"\x89PNG\r\n\x1a\n"
         + chunk(b"IHDR", struct.pack(">IIBBBBB", W, H, 8, 2, 0, 0, 0))
         + chunk(b"IDAT", zlib.compress(raw))
         + chunk(b"IEND", b""))
  open("gradient-16x8.png", "wb").write(png)
  ```

- `chafa-16x8-red-gradient.symbols`: headless reference rendering of that
  PNG with chafa 1.18.3 (via `nix run nixpkgs#chafa`):

  ```sh
  chafa -f symbols -s 16x8 --color-space rgb --dither none gradient-16x8.png \
    > chafa-16x8-red-gradient.symbols
  ```

  Four half-block rows of sixteen cells; foreground and background reds
  both rise left to right across the same dark-to-bright gradient the
  pipeline transmits. `kitty +kitten icat` was attempted as the second
  reference but refuses headless use (it needs a live terminal reporting
  pixel sizes: "Terminal does not support reporting screen sizes in
  pixels, use a terminal such as kitty, WezTerm, Konsole..."), so chafa
  is the checked-in reference and the icat attempt is recorded here
  instead of as a fixture.

## Regenerating

Re-run the two commands above; the golden test asserts the structural
shape (row count, monotonic gradient, adjacent-pixel pairing), not exact
bytes, so a newer chafa that renders the same gradient still passes.

## Scheduled verification & fleet registry

- **Workspace test workflow:** [`.github/workflows/id-check.yml`](../../../../../../.github/workflows/id-check.yml) runs on a daily `41 8 * * *` (`08:41 UTC`) schedule and `workflow_dispatch` (`5–60 min` per-job timeouts running the `pkgs/id` workspace test suite, including `id-worlds` golden fixture tests).
- **Fleet schedule registry:** Indexed under Surface 4 in [`doc/fleet-schedule-registry.md`](../../../../../../doc/fleet-schedule-registry.md).

## Host ABI & Platform Contract

Golden render fixtures in `id-worlds` exercise rendering outputs produced alongside Roc guest worlds, browser apps, and native CLI tools executing against three living host ABI contracts (audited at `5ae638acf5e4`):

- **Plaza ABI v1 (`roc-world`):** 16 `plaza_*` exports + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and 8 `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), verified in [`ABI.md`](../../../../examples/roc-world/ABI.md), [`host.zig`](../../../../examples/roc-world/host/src/host.zig), and [`sandbox.rs`](../../../../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`):** 14 `web_*` exports + linear `memory` (`web_abi_version() -> 1`) and the same 8 `roc_*` guest callbacks, verified in [`ABI.md`](../../../../examples/roc-web-wasm/ABI.md) and [`host.zig`](../../../../examples/roc-web-wasm/host/src/host.zig).
- **Native stdio (`roc-stdio`):** 3-callback native `x64musl` and `arm64musl` platform (`roc_init`, `roc_update`, `roc_view`) in [`platform.roc`](../../../../examples/roc-stdio/platform.roc), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Wasm32 linker stack globals (`roc-world` & `roc-web-wasm`):** Built Wasm32 guest modules export linker-managed stack globals (`__stack_pointer`, `__stack_low`, `__stack_high`) alongside linear `memory`, matching the `wasm32-freestanding` host build contract in [`roc-world/ABI.md`](../../../../examples/roc-world/ABI.md) and [`roc-web-wasm/ABI.md`](../../../../examples/roc-web-wasm/ABI.md).
- **Capability governance:** Runtime capability negotiation (`roc_wants`) is governed by [`WANTS_PROTOCOL.md`](../../../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../../../../examples/roc-world/ABI.md#capability-protocol).
