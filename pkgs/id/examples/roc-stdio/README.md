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
  ELF binary).

## Building & Running the Smoke Test

```bash
bash pkgs/id/examples/roc-stdio/build-host.sh
bash pkgs/id/examples/roc-stdio/test/smoke.sh
```
