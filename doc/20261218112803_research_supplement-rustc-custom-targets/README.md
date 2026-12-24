# Research Supplement: `rustc` Book -- Custom Targets (Target Specification JSON)

- Track / Cells: Track I (I454-I456)
- Batch: 21513-b344 (`code-producer-seat`)
- Refs: #21513, #18437, #20785
- Primary Source: [Custom Targets - The rustc book](https://doc.rust-lang.org/rustc/targets/custom.html)

## Defining a Custom Target

When compiling for a platform not yet built into `rustc`, developers can supply a **custom target specification** encoded as a JSON file (typically paired with Cargo's unstable `build-std` feature to compile `core`/`alloc`/`std` for that target).

- **Inspecting reference target JSON**:
  - Host target: `rustc +nightly -Z unstable-options --print target-spec-json`
  - Specific built-in target: `rustc +nightly -Z unstable-options --target=wasm32-unknown-unknown --print target-spec-json`
- **Stability warning**: Target specification JSON properties are unstable and subject to change across compiler releases; projects using custom targets MUST pin their compiler toolchain version.

## JSON Schema Verification

- `rustc` ships a version-matched JSON schema for custom target specifications at `etc/target-spec-json-schema.json` inside the sysroot (`rustc --print sysroot`), or printable via:
  `rustc +nightly -Zunstable-options --print target-spec-json-schema`
- Because both the schema path and properties are unstable, always validate against the schema shipped by the exact `rustc` version performing the build.

## Custom Target Lookup Order (`--target=TARGET`)

When invoked with `--target=TARGET`, `rustc` resolves `TARGET` in strict order:

1. If `TARGET` matches the name of a **built-in target**, use that built-in target.
2. Otherwise, if `TARGET` is a **path to a file**, read that file as a JSON target specification.
3. Otherwise, search the colon-separated directories in the **`RUST_TARGET_PATH`** environment variable from left to right for a file named `TARGET.json`.

## Producer Audit Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Static verification checks: strict ASCII, zero forbidden tokens, clean `git apply --check` against base `c177cd0555ccf858bf90f8b4698625de82cf602d`.
