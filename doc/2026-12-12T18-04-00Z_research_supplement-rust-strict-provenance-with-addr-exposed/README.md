# Track D Supplement (D94-D96): Rust Strict Provenance (with_addr, map_addr) vs Exposed Provenance

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track D (Rust Language & Memory/Type Semantics) -- `D94`, `D95`, `D96`
- **Created**: 2026-12-12T18:04:00Z

## 1. Scope & Motivation

In the Rust Abstract Machine, a raw pointer is not merely an integer address:
it also carries _provenance_ -- metadata tracking which allocation it is
permitted to access and under what aliasing permissions. Casting pointers to
integers (`ptr as usize`) and back (`addr as *const T`) destroys or blurs
provenance, breaking formal verification (Miri) and hardware-tagged platforms
(such as CHERI). Rust 1.84.0 stabilized Strict Provenance and Exposed
Provenance APIs in `std::ptr` to make pointer manipulation explicit.

## 2. Strict Provenance APIs (`with_addr`, `map_addr`, `mask`) (`D94`)

| Method (Stabilized Rust 1.84.0)          | Semantics                                                                                                                         | Primary Use Case                                                           |
| ---------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------- |
| **`ptr.addr() -> usize`**                | Extracts only the integer address portion without exposing provenance                                                             | Alignment checks, hashing, logging, bit-tag inspection                     |
| **`ptr.with_addr(addr: usize)`**         | Constructs a new pointer with address `addr` while **copying `self`'s provenance** (equivalent to `wrapping_offset`)              | Tagged pointers, intrusive containers, aligned-down base pointers          |
| **`ptr.map_addr(f)` / `ptr.mask(mask)`** | Applies a function or bitmask to the address while preserving `self`'s provenance (and fat-pointer metadata for unsized pointees) | Clearing low tag bits (`ptr.mask(!0b11)`) without integer-to-pointer casts |

- **Zero Ambiguity**: Strict Provenance never performs an integer-to-pointer
  cast. Because provenance is always explicitly inherited from `self`, Miri and
  capability architectures can statically and dynamically verify every memory
  access.

## 3. Exposed Provenance APIs (`expose_provenance` / `with_exposed_provenance`) (`D95`)

- **Legacy & FFI Interop**: When interacting with C APIs, syscalls, or MMIO
  registers that pass raw `usize` addresses across boundaries, Rust provides
  `ptr.expose_provenance() -> usize` and `std::ptr::with_exposed_provenance(addr)`
  (semantically equivalent to `ptr as usize` and `addr as *const T`).
- **Ambiguity & Undefined Behavior**: `with_exposed_provenance` asks the
  abstract machine to guess _some_ previously exposed provenance that justifies
  the access. If no valid exposed provenance exists -- or if aliasing rules
  already invalidated the exposed pointer -- dereferencing it is Undefined
  Behavior.
- **MMIO Exception**: Memory outside the Rust abstract machine (e.g., hardware
  MMIO registers disjoint from stack, heap, and statics) is always accessible
  via `with_exposed_provenance`.

## 4. Migration & Soundness Checklist (`D96`)

- **Prefer `addr()` + `with_addr()` / `map_addr()`**: Replace `ptr as usize`
  and `addr as *mut T` in pointer-tagging code with `ptr.map_addr(...)` so
  provenance stays tied to the original allocation.
- **Never Forge Cross-Allocation Pointers**: `with_addr` only changes the
  address; dereferencing the resulting pointer outside `self`'s original
  allocation remains Undefined Behavior even if another live object happens to
  reside at that numeric address.

## 5. Primary References

- Rust Standard Library -- `std::ptr` (Strict Provenance & Provenance Model):
  https://doc.rust-lang.org/std/ptr/index.html
- Rust Standard Library -- `std::ptr::with_exposed_provenance`:
  https://doc.rust-lang.org/std/ptr/fn.with_exposed_provenance.html
- Rust Standard Library -- Primitive Type `pointer` (`with_addr`, `map_addr`, `mask`):
  https://doc.rust-lang.org/std/primitive.pointer.html
  it also carries _provenance_ -- metadata tracking which allocation it is
  | Method (Stabilized Rust 1.84.0) | Semantics | Primary Use Case |
  | --- | --- | --- |
  | **`ptr.addr() -> usize`** | Extracts only the integer address portion without exposing provenance | Alignment checks, hashing, logging, bit-tag inspection |
  | **`ptr.with_addr(addr: usize)`** | Constructs a new pointer with address `addr` while **copying `self`'s provenance** (equivalent to `wrapping_offset`) | Tagged pointers, intrusive containers, aligned-down base pointers |
  abstract machine to guess _some_ previously exposed provenance that justifies
