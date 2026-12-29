# Rust `#[link_name]` Attribute: Explicit Foreign Symbol Import Binding

- **Batch / Cell**: `21513-b629` / Track D (`D832-D834`)
- **Primary Source**: [The Rust Reference -- External blocks (`link_name` attribute)](https://doc.rust-lang.org/reference/items/external-blocks.html)
- **Related Reference**: [The Rust Reference -- Attributes Index](https://doc.rust-lang.org/reference/attributes.html)
- **Scope**: Additive research supplement (`Refs #21513`, `Refs #18437`, `Refs #20785`)

## 1. Purpose and Syntax

Inside a Rust `extern` block, a foreign function or static declaration defaults to importing a native linker symbol matching its Rust identifier. The built-in `#[link_name = "..."]` attribute overrides that symbol name, allowing Rust code to expose an idiomatic or conflict-free Rust identifier while binding to an arbitrary C, assembly, or platform-versioned linker symbol.

```rust
unsafe extern "C" {
    #[link_name = "actual_symbol_name"]
    fn rust_friendly_name(arg: i32) -> i32;
}
```

Common real-world uses include binding to C symbols that collide with Rust keywords (such as `type`, `match`, or `async`), importing platform-suffixed libc symbols (such as macOS `$UNIX2003` or Linux 64-bit `stat64` variants), and disambiguating overloaded or prefixed C/assembly entry points.

## 2. Import vs. Export Symmetry

| Attribute                | Where Applied                                                    | Direction                    | Effect                                                                           |
| ------------------------ | ---------------------------------------------------------------- | ---------------------------- | -------------------------------------------------------------------------------- |
| `#[link_name = "sym"]`   | Foreign `fn` or `static` inside an `extern` block                | **Import** (FFI declaration) | Tells the linker to resolve this foreign declaration against native symbol `sym` |
| `#[export_name = "sym"]` | Rust `fn` or `static` definition                                 | **Export** (symbol emission) | Emits the Rust item under unmangled symbol name `sym` for foreign callers        |
| `#[link_ordinal = N]`    | Foreign `fn` or `static` inside an `extern` block (Windows DLLs) | **Import** (by ordinal)      | Binds to a Windows DLL export by ordinal number rather than symbol name          |

## 3. Operational Caveats and Safety Checks

1. **ABI and Signature Fidelity**: `#[link_name]` performs zero type checking against the foreign library; if the Rust signature, calling convention (`extern "C"`, `extern "system"`), or static mutability disagrees with the actual native symbol, calling or dereferencing it causes immediate Undefined Behavior (UB).
2. **Literal Symbol Naming (`\x01` Prefix Escape)**: On platforms that apply automatic symbol prefixes (such as a leading underscore `_` on macOS or 32-bit Windows `cdecl`), `rustc`/LLVM normally prepends the target's symbol prefix to `link_name` unless escaped according to LLVM conventions. Always verify resolved symbols with `nm` or `objdump` on target platforms.
3. **Mutual Exclusivity**: Do not combine `#[link_name]` with `#[link_ordinal]` on the same external item, and ensure the enclosing `extern` block links the owning native library via `#[link(name = "...")]` or build-script `cargo:rustc-link-lib` directives.

## 4. References

- [The Rust Reference -- External blocks](https://doc.rust-lang.org/reference/items/external-blocks.html)
- [The Rust Reference -- Built-in attributes index](https://doc.rust-lang.org/reference/attributes.html)
