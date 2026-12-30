# Research Supplement: rustc Unstable Flag -- `-Z print-mono-items`

- **Track / Cells**: Track I (`I712-I714`)
- **Batch**: `21513-b538` (`offset-producer-seat`)
- **References**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: The Rust Unstable Book, "`print-mono-items`" (`https://doc.rust-lang.org/beta/unstable-book/compiler-flags/print-mono-items.html`) and Rustc Dev Guide, "Monomorphization" (`https://rustc-dev-guide.rust-lang.org/backend/monomorph.html`)

## 1. Executive Summary

The nightly `rustc` flag `-Z print-mono-items[=lazy|eager]` prints the complete list of monomorphization items (`MonoItem`: concrete instantiated functions, statics, and global assembly items) discovered during monomorphization collection, together with their assigned Codegen Units (CGUs) and linkage visibility (`External`, `Internal`, `ExternalNonGeneric`, etc.). It is a primary diagnostic tool for diagnosing generic monomorphization bloat, unexpected cross-crate codegen duplication, and parallel CGU partitioning imbalances.

## 2. Modes and Output Structure

- **`-Z print-mono-items=lazy`** (or bare `-Z print-mono-items`): Runs the standard lazy collector starting from crate roots (public non-generic functions, `main`, `#[no_mangle]`, `#[used]`, exported statics) and walking reachable call graphs. Mirrors what `rustc` actually compiles in normal builds.
- **`-Z print-mono-items=eager`**: Collects all instantiable non-generic items in the crate (including unreachable private items), useful for compiler testing and verifying collector completeness.
- **Output format**: Emits lines of the form:
  ```text
  MONO_ITEM fn my_crate::parse::<u64> @@ my_crate-cgu.0[Internal]
  MONO_ITEM static my_crate::TABLE @@ my_crate-cgu.1[External]
  ```
  Each line shows the item kind (`fn`, `static`, `asm`), fully qualified concrete type instantiation, target CGU name, and linkage class.

## 3. Diagnostic Workflows for Compile-Time and Binary-Size Audits

1. **Detecting generic instantiation explosion**: Grouping `MONO_ITEM fn` output by base function path reveals which generic helpers (for example, `serde` visitors, async futures, or iterator combinators) are instantiated dozens or hundreds of times across distinct concrete types.
2. **Evaluating `-Z share-generics` and `-C codegen-units`**: Comparing CGU assignments across builds shows whether large monomorphized functions are concentrated in a single straggler CGU (limiting LLVM parallel codegen speedup) or duplicated across CGUs with `Internal` linkage.
3. **Verifying dead-code elimination before LLVM**: Because monomorphization collection runs before LLVM IR generation, checking whether a symbol appears in `-Z print-mono-items=lazy` distinguishes items eliminated by Rust's reachability collector from items passed to LLVM and later stripped by LTO or `--gc-sections`.

## 4. Verification Notes

- Docs-only research supplement (`compiled_by_producer: false`).
- Integrator verification: confirm Unstable Book and Rustc Dev Guide URLs resolve and flag semantics match upstream nightly `rustc`.
