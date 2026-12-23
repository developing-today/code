# CHIP-8 Bytecode VM

A platform-agnostic Roc CHIP-8 virtual machine and debugger with 4 KB memory, built-in hex fontset (`0x050..0x09F`), 16 general-purpose registers `V0..VF`, 16-level call stack, 64x32 XOR sprite framebuffer rendered as Screen JSON v1, and clean halt diagnostics (`invalid_opcode`, `stack_overflow`, `stack_underflow`).

## Architecture & platforms

- Pure VM logic: `game/Game.roc` (exported via `game/main.roc`)
- `roc-world` target: `program/main.roc`
- `roc-web-wasm` target: `web/main.roc` (bundle: `web/chip8-web.wasm`, web adapter route: `/chip8`)
- `roc-stdio` line target: `stdio/main.roc`
- Supported platforms (`app.toml`): `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & manifest metadata: `default_surface = "screen"`, `line_mode = true`, `purity = "pure"`, `permissions = []`
- Accessibility declaration (`app.toml`): `input_modalities = ["keypad"]`, `timing_pressure = "blocking-wait"`, `colour_dependence = "none"`, `text_alternatives = "full"`

## Commands & debugger protocol

Events with `pid == 0` are ignored. All other events are decoded as JSON first and otherwise parsed as text line commands:

- **JSON commands** (`game/Game.roc`):
  - `{"kind":"LoadHex","hex":"..."}` — load hex-encoded ROM bytes starting at `0x200`
  - `{"kind":"Step","count":N}` — execute `N` instructions (default `1`, capped at `10000`)
  - `{"kind":"Tick","count":N}` — advance delay (`dt`) and sound (`st`) timers by `N` elapsed 60 Hz ticks (default `1`; values stop at `0`)
  - `{"kind":"KeyDown","key":K}` / `{"kind":"KeyUp","key":K}` — set/clear hex keypad key `K` (`0..15`)
  - `{"kind":"Reset"}` — reset the VM preserving the current RNG seed
- **Text commands** (`game/Game.roc`): `step`, `tick`, `reset`, `load`, and `load <hex>`.
- **Stdio session commands** (`stdio/main.roc`): `records` / `regs` / `state` (returns `Game.program.records` JSON) and `quit` / `exit`; other lines are forwarded to `Game.program.update` with `OK pc=... cycles=... halted=... error=...` replies.

The VM has no implicit wall clock; adapters supply elapsed timer ticks explicitly via `Tick` or `tick` without changing instruction-step timing.

## Protocol surface (`wants`, `records`, `snapshot`)

- `wants`: `"{}"` (pure; no host subscriptions or capability requests)
- `records`: JSON object containing `halted`, `error` (`null` or error string), `v` (16 register values), `i`, `pc`, `sp`, `dt`, `st`, `lit_pixels`, `cycles`, and `app_result` (`app_id: "chip8"`, `result_kind: "completion"`, `players: ["vm"]`, `score`: cycle count, `outcome`: `"running"`, `"halted"`, or `"halted_<error>"`, `summary`).
- `snapshot` / `restore`: Version-1 JSON object (`"v_ver": 1`) storing hex-encoded `mem` (trailing zeros trimmed), `v`, `i`, `pc`, `stack`, `dt`, `st`, hex-encoded `keys`, packed hex-encoded `fb`, `cycles`, `halted`, `error`, and `rng`.

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/chip8/program/main.roc
bash apps/chip8/program/build.sh
bash apps/chip8/web/build.sh
bash apps/chip8/stdio/build.sh
```
