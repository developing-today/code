# rustc `-C link-dead-code` Codegen Option Research Supplement

- **Batch**: `21513-b497` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I658-I660`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [The rustc book -- Codegen Options (`link-dead-code`)](https://doc.rust-lang.org/rustc/codegen-options/index.html)

## 1. Semantics & Accepted Values

The `rustc` codegen option `-C link-dead-code[=val]` controls whether the linker is instructed to preserve unreachable (dead) functions and data sections instead of garbage-collecting them:

- **Enable (`y`, `yes`, `on`, `true`, or bare `-C link-dead-code`)**: Instructs `rustc` to omit linker dead-code stripping flags (such as `--gc-sections` on ELF linkers or `-dead_strip` on macOS) and keep unreferenced codegen items in the linked artifact.
- **Disable (`n`, `no`, `off`, `false`, default)**: Allows the linker to strip unreferenced sections, minimizing final binary size.

## 2. Historical Role & Modern Coverage Workflows

1. **Legacy gcov / grcov coverage**: Before LLVM source-based coverage (`-C instrument-coverage`) matured, coverage tools like `grcov` relied on `-C link-dead-code` so uncalled functions remained present in the test binary and appeared as 0%-covered lines rather than vanishing from coverage reports.
2. **Linker & binary-size trade-offs**: Keeping dead code increases binary size, link time, and transitive symbol resolution requirements -- occasionally exposing unresolved external symbols from otherwise unreachable `extern` stubs.
3. **Prefer `-C instrument-coverage` today**: Modern Rust code coverage uses `-C instrument-coverage`, which emits coverage mapping metadata cleanly without requiring `-C link-dead-code`.

## 3. Diagnostic & FFI Uses

- **Debugger / symbol inspection**: Temporarily passing `-C link-dead-code` lets engineers inspect generated assembly for helper functions via `objdump`/`nm` without writing dummy call sites.
- **Avoiding accidental symbol pruning**: Do not use `-C link-dead-code` as a permanent fix for FFI or plugin callbacks; mark exported entry points with `#[no_mangle] pub extern "C"` or `#[used]` instead.

## 4. References

- The rustc book, Codegen Options: https://doc.rust-lang.org/rustc/codegen-options/index.html
