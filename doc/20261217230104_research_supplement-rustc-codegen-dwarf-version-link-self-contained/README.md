# `rustc` Codegen Options: `-C dwarf-version` and `-C link-self-contained`

- **Batch**: `21513-b319` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I421`-`I423`)
- **Primary Source**: https://doc.rust-lang.org/rustc/codegen-options/index.html
- **Secondary Reference**: https://doc.rust-lang.org/beta/unstable-book/compiler-flags/codegen-options.html
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. `-C dwarf-version=<2|3|4|5>`

`-C dwarf-version` sets the DWARF debug information format version emitted by LLVM when debuginfo is enabled. Passing the version through `-C llvm-args` is not effective because `rustc` sets the DWARF version directly in the generated LLVM IR.

| Value | DWARF Version   | Default Target Notes                                |
| ----- | --------------- | --------------------------------------------------- |
| `2`   | DWARF version 2 | Default on certain platforms such as Android        |
| `3`   | DWARF version 3 | Default on certain platforms such as AIX            |
| `4`   | DWARF version 4 | Default on most platforms including Linux and macOS |
| `5`   | DWARF version 5 | Opt-in newer debug format                           |

DWARF version 1 is not supported. Note that precompiled standard library (`std`/`core`) artifacts distributed with a toolchain retain the DWARF version they were originally compiled with unless rebuilt from source (for example via nightly `-Z build-std`), so mixed DWARF versions across compilation units can appear in the final binary unless the standard library is also rebuilt with the same flag.

## 2. `-C link-self-contained`

`-C link-self-contained` controls whether the linker uses libraries, CRT objects, and linker components bundled with the Rust toolchain instead of relying on system-installed equivalents.

### Coarse Boolean Mode

- `-C link-self-contained=yes` (or `y`, `on`): Use Rust-shipped self-contained linking artifacts.
- `-C link-self-contained=no` (or `n`, `off`): Rely on system-provided libraries and objects.

### Component-Level Modifiers (`+<comp>` / `-<comp>`)

Fine-grained component toggles allow opting specific bundled pieces in or out (for example, `-C link-self-contained=+linker` or `-C link-self-contained=-linker`, where `-linker` is stable on x86_64 Linux):

- **`crto`**: CRT startup/teardown objects (used on targets such as `windows-gnu`, `musl`, and `wasi`).
- **`libc`**: Static `libc` library bundled with the target (such as `musl` and `wasi`).
- **`unwind`**: Bundled unwinding libraries (`libgcc`/`libunwind`).
- **`linker`**: Self-contained linker binary (such as `rust-lld`) shipped with the toolchain.

## 3. Operational Interactions

- Selecting `-C dwarf-version=4` on toolchains or debuggers that lack full DWARF v5 support avoids symbol-parsing failures in older profilers and debuggers.
- Combining `-C link-self-contained` component modifiers with target-specific linker selection lets cross-compilation and reproducible builds isolate CRT, `libc`, unwind, and linker dependencies without requiring a full host C toolchain.

## 4. Verification Checklist (Static Audit)

- Confirm valid `-C dwarf-version` values are `2`, `3`, `4`, and `5` (DWARF 1 unsupported) with accurate platform defaults (`2` Android, `3` AIX, `4` Linux/macOS).
- Confirm `-C link-self-contained` documents Rust-shipped vs. system libraries/objects and component modifiers (`crto`, `libc`, `unwind`, `linker`).
