# `roc-stdio` — Native `x64musl` and `arm64musl` Line-Oriented Stdio Platform

`roc-stdio` is a minimal, pure, line-oriented native (`x64musl` or `arm64musl`) Roc platform
for interactive CLI, pipe, and `DisplayMode::Text` applications.

## Program Contract ([`platform.roc`](platform.roc))

```roc
app [program] {
    pf: platform "../roc-stdio/platform.roc",
    world: "../roc-world/package.roc",
}
```

Required `program` record (provided to the Zig host via `roc_init`,
`roc_update`, and `roc_view` in
[`host/src/roc_platform_abi.zig`](host/src/roc_platform_abi.zig); intentional
platform deltas versus `roc-world` are enforced by
[`../../scripts/roc_abi_check.py`](../../scripts/roc_abi_check.py) and
[`../../scripts/roc-abi-deltas.json`](../../scripts/roc-abi-deltas.json)):

```roc
program : {
    init : U64 -> model,
    update : model, Str -> model,
    view : model -> Str,
}
```

This 3-callback native `x64musl` or `arm64musl` stdio ABI is distinct from the Wasm host
contracts in [`../roc-world/ABI.md`](../roc-world/ABI.md) (Plaza ABI v1) and
[`../roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md) (Web Wasm ABI v1), and
omits capability `wants` negotiation (`plaza_wants` / `web_wants`; see
[`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and
[`ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol)).

## Runtime Guarantees ([`host/src/stdio_host.zig`](host/src/stdio_host.zig))

- Strictly validates `ID_DISPLAY` (`auto`, `alternate`, `primary`, or `text`,
  case-sensitive; unset or empty defaults to `auto`). Any other value fails
  closed with exit status `2` and the canonical stderr message
  `world: ID_DISPLAY must be one of: auto, alternate, primary, text\r\n`
  without echoing client input.
- Calls `roc_init(@intFromEnum(display_mode))` (`0=auto`, `1=alternate`,
  `2=primary`, `3=text`) on startup and writes the initial `roc_view(model)` to
  stdout.
- Reads newline-delimited lines from stdin (handling both `\n` and `\r\n`, as
  well as a final non-empty line without a trailing newline at EOF), applying
  lossy RFC 3629 UTF-8 sanitization (`sanitizeUtf8Lossy`) before passing each
  line to `roc_update(model, line)`.
- Caps individual input lines at 1 MiB (`MAX_LINE_BYTES = 1024 * 1024`) to
  prevent unbounded memory growth; oversize lines, stdin/stdout I/O errors, or
  OOM exit with status `1`.
- Exits cleanly (`0`) after rendering the response to a `quit`, `/quit`, or
  `QUIT` line (trimmed of ASCII spaces, tabs, and CR) so PTY callers do not
  hang awaiting EOF.
- Strips ANSI escape sequences (CSI, OSC, DCS/APC/PM/SOS, and 2-byte ESC),
  stray `0x1B` bytes, UTF-8 C1 controls (`U+0080..U+009F`, including `0xC2 0x9B`
  C1 CSI), and lone raw `0x9B` bytes at the stdout boundary while preserving
  valid 2/3/4-byte UTF-8 sequences and ensuring a trailing newline is emitted.
- Uses Roc C-ABI reference counting (`abi.increfBox` / `RocStr.decref`) with
  zero host imports or dynamic library dependencies (fully static `x64musl` or `arm64musl` ELF
  binary). Internal Roc runtime hooks (`roc_alloc`, `roc_dealloc`,
  `roc_realloc`, `roc_dbg`, `roc_expect_failed`, `roc_crashed`) are exported
  with hidden visibility; `roc_dbg` and `roc_expect_failed` write `[dbg]` /
  `[expect]` lines to stderr, and `roc_crashed` writes `[crash] <message>` to
  stderr and exits with status `2`.

## Building & Running the Smoke Test

```bash
bash pkgs/id/examples/roc-stdio/build-host.sh
bash pkgs/id/examples/roc-stdio/test/smoke.sh
```

The default is `x64musl`. Use `ROC_STDIO_TARGET=arm64musl` with
`build-host.sh` or the CHIP-8 stdio build to select the ARM64 host.
Each target has a separate archive directory. The CHIP-8 test requires
a real executable matching the runner architecture.

```bash
# On a Linux ARM64 host
ROC_STDIO_TARGET=arm64musl nix develop ./pkgs/id --command bash pkgs/id/apps/chip8/stdio/build.sh
node --test pkgs/id/benchmarks/vm/host-bridge.test.mjs
```

## Schedule Registry

- [`vm-bench.yml`](../../../../.github/workflows/vm-bench.yml) builds CHIP-8
  for x86_64 and ARM64 runners before running the three stdio bridge profiles.
- [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml)
  (**Surface 4**, `17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`,
  `#14939`) runs `build-stdio-apps.sh` and `test/stdio-contract.py` across 4
  shards.
- [`.github/workflows/scripts-test.yml`](../../../../.github/workflows/scripts-test.yml)
  (**Surface 4**, `17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`,
  `5–15 min` per-job timeout, `#17379`) runs `test/test_stdio_contract.py`.

These workflows are tracked in
[`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md). Update the registry whenever their schedule or coverage changes.
