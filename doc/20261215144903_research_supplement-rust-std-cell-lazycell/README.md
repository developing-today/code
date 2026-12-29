# Rust `std::cell::LazyCell`: Single-Threaded Lazy Initialization, Poisoning Semantics, and Mutable Access APIs

- **Batch**: `21513-b210` (Track D, items `D277`-`D279`)
- **Refs**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Source**: [Rust Standard Library -- `std::cell::LazyCell`](https://doc.rust-lang.org/beta/std/cell/struct.LazyCell.html)

## 1. Type Definition and Internal State Machine (`D277`)

`pub struct LazyCell<T, F = fn() -> T>` (stabilized in Rust `1.80.0`) holds a single-threaded value initialized on first access using an `FnOnce() -> T` closure supplied to `pub const fn LazyCell::new(f: F) -> LazyCell<T, F>`.

- Internally, `LazyCell` wraps an `UnsafeCell` holding a three-state enum: `Uninit(F)`, `Init(T)`, and `Poisoned`.
- Because it uses unsynchronized interior mutability (`!Sync`), `LazyCell` incurs zero atomic or mutex overhead and is suited to single-threaded caches, `thread_local!` statics, and local struct fields (use `std::sync::LazyLock` when cross-thread sharing is required).

## 2. Evaluation, Mutation, and Non-Forcing Accessors (`D278`)

| API                                           | Stabilization      | Behavior                                                                                                            |
| --------------------------------------------- | ------------------ | ------------------------------------------------------------------------------------------------------------------- |
| `LazyCell::new(f)`                            | `1.80.0` (`const`) | Constructs an uninitialized `LazyCell` storing initializer `f`.                                                     |
| `LazyCell::force(&cell)` / `Deref`            | `1.80.0`           | Initializes on first access and returns `&T`.                                                                       |
| `DerefMut`                                    | `1.89.0`           | Initializes on first access and returns `&mut T`.                                                                   |
| `LazyCell::force_mut(&mut cell)`              | `1.94.0`           | Explicitly forces initialization and returns `&mut T`.                                                              |
| `LazyCell::get(&cell)` / `get_mut(&mut cell)` | `1.94.0`           | Non-forcing inspection; returns `Some(&T)` / `Some(&mut T)` if initialized, or `None` if uninitialized or poisoned. |
| `From<T>`                                     | `1.96.0`           | Constructs an already-initialized `LazyCell` from `T`.                                                              |

- Associated functions like `LazyCell::force(&cell)` and `LazyCell::get_mut(&mut cell)` take `this: &LazyCell<...>` rather than `self` so they never collide with methods on the dereferenced inner type `T`.

## 3. Panic Poisoning Semantics (`D279`)

- If the initialization closure `F` panics during first evaluation, the panic propagates to the caller and the cell transitions permanently to `Poisoned`.
- All subsequent forcing accesses (`force`, `force_mut`, `Deref`, `DerefMut`) on a poisoned `LazyCell` will immediately panic rather than re-running `F` (which was already consumed as `FnOnce`), whereas `get` / `get_mut` return `None`.

## 4. Usage Checklist

- Prefer `LazyCell` over `LazyLock` inside `thread_local!` or single-threaded structs to avoid unnecessary synchronization.
- Use `LazyCell::get` / `get_mut` in destructors or diagnostics where triggering lazy initialization or panicking on a poisoned cell is undesirable.
  | API | Stabilization | Behavior |
  | --- | --- | --- |
  | `LazyCell::new(f)` | `1.80.0` (`const`) | Constructs an uninitialized `LazyCell` storing initializer `f`. |
  | `LazyCell::force(&cell)` / `Deref` | `1.80.0` | Initializes on first access and returns `&T`. |
  | `DerefMut` | `1.89.0` | Initializes on first access and returns `&mut T`. |
  | `LazyCell::force_mut(&mut cell)` | `1.94.0` | Explicitly forces initialization and returns `&mut T`. |
  | `LazyCell::get(&cell)` / `get_mut(&mut cell)` | `1.94.0` | Non-forcing inspection; returns `Some(&T)` / `Some(&mut T)` if initialized, or `None` if uninitialized or poisoned. |
  | `From<T>` | `1.96.0` | Constructs an already-initialized `LazyCell` from `T`. |
