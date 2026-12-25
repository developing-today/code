# Research Supplement: `rustc` `-Z share-generics` Compiler Flag

- **Batch**: `21513-b387` (Track I, cells `I511-I513`)
- **Primary Source**: The Rust Unstable Book, `share_generics` (<https://doc.rust-lang.org/beta/unstable-book/compiler-flags/share-generics.html>)

## 1. Purpose and Mechanism

Rust normally compiles each crate independently and monomorphizes generic functions locally when a downstream crate instantiates them. When multiple crates instantiate the same generic item with identical type arguments (for example `Foo<String>`), each crate would otherwise emit duplicate machine code during codegen and rely on the linker to discard duplicates.

The unstable `-Z share-generics` flag instructs `rustc` to share monomorphized generic instantiations across crate boundaries:

- **Upstream Export**: When an upstream crate already monomorphizes a generic instantiation, it records that instantiation in crate metadata and exports the symbol for reuse.
- **Downstream Reuse**: Downstream crates check upstream metadata before instantiating a generic item; if a matching monomorphization already exists upstream, the downstream crate links against the existing symbol instead of re-generating LLVM IR and object code.

## 2. Build-Time and Linking Trade-Offs

- **Compile-Time Benefit**: Avoiding redundant monomorphization and LLVM optimization work across workspace crates reduces incremental and clean debug build times.
- **Default Behavior**: While the flag itself remains an unstable `-Z` option for explicit override (`-Z share-generics=y` / `-Z share-generics=n`), `rustc` enables generic sharing by default for non-optimized (debug) builds to speed up development cycles.
- **Dynamic Linking Caveat**: Projects using dynamic linking on Windows commonly disable it (`-Z share-generics=n`) to avoid symbol-export and DLL boundary issues with shared monomorphizations.

## 3. Relevance to `developing-today/code`

Multi-crate Rust workspaces with heavy generic usage (async services, storage abstractions, serialization) directly benefit from understanding how `-Z share-generics` trades cross-crate symbol coupling against repeated LLVM codegen work.

## 4. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the Rust Unstable Book URL resolves.
