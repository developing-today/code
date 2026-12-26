# Research Supplement: `rustc -Z randomize-layout` (I496-I498)

- **Story**: `Refs #21513` (`Refs #18437`, `Refs #20785`)
- **Batch / Cells**: `21513-b376` / `I496-I498` (Track I)
- **Primary Sources**:
  - The Rust Unstable Book, _randomize-layout_ (tracking issue `#106764`): https://doc.rust-lang.org/beta/unstable-book/compiler-flags/randomize-layout.html
  - Rust Compiler Team Major Change Proposal `#457`, _Add the `-Z randomize-layout` flag_: https://github.com/rust-lang/compiler-team/issues/457

## 1. Purpose and Scope

In Rust, the default `#[repr(Rust)]` representation intentionally leaves struct field order and padding unspecified so the compiler may reorder fields for size, alignment, or niche optimization. Unsafe code that casts pointers across `repr(Rust)` types, transmutes structs, or assumes declaration-order offsets invokes undefined behavior that may go undetected under deterministic builds.

`-Z randomize-layout` is an opt-in nightly compiler flag that changes `rustc`'s layout algorithm for `repr(Rust)` types to randomize field ordering.

## 2. Exempted Representations and Seeding

- **Explicit Layouts Preserved**: Types with explicitly specified layouts -- such as `#[repr(C)]` and `#[repr(transparent)]` -- are **not** affected by `-Z randomize-layout`, preserving FFI and ABI guarantees.
- **Deterministic Seeding**: Companion seeding support (introduced via `rust-lang/rust#91932`) allows separate `rustc` invocations and compilation units to agree on the randomized layout of a type for a given seed while remaining unpredictable to user code across seeds.
- **Zero Impact on Stable Default Builds**: Because it is an opt-in `-Z` flag, stable builds are unaffected unless explicitly invoked on nightly with `RUSTFLAGS="-Zrandomize-layout"`.

## 3. Testing and Verification Workflow

- **Miri Integration**: Running `cargo miri test` with `RUSTFLAGS="-Zrandomize-layout"` (adopted in upstream Rust/ecosystem test suites) surfaces unsound pointer arithmetic, field-offset assumptions, and invalid `transmute` calls that happen to pass under default layout ordering.
- **CI Matrix Strategy**: Pair `-Z randomize-layout` with multiple seeds in nightly CI jobs for crates containing `unsafe` blocks, FFI shims, or custom DST/fat-pointer conversions.

## 4. Architecture and Verification Notes

- Any struct shared across an FFI boundary, serialized by raw byte cast, or accessed via pointer offsets from its first field must carry `#[repr(C)]` or `#[repr(transparent)]` rather than relying on `#[repr(Rust)]`.
- Treat any test failure under `-Z randomize-layout` as a genuine soundness bug in `unsafe` code or an undocumented layout assumption.
  - The Rust Unstable Book, _randomize-layout_ (tracking issue `#106764`): https://doc.rust-lang.org/beta/unstable-book/compiler-flags/randomize-layout.html
  - Rust Compiler Team Major Change Proposal `#457`, _Add the `-Z randomize-layout` flag_: https://github.com/rust-lang/compiler-team/issues/457
