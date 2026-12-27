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

- Calls `init(0)` on startup and writes the initial `view(model)` to stdout.
- Reads newline-delimited lines from stdin (handling both `\n` and `\r\n` as
  well as a final non-empty line without a trailing newline at EOF).
- Caps individual input lines at 1 MiB (`MAX_LINE_BYTES`) to prevent unbounded
  memory growth.
- Strips ANSI CSI/OSC/DCS/APC/PM/SOS escape sequences and every `0x1B` byte at
  the stdout boundary, guaranteeing zero `0x1B` bytes on stdout even if a guest
  attempts to emit raw escape codes.
- Uses proper Roc C-ABI reference counting (`abi.increfBox` / `RocStr.decref`)
  with zero host imports or dynamic library dependencies (fully static `x64musl`
  ELF binary).

## Building & Running the Smoke Test

```bash
bash pkgs/id/examples/roc-stdio/build-host.sh
bash pkgs/id/examples/roc-stdio/test/smoke.sh
```
