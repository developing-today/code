# Research Supplement: Rust Edition 2024 Unsafe Attributes (`#[unsafe(no_mangle)]`, `#[unsafe(export_name)]`, `#[unsafe(link_section)]`)

- **Track / Cells**: Track D (`D346`-`D348`)
- **Batch**: `21513-b262`
- **Issue Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Additive docs-only research supplement (`compiled_by_producer: false`)

## 1. Executive Summary

Rust Edition 2024 requires symbol- and linker-affecting attributes that can trigger Undefined Behavior outside `unsafe` blocks -- specifically **`#[unsafe(no_mangle)]`**, **`#[unsafe(export_name = "...")]`**, and **`#[unsafe(link_section = "...")]`** -- to be explicitly wrapped in `#[unsafe(...)]`. Previously, bare `#[no_mangle]`, `#[export_name]`, and `#[link_section]` were accepted in `#![forbid(unsafe_code)]` crates despite being capable of causing silent symbol collisions, ABI mismatches, or invalid memory placement at link time.

## 2. Why These Attributes Are Unsafe

1. **`#[unsafe(no_mangle)]`**:
   - Disables Rust's symbol name mangling and exports the item's raw identifier directly into the object file's symbol table.
   - Colliding with an existing C/libc or dependency symbol (e.g., `malloc`, `free`, or another crate's unmangled symbol) can silently redirect calls to the wrong function signature or data layout, causing immediate UB without any `unsafe` block.
2. **`#[unsafe(export_name = "...")]`**:
   - Exports a function or `static` under an arbitrary caller-specified symbol name, carrying the same linker-level symbol collision and ABI-violation hazards as `no_mangle`.
3. **`#[unsafe(link_section = "...")]`**:
   - Places a function or `static` into a custom object-file section (common in embedded firmware, custom linker scripts, and OS boot tables). Placing executable code in a non-executable section, mutable data in a read-only section, or violating linker-script alignment/initialization assumptions produces unsoundness at runtime.

## 3. Migration and Audit Guidance

- **Edition 2024 Compatibility**: In Edition 2021 and earlier, bare forms remain allowed unless the `unsafe_attr_outside_unsafe` lint is enabled; in Edition 2024, bare `#[no_mangle]`, `#[export_name]`, and `#[link_section]` are hard errors.
- **Safety Comments**: Treat every `#[unsafe(...)]` attribute like an `unsafe` block -- attach a concise `// SAFETY:` comment documenting symbol uniqueness guarantees, foreign ABI expectations, or linker-script section contracts.
- **Interaction with `#![forbid(unsafe_code)]`**: Wrapping these attributes in `#[unsafe(...)]` ensures crates auditing for `#![forbid(unsafe_code)]` cannot silently smuggle linker-level UB past automated safety gates.

## 4. Verification Commands (For Integrator / Landing Side)

- Confirm file presence and ASCII/Markdown cleanliness:
  - `git status --short`
  - `python3 -c "import pathlib; t=pathlib.Path('doc/20261216181401_research_supplement-rust-unsafe-attributes-no-mangle-export-name-link-section/README.md').read_text(); assert t.isascii()"`

## 5. Primary Sources

- The rustc Book -- Allowed-by-default Lints (`unsafe_attr_outside_unsafe`): `https://doc.rust-lang.org/rustc/lints/listing/allowed-by-default.html`
- Rust Language Cheat Sheet (`#[unsafe(no_mangle)]`, `#[unsafe(export_name)]`, `#[unsafe(link_section)]`): `https://cheats.rs/`
- Rust Users Forum discussion on `#[unsafe(link_section)]` and embedded linker contracts: `https://users.rust-lang.org/t/lto-removal-of-memory-written-but-not-read-in-embedded-baremetal-app/134194/6`
