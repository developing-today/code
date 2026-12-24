# Research Supplement: rustc `-Z staticlib-rename-internal-symbols`

- Batch: `21513-b556` (Track I, items `I736-I738`)
- Tracking: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Sources:
  - The Rust Unstable Book (`staticlib_rename_internal_symbols`): `https://doc.rust-lang.org/nightly/unstable-book/compiler-flags/staticlib-rename-internal-symbols.html`
  - Upstream rust-lang/rust commit log (COFF support, `rust-lang/rust#160679`): `https://rust.googlesource.com/rust/+/41fede0c0b7081dc7c6c973b170142ce8e9674cf%5E`

## 1. Problem Statement: Linking Multiple Rust `staticlib` Archives

When a C, C++, Swift, or Go host binary links two or more independently compiled Rust `staticlib` (`.a` / `.lib`) archives, the system linker frequently fails with duplicate symbol errors. Even if each `staticlib` exports distinct `#[no_mangle]` FFI entry points, both archives bundle their own copies of the Rust standard library (`std`, `core`, `alloc`), panic/unwind runtime shims, and shared dependency crates whose internal symbols share identical un-namespaced or identically mangled names.

## 2. Mechanism of `-Z staticlib-rename-internal-symbols`

When building a crate with `crate-type = ["staticlib"]`, enabling `-Z staticlib-rename-internal-symbols` instructs `rustc` to rewrite all non-exported Rust-internal symbols in the produced static library by appending a deterministic `_rs{hash}` suffix:

- **Exported FFI Surface Preserved**: Explicitly exported symbols (such as `#[no_mangle]` or `#[export_name = "..."]` entry points) keep their exact ABI names so C/C++ callers link without changes.
- **Internal Symbols Isolated**: Non-exported Rust runtime, standard library, and internal crate symbols receive a per-build `_rs{hash}` suffix, preventing cross-archive linker collisions when multiple Rust `staticlib` artifacts are linked into the same final executable or shared library.
- **Object Format Support**: Originally introduced for ELF/Mach-O targets and extended to Windows COFF object archives (`rust-lang/rust#160679`).

## 3. Usage and Build Trade-offs

Invoke via nightly `RUSTFLAGS`:

```bash
RUSTFLAGS="-Z staticlib-rename-internal-symbols" cargo +nightly build --release
```

Key operational trade-offs:

1. **Binary Size Duplication**: Each independently built `staticlib` still embeds its own copy of `std` and common dependencies; renaming resolves link-time collisions but does not deduplicate code sections across archives.
2. **Global Runtime State Isolation**: Because each archive carries its own renamed internal runtime symbols (allocator hooks, panic hooks, thread-local storage keys, global loggers), runtime state is not shared across separate `staticlib` boundaries.
3. **Debugging and Symbolication**: Stack traces and profilers will show `_rs{hash}`-suffixed internal symbols, so symbolication pipelines should retain full DWARF/PDB debug info produced alongside each archive.

## 4. Engineering Relevance for `developing-today/code`

- **Polyglot FFI Packaging**: Whenever Rust components in `developing-today/code` are embedded as `staticlib` artifacts into third-party C/C++ or mobile host builds alongside other Rust SDKs, `-Z staticlib-rename-internal-symbols` offers a compiler-native alternative to fragile post-build `objcopy --prefix-symbols` scripts.
- **Single-Workspace Alternative**: For internal polyglot builds controlled within one repo, aggregating all Rust FFI exports into a single workspace `staticlib` crate remains preferred to avoid duplicated `std` footprint and split global allocator/panic state.
