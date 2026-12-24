# CHIP-8 Bytecode VM

A platform-agnostic Roc CHIP-8 virtual machine and debugger with 4 KB memory, built-in hex fontset (`0x050..0x09F`), 16 general-purpose registers `V0..VF`, 16-level call stack, 64x32 XOR sprite framebuffer, and clean halt diagnostics (`invalid_opcode`, `stack_overflow`, `stack_underflow`).

- Pure VM logic: `game/Game.roc` (`purity = "pure"`, `permissions = []`)
- `roc-world` target: `program/main.roc`
- `roc-web-wasm` target: `web/main.roc` (`web/chip8-web.wasm`)
- `roc-stdio` line target: `stdio/main.roc`
- Line-mode gateway targets (`line_mode = true`, `default_surface = "screen"`): `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

A debugger can advance the delay and sound timers independently of instructions with `{"kind":"Tick","count":N}` (elapsed 60 Hz ticks; omitted count means one) or the `tick` line command (one tick). Timer values stop at zero. The VM has no implicit wall clock; adapters can supply elapsed ticks without changing instruction-step timing.
