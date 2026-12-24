# `rustc` Unstable Flag `-Z split-dwarf-kind`

- **Batch**: `21513-b533` (`offset-producer-seat`, Track I, cells `I706-I708`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Unstable Book -- `split-dwarf-kind`, `https://doc.rust-lang.org/beta/unstable-book/compiler-flags/split-dwarf-kind.html`

## 1. Overview and Purpose

`-Z split-dwarf-kind` is an unstable nightly `rustc` compiler flag that selects **how** Split DWARF (Fission) debug information is emitted when Split DWARF is enabled (via `-C split-debuginfo=unpacked` or `-C split-debuginfo=packed` on ELF/Linux targets).

Split DWARF reduces link times and peak linker RAM dramatically on large Rust workspaces by keeping bulky `.debug_info`, `.debug_str`, and `.debug_abbrev` payloads out of the final linked executable; instead, the linker only processes compact skeleton DIEs referencing external DWARF objects.

## 2. Supported Modes (`split` vs. `single`)

| Mode              | Output Artifacts                                                                    | Linker & Build System Behavior                                                                                                                                                                       |
| ----------------- | ----------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `split` (default) | Separate `.o` object file + `.dwo` DWARF object file per codegen unit.              | Linker reads only `.o` (minimal I/O and RAM); debuggers (`gdb`, `lldb`) resolve `.dwo` paths via `DW_AT_GNU_dwo_name` or a merged `.dwp` package.                                                    |
| `single`          | Single `.o` file containing both code sections and `.dwo`-formatted DWARF sections. | Simplifies build systems / remote execution caches (such as Bazel or Buck) that track one object output per compile action while still allowing the linker to ignore `.dwo` sections during linking. |

## 3. Interaction with `-C split-debuginfo` and `llvm-dwp`

`-Z split-dwarf-kind` only takes effect when Split DWARF is active on an ELF target (typically Linux):

```sh
# Unpacked Split DWARF with separate .dwo files (default split mode)
RUSTFLAGS="-C split-debuginfo=unpacked -Z split-dwarf-kind=split" \
cargo +nightly build

# Single-file Split DWARF (keeps .dwo sections inside .o for single-artifact caches)
RUSTFLAGS="-C split-debuginfo=unpacked -Z split-dwarf-kind=single" \
cargo +nightly build
```

### Packaging with `-C split-debuginfo=packed`

When `-C split-debuginfo=packed` is selected, `rustc` invokes a DWARF packaging tool (`dwp` / `llvm-dwp`) to bundle all `.dwo` units into a single `<binary>.dwp` file alongside the executable, allowing deployment or symbol-server archiving without shipping hundreds of individual `.dwo` files.

## 4. Trade-Offs and Operational Notes

- **Debuggers & Path Remapping**: In `unpacked` + `split` mode, moving the build directory breaks debugger `.dwo` lookup unless `-Z remap-cwd-prefix` or `--remap-path-prefix` is configured consistently or artifacts are packed into a `.dwp`.
- **Disk Footprint**: `single` mode avoids doubling file inode counts in large Cargo/Bazel build trees, at the cost of larger `.o` files transferred into the link step (though modern ELF linkers like `lld` and `mold` skip `.dwo` sections quickly).
- **Platform Scope**: Primarily relevant to ELF/DWARF targets (`*-unknown-linux-*`); macOS uses `.dSYM` bundles and Windows uses `.pdb` files rather than Split DWARF.

## 5. Verification Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Integrator verification: check Markdown formatting, verify the Rust Unstable Book URL (`https://doc.rust-lang.org/beta/unstable-book/compiler-flags/split-dwarf-kind.html`), and confirm `split`/`single` mode names against nightly `rustc -Z help`.
