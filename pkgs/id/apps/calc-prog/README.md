# Programmer calculator (`calc-prog`)

Second app in the Starter Conformance Library calculator family (#21551). It is a pure (L1) Roc app (`version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `purity = "pure"`, `permissions = []`, `wants = |_model| "{}"` in `core/App.roc` with 37 inline `expect` checks) declaring all eight surfaces in `app.toml`: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, with `default_surface = "semantic"`, `line_mode = true`, `[interfaces.web] mode = "adapter"`, route `/calc-prog`, and `wasm_bundle = "web/calc-prog-web.wasm"`.

The register is a bit pattern 8, 16, 32 or 64 bits wide. Every operation wraps modulo 2^width, like a fixed-width machine integer. The value is shown in DEC, HEX, OCT and BIN at once, and `signed` reads the same bits as two's complement.

## Commands

Numbers accept decimal (optionally negative), `0x` hex, `0o` octal and `0b` binary, with `_` separators.

- `set <n>`: load the register
- `and <n>`, `or <n>`, `xor <n>`, `not`
- `add <n>`, `sub <n>`, `mul <n>`, `neg`: wrapping arithmetic
- `shl <k>`, `shr <k>`, `rol <k>`, `ror <k>`: shifts and rotations (`shr` is arithmetic when signed)
- `flip <bit>`: toggle one bit
- `swap`: reverse the byte order within the width
- `width 8|16|32|64`: change the width (the value is truncated)
- `signed`, `unsigned`: change how DEC reads the bits
- `clear`: set the register to 0

128-bit widths and the IEEE-754 float inspector from the research brief are not in this slice.

## Build and test

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
printf 'width 8\nset 0x81\nrol 1\n' | ./stdio/calc-prog-stdio
```
