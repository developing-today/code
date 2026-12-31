# Toolroom

A local presenter for the existing [Lending Desk](../../apps/lending/core/App.roc) Wasm module (`../../apps/lending/web/lending-web.wasm`, built on [roc-web-wasm ABI v1](../roc-web-wasm/ABI.md) with 14 `web_*` exports plus `memory`). Open the generated file in a browser with local JavaScript and WebAssembly enabled. Choose a sample member, pick an item, then check it out or return it. Use **Show** to filter by availability or see only loans for the selected member. **Find equipment** searches by code and name, and combines with that filter without changing the desk. Press Enter on an exact equipment code to focus the matching card, without changing any loan. Hidden cards respect the current filter. The availability download always includes the whole catalog. Reload clears the desk by default. On a private browser, you can explicitly choose **Remember this private desk in this browser** to save checked-out loans locally and restore on reload. **Delete browser copy** leaves current loans intact but removes the saved copy. If another tab has changed the saved copy, this tab stops saving rather than replacing it; reload to pick up the stored desk. Tab updates and deletes are serialized when the browser offers Web Locks. Without that API the observed-stale check still runs, but simultaneous writes can race. This is not a sync mechanism. Private files still work when browser storage is unavailable. **Save private desk file** stores only the active sample loans; **Review private desk file** shows added or removed loans and changed borrowers without listing their codes. Choose **Replace desk** to apply the file exactly, **Add loans only** to keep existing loans and import new ones, or **Keep current loans** to cancel. Add-only import is unavailable when an equipment code is checked out to different borrowers in the two files. It does not import returns or resolve conflicts. If the desk changes during review, choose the file again. Keep these files private because they contain sample borrower codes. The page never uploads private data. Browser-local saving is separate and remains off unless selected.

**Save availability** asks Roc for its public glance records and builds a fresh, script-free snapshot. Only the equipment code, name and availability leave the desk. A status can change after export. The interactive demo contains the sample roster and is not a public status snapshot.

From this directory in the ID shell use the existing toolchains. `build.mjs`
validates `../../apps/lending/web/lending-web.wasm` (`<= 16 MiB` and
`WebAssembly.validate`), bundles `desk.mjs` into `board.html`, and writes the
output `.html` exclusively (`wx`, refusing to overwrite an existing file).

```sh
bash ../../apps/lending/web/build.sh
bash ../../apps/lending/stdio/build.sh
bun build.mjs /tmp/Toolroom.html
bun check.cjs /tmp/Toolroom.html
```

The check needs the project's e2e Playwright and Chromium. It runs offline at desktop and touch widths, compares the export with the native CSV, and opens the downloaded card. It tests a fixed synthetic catalog, including explicit save/reload/restore and refusal of a damaged file without changing open loans. Automatic host persistence, offline conflicts between independent writers and physical readers remain under [#22588](https://github.com/developing-today/code/issues/22588).

The separate `node check-webkit.cjs /tmp/Toolroom.html` check uses
Playwright WebKit on a disposable Fleet runner. It tests the generated
offline artifact's code navigation, checkout/return and borrower-free
availability download against the native CSV at desktop and touch widths.
The WebKit harness loads the unchanged file contents into an offline
page because its Linux runner rejects direct file navigation in that
context. The existing Chromium check retains direct file navigation and
its broader coverage, including Web Locks. Neither test establishes physical-device support or shared sync.

## Host ABI & Platform Contract

- Drives [`../../apps/lending/web/lending-web.wasm`](../../apps/lending/app.toml)
  via `WebWasmApp` ([`desk.mjs`](desk.mjs),
  [`../roc-web-wasm/web/runtime.mjs`](../roc-web-wasm/web/runtime.mjs)) on the
  `14`-export `wasm32` `web_*` contract in
  [`../roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md) (`web_abi_version() -> 1`,
  linear `memory`, `12` required exports + `2` optional diagnostic exports
  `web_error_ptr`/`web_error_len`), distinct from the `16`-export Plaza ABI v1
  in [`../roc-world/ABI.md`](../roc-world/ABI.md) (`plaza_abi_version() -> 1`,
  paired startup profile getters `plaza_compiler_dialect_version() -> 1` for
  `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and from
  the native `x64musl` 3-callback [`roc-stdio`](../roc-stdio/platform.roc)
  platform (`roc_init`, `roc_update`, `roc_view`, built via
  `../../apps/lending/stdio/build.sh` for native CSV parity).
- Matches [`../../apps/lending/app.toml`](../../apps/lending/app.toml)
  (`[program] kind = "roc-world"`, `[interfaces.web] mode = "adapter"`,
  `route = "/lending"`, `default_surface = "semantic"`, `line_mode = true`,
  `wasm_bundle = "web/lending-web.wasm"`, `purity = "pure"`,
  `permissions = []`, across all 8 `supported` platforms): the guest requests
  no host capabilities via `web_wants` (see
  [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and
  [`ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol)).

## Scheduled CI coverage

Scheduled validation for `pkgs/id` is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md), governed for producer patch exchanges by [`patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md), and runs via [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with `5`–`60` minute per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`id roc game`, daily at `07:17 UTC` via `17 7 * * *`, plus `workflow_dispatch`, with `5`–`180` minute per-job timeouts).
