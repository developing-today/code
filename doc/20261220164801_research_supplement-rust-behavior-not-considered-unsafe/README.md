# Research Supplement: The Rust Reference -- Behavior Not Considered Unsafe (D619-D621)

- **Batch / Track**: `21513-b467` / Track D (`D619-D621`)
- **Primary Sources**:
  - The Rust Reference: Behavior not considered unsafe (`https://doc.rust-lang.org/reference/behavior-not-considered-unsafe.html`)
  - The Rust Reference: Behavior considered undefined (`https://doc.rust-lang.org/reference/behavior-considered-undefined.html`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Safety Boundary

The Rust Reference explicitly distinguishes **memory safety / soundness** (absence of undefined behavior in safe code) from **general program correctness**. A behavior that is undesirable, bug-prone, or operationally hazardous is still permitted in safe Rust if it cannot violate Rust's memory-safety invariants on its own.

Because safe code can trigger every behavior listed below without using an `unsafe` block, **unsafe code authors MUST NOT assume these behaviors cannot occur** when upholding soundness invariants (the classic "leakpocalypse" principle).

## 2. Catalog of Behaviors Permitted in Safe Rust

### 2.1 Deadlocks

Safe Rust permits acquiring synchronization primitives (`Mutex`, `RwLock`, channels, barriers) in cyclic lock orders or re-entering a non-reentrant lock on the same thread, producing permanent blocking (deadlock). Deadlocks violate liveness, not memory safety.

### 2.2 Leaks of Memory and Other Resources

Safe Rust allows leaking heap memory, file descriptors, sockets, and other OS resources:

- Reference cycles via `Rc<RefCell<T>>` or `Arc<Mutex<T>>` prevent reference counts from reaching zero.
- `core::mem::forget` and `Box::leak` are safe functions.
- Therefore, unsafe abstractions (such as scoped threads or arena guards) must never rely on `Drop::drop` executing to preserve memory safety.

### 2.3 Exiting Without Calling Destructors

A process may terminate immediately without running pending `Drop` implementations (for example via `std::process::exit`, `std::process::abort`, double-panic aborts, or external signals). Destructors are best-effort cleanup, not a soundness guarantee.

### 2.4 Exposing Randomized Base Addresses Through Pointer Leaks

Safe Rust allows formatting or converting references/pointers to addresses (e.g., via `{:p}` or `ptr::addr_of!` / pointer-to-usize casts) and emitting them to logs or external outputs. While leaking addresses can weaken Address Space Layout Randomization (ASLR) defenses, it is not undefined behavior in Rust's abstract machine.

### 2.5 Integer Overflow

Arithmetic overflow on built-in integer types is not undefined behavior in safe Rust:

- When compiled with overflow checks enabled (default in debug profiles, or `overflow-checks = true`), signed and unsigned integer overflow panics.
- When compiled without overflow checks (default in release profiles), integer arithmetic wraps in two's complement representation.
- Explicit wrapping, saturating, checked, and overflowing methods (`wrapping_add`, `checked_mul`, `saturating_sub`, `overflowing_shl`, etc.) make intent profile-independent.

## 3. Specification and Design Implications for `developing-today/code`

1. **Soundness vs. Liveness Separation**: Formal specifications should separate safety invariants (no UB regardless of safe caller actions) from liveness/resource invariants (bounded lock acquisition, bounded memory, explicit teardown).
2. **Drop-Independent Invariants**: Any FFI or low-level wrapper must maintain soundness even if a guard object is passed to `mem::forget`.
3. **Profile-Independent Arithmetic**: Protocol parsers, offset calculations, and cryptographic or serialization code should use `checked_*` or `wrapping_*` operations rather than relying on debug-only overflow panics.
4. **ASLR Hygiene**: Avoid logging raw pointer addresses in production diagnostics exposed to untrusted peers.
