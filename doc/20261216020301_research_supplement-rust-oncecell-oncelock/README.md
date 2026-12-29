# Research Supplement: Rust `std::cell::OnceCell` and `std::sync::OnceLock`

- **Batch**: `21513-b233` | **Track**: `D` (`D307`-`D309`)
- **Primary Sources**:
  - [Rust std::cell::OnceCell Documentation](https://doc.rust-lang.org/std/cell/struct.OnceCell.html)
  - [Rust std::sync::OnceLock Documentation](https://doc.rust-lang.org/beta/std/sync/struct.OnceLock.html)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. D307 -- Single-Assignment Interior Mutability Model

Stabilized in Rust 1.70.0, `std::cell::OnceCell<T>` (single-threaded) and `std::sync::OnceLock<T>` (thread-safe, usable in `static` items) provide write-once interior mutability over an uninitialized slot that transitions irreversibly (under shared `&self` access) to initialized.

- **Zero-Cost Shared Borrows**: Unlike `Cell<T>` (which requires `Copy` or value replacement) and `RefCell<T>` (which enforces runtime borrow counters), `OnceCell<T>` and `OnceLock<T>` return direct `&T` references without copying or dynamic borrow tracking once initialized.
- **Core API Surface**:
  - `new()` (`const fn`): Creates an empty cell.
  - `get(&self) -> Option<&T>`: Non-blocking read returning `None` if uninitialized.
  - `set(&self, value: T) -> Result<(), T>`: Writes `value` if empty, returning `Err(value)` if already initialized (`OnceLock::set` may block while another thread is initializing).
  - `get_or_init<F: FnOnce() -> T>(&self, f: F) -> &T`: Lazily computes and stores the value; on `OnceLock`, concurrent callers block while exactly one initializer executes.
- **Exclusive Reset (`&mut self` / Ownership)**: `take(&mut self) -> Option<T>` and `into_inner(self) -> Option<T>` extract the stored value and return the cell to an uninitialized state, statically guaranteed safe because `&mut self` or ownership precludes any active `&T` borrows.

## 2. D308 -- Panic, Fallible Init, and Re-Entrancy Semantics

- **Panic Propagation without Poisoning**: If the initializer closure `f` passed to `get_or_init` (or nightly `get_or_try_init`, feature `once_cell_try`) panics, the panic propagates to the caller and the cell remains **uninitialized** so a subsequent call may retry initialization rather than poisoning permanently.
- **Fallible Initialization (`get_or_try_init`)**: Returns `Result<&T, E>`; when `f` returns `Err(e)`, the cell remains uninitialized and the error is returned to the caller.
- **Re-Entrant Initialization Hazard**: Attempting to re-entrantly initialize the same cell from inside its own `f` closure is an error. On `OnceLock`, the current standard library implementation **deadlocks** (though the documentation notes this may change to a panic in the future), whereas `OnceCell` rejects conflicting writes.

## 3. D309 -- Concurrency Guarantees and Spec-Gen Invariants

- **Synchronization Guarantees (`OnceLock<T>`)**: Initialization establishes a happens-before edge between the winning initializer write and all subsequent `get()` / `get_or_init()` reads across threads. `OnceLock<T>` requires `T: Send + Sync` for `Sync`, ensuring shared `&T` references returned to multiple threads are sound.
- **`OnceLock` vs. `LazyLock`**: `OnceLock` decouples the storage site from the initialization closure (ideal when runtime arguments or multiple init sites supply the value, such as CLI config), whereas `LazyLock` binds a single initializer closure at declaration time.
- **Spec-Gen Invariants**: Any Rust static-initialization guideline or code generator using `OnceCell`/`OnceLock` MUST enforce: (1) zero re-entrant calls to `get_or_init`/`set` on the same cell within `f`, (2) explicit handling of `set()`'s `Result<(), T>` when multiple producers race, and (3) `OnceCell` strictly for `!Sync` single-threaded contexts vs. `OnceLock` for `static` / multi-threaded state.
