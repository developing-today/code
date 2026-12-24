# Research Supplement: Roc Platform Expressiveness & Wasm Component Interop (Track F §6)

- **Annotates (frozen record)**: `doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md` (§6 _Concrete Roc Language & Platform Expressiveness Proposals_, `R1`–`R7`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Cells covered**: `F4` (Roc platform/application purity boundary & effect isolation), `F5` (Typed capability profiles & per-viewer projections over Plaza ABI v2), `F6` (Wasm Component Model WIT alignment for polyglot hosts)
- **Audit date**: `2026-12-11` (all external primary URLs verified live HTTP 200)

## 1. Purpose & Non-Duplication Boundary

Track F §6 catalogued seven concrete proposals (`R1`–`R7`) for evolving `id`'s Roc platform (Plaza ABI) from stringly-typed JSON capabilities to typed capability profiles, per-viewer projection types, declarative UI/asset-slot DSLs, and binary codecs. This supplement grounds `R1`–`R7` in upstream [Roc Platforms documentation](https://www.roc-lang.org/platforms), the [Roc Tutorial](https://www.roc-lang.org/tutorial), the [roc-lang/roc repository](https://github.com/roc-lang/roc), and the [WebAssembly Component Model](https://component-model.bytecodealliance.org/).

## 2. Roc Platform/Application Boundary & Purity Guarantees (`F4`)

In [Roc's platform architecture](https://www.roc-lang.org/platforms), **applications are 100% pure functional programs** that cannot perform I/O, allocate ambient authority, or call foreign functions directly. All side effects, memory allocators, and host primitives live exclusively in the **platform** (typically implemented in Rust/Zig/C).

- **Why this fits `id`**: Track D's confinement model requires untrusted world logic to have zero ambient access to clocks, RNG, filesystem, or network. Roc enforces this structurally at the language boundary: an application can only request effects that the platform's `Task` / effect modules explicitly expose.
- **Opportunistic Mutation & Memory Reuse**: As described in the [Roc Tutorial](https://www.roc-lang.org/tutorial) and [roc-lang/roc](https://github.com/roc-lang/roc), Roc compiles pure functional updates into in-place mutations via automatic reference counting (Perceus-style reuse analysis) when a value's refcount is 1. For `id` game ticks (`R5`), passing `WorldState` linearly through `step : WorldState, Input -> WorldState` enables zero-copy state transitions without breaking functional purity or deterministic replay.

## 3. Typed Capabilities, Per-Viewer Projections & Binary Plaza ABI (`F5`)

Mapping Track F proposals `R1`–`R6` onto Roc's type system:

| Proposal                          | Current Friction                                                     | Roc Type-Level Mechanism                                                                               | Confinement Benefit                                                       |
| --------------------------------- | -------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------- |
| `R1` Typed Capability Profiles    | Stringly-typed `RocCap` JSON payloads fail only at runtime           | Closed tag unions (`[ReadGraph, EmitAudio, StoreBlob]`) verified at compile time by platform `exposes` | Invalid or undeclared capabilities become compile-time type errors        |
| `R2` Per-Viewer Projections       | Risk of leaking hidden game state (e.g., Poker hands) across viewers | Opaque `Secret a` wrapper type unwrappable only by host-supplied `ViewerId` projection boundary        | Prevents accidental serialization of hidden state into broadcast diffs    |
| `R6` Binary Codec (Postcard/CBOR) | JSON encoding overhead per 60 Hz tick across Wasm boundary           | Roc `Encode`/`Decode` abilities compiled against a compact binary format                               | Cuts per-tick host/guest marshalling overhead while staying schema-driven |

## 4. Alignment with the WebAssembly Component Model (`F6`)

The [WebAssembly Component Model](https://component-model.bytecodealliance.org/) defines **WIT (Wasm Interface Types)** and the **Canonical ABI** for typed, shared-nothing cross-language composition.

- **Shared-Nothing Isolation**: Components cannot share linear memory implicitly; values cross boundaries via Canonical ABI lift/lower rules. This mirrors Roc's platform/app separation and allows `id` to host Roc guests alongside Rust or other Wasm components under a single capability-enforcing host runtime.
- **Interface Stability**: Defining Plaza ABI v2 (`R2`, `R3`, `R4`) in WIT enables mechanical generation of both host bindings (`wasmtime` / `id-runtime`) and guest shims, reducing ABI drift between `pkgs/id` and the starter app library.

## 5. Primary Sources (Verified Live 2026-12-11)

- [Roc Platforms Architecture](https://www.roc-lang.org/platforms)
- [The Roc Programming Language Tutorial](https://www.roc-lang.org/tutorial)
- [roc-lang/roc GitHub Repository](https://github.com/roc-lang/roc)
- [Bytecode Alliance — The WebAssembly Component Model](https://component-model.bytecodealliance.org/)
