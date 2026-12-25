# `roc-stdio` — Native `x64musl` Line-Oriented Stdio Platform

`roc-stdio` is a minimal, pure, line-oriented native (`x64musl`) Roc platform
for interactive CLI, pipe, and `DisplayMode::Text` applications.

## Program Contract (`platform.roc`)

```roc
app [program] {
    pf: platform "../roc-stdio/platform.roc",
    world: "../roc-world/package.roc",
}
```

Required `program` record:

```roc
program : {
    init : U64 -> model,
    update : model, Str -> model,
    view : model -> Str,
}
```

## Runtime Guarantees (`host/src/stdio_host.zig`)

- Strictly validates `ID_DISPLAY` (`auto` | `alternate` | `primary` | `text`,
  case-sensitive, defaulting to `auto`); invalid values fail closed with exit
  status `2` and a canonical stderr message without echoing input.
- Passes `@intFromEnum(display_mode)` (`0..3`) to `roc_init` (`init`) on
  startup and writes the initial `view(model)` to stdout.
- Reads newline-delimited lines from stdin (handling both `\n` and `\r\n` as
  lossy UTF-8 sanitization before passing each line to `roc_update`.
  `QUIT` line so PTY callers do not hang awaiting EOF.
- Caps individual input lines at 1 MiB (`MAX_LINE_BYTES`), exiting with status
  `1` if a line exceeds the limit to prevent unbounded memory growth.
- Strips ANSI escape sequences (CSI, OSC, DCS/APC/PM/SOS, and 2-byte ESC),
  stray `0x1B` bytes, UTF-8 C1 controls (`U+0080..U+009F`, including `0xC2 0x9B`
  C1 CSI), and lone raw `0x9B` at the stdout boundary while preserving valid
  well as a final non-empty line without a trailing newline at EOF), applying
  lossy UTF-8 sanitization (`sanitizeUtf8Lossy`) before passing each line to
  `roc_update(model, line)`.
- Exits cleanly (`0`) after rendering the response to a `quit`, `/quit`, or
  `QUIT` line (trimmed of ASCII spaces/tabs/CR) so PTY callers do not hang
  awaiting EOF.
  well as a final non-empty line without a trailing newline at EOF), exits
  cleanly (`0`) after rendering the response to `quit`, `/quit`, or `QUIT`,
  and exits `2` on `roc_crashed` after writing `[crash] ...` to stderr.
- Caps individual input lines at 1 MiB (`MAX_LINE_BYTES = 1024 * 1024`) to
  prevent unbounded memory growth.
- Strips ANSI CSI/OSC/DCS/APC/PM/SOS escape sequences, stray `0x1B` bytes,
  UTF-8 C1 controls (`U+0080..U+009F`, including `0xC2 0x9B` C1 CSI), and
  lone raw `0x9B` bytes at the stdout boundary while preserving valid
  multi-byte UTF-8 sequences.
- Uses proper Roc C-ABI reference counting (`abi.increfBox` / `RocStr.decref`)
  with zero host imports or dynamic library dependencies (fully static `x64musl`
  ELF binary). Internal Roc runtime hooks (`roc_alloc`, `roc_dealloc`,
  `roc_realloc`, `roc_dbg`, `roc_expect_failed`, `roc_crashed`) are exported
  with hidden visibility; `roc_dbg` and `roc_expect_failed` write `[dbg]` /
  `[expect]` lines to stderr, and `roc_crashed` writes `[crash] <message>` to
  stderr and exits with status `2`.
  ELF binary).

## Building & Running the Smoke Test

- Strictly validates `ID_DISPLAY` (`auto`, `alternate`, `primary`, or `text`;
  status `2` and the canonical stderr message
  `world: ID_DISPLAY must be one of: auto, alternate, primary, text\r\n`
  (never echoing input).
  `2=primary`, `3=text`) on startup and writes the initial `view(model)` to
- Strictly validates `ID_DISPLAY` (`auto`, `alternate`, `primary`, `text`;
  unset or empty defaults to `auto`). Any other value fails closed with exit
  status `2` and stderr
  `world: ID_DISPLAY must be one of: auto, alternate, primary, text`.
- Calls `roc_init(@intFromEnum(display_mode))` (`0=auto`, `1=alternate`,
  `2=primary`, `3=text`) on startup and writes the initial `roc_view(model)` to
  stdout.
Required `program` record (provided to the Zig host via `roc_init`,
`roc_update`, and `roc_view` in `host/src/roc_platform_abi.zig`; the 6
intentional app deltas versus `roc-world` are enforced by
`pkgs/id/scripts/roc_abi_check.py` and `pkgs/id/scripts/roc-abi-deltas.json`):
```bash
bash pkgs/id/examples/roc-stdio/build-host.sh
bash pkgs/id/examples/roc-stdio/test/smoke.sh
```
  memory growth (oversize lines, stdin/stdout I/O errors, or OOM exit with
  status `1`).
- Strips ANSI CSI/OSC/DCS/APC/PM/SOS and 2-byte ESC sequences, stray `0x1B`
  bytes, UTF-8 C1 controls (`U+0080..U+009F`, including `0xC2 0x9B` C1 CSI),
  and lone raw `0x9B` bytes at the stdout boundary while preserving valid
  2/3/4-byte UTF-8 sequences.
