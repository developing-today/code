# Track D Supplement (D64-D66): Rust Send/Sync Auto-Traits, PhantomData Variance & !Send Async Guards

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track D (Performance, Concurrency & Systems Runtime) -- `D64`, `D65`, `D66`
- **Created**: 2026-12-12T06:12:30Z

## 1. Scope & Motivation

Rust's data-race freedom rests on two unsafe marker auto-traits -- `Send` and
`Sync` -- combined with lifetime subtyping variance. When authoring FFI wrappers,
custom smart pointers, or multi-threaded `async` state machines, subtle mistakes
in raw-pointer auto-traits, `PhantomData<T>` variance, or holding `!Send` guards
across `.await` points lead to either unsoundness or opaque compiler errors.

## 2. `Send`, `Sync` & `PhantomData` Mechanics (`D64`)

Per The Rustonomicon:

- **`T: Send`**: Safe to transfer ownership of `T` to another thread.
- **`T: Sync`**: Safe to share `&T` across threads (`T` is `Sync` if and only if
  `&T` is `Send`).
- **Auto-trait composition**: A struct is automatically `Send` / `Sync` if all of
  its fields are. Raw pointers (`*const T`, `*mut T`) are intentionally `!Send`
  and `!Sync` to force explicit safety audits.

| `PhantomData` Pattern     | Variance over `T` / `'a`      | Auto-Traits (`Send`/`Sync`) | Typical Use Case                                        |
| ------------------------- | ----------------------------- | --------------------------- | ------------------------------------------------------- |
| `PhantomData<T>`          | Covariant over `T`            | Inherited from `T`          | Owned logical `T` (also informs `dropck`)               |
| `PhantomData<&'a T>`      | Covariant over `'a`, `T`      | Inherited from `&'a T`      | Shared borrow without direct reference field            |
| `PhantomData<&'a mut T>`  | Covariant `'a`, Invariant `T` | Inherited from `&'a mut T`  | Mutable borrow wrapper                                  |
| `PhantomData<fn(T) -> T>` | Invariant over `T`            | Always `Send + Sync`        | Invariance without owning `T` or altering `Send`/`Sync` |
| `PhantomData<*const T>`   | Covariant over `T`            | `!Send` and `!Sync`         | Explicitly opting out of `Send`/`Sync`                  |

Primary references:

- The Rustonomicon -- `Send` and `Sync`: https://doc.rust-lang.org/nomicon/send-and-sync.html
- The Rustonomicon -- `PhantomData` & Variance Table: https://doc.rust-lang.org/nomicon/phantom-data.html

## 3. `!Send` Values Across `.await` Points (`D65`)

Work-stealing async runtimes (such as multi-threaded Tokio) require spawned
`Future`s to be `Send`. Because the compiler generates a state machine storing all
local variables live across an `.await`, holding a `!Send` value -- such as
`std::sync::MutexGuard`, `Rc<T>`, or a raw pointer -- across an `.await` makes
the entire future `!Send` and fails to compile under `tokio::spawn`.

## 4. Concurrency & Type-Safety Guidelines for ID (`D66`)

1. **Scope `std::sync::MutexGuard` Strictly Before `.await`**: Drop synchronous
   lock guards inside a short lexical block `{ let guard = lock.lock(); ... }`
   before awaiting; only reach for `tokio::sync::Mutex` when a lock genuinely
   must span an asynchronous I/O operation.
2. **Use `PhantomData<*const ()>` (or `PhantomData<Cell<()>>`) for Explicit Opt-Outs**:
   Prefer zero-sized `PhantomData` fields to opt a type out of `Send`/`Sync`
   rather than relying on unstable negative trait impls.
3. **Audit `unsafe impl Send/Sync` Against Both Variance and `dropck`**: Whenever
   wrapping `NonNull<T>` or FFI handles, pair explicit `Send`/`Sync` bounds with
   the matching `PhantomData` pattern from the Rustonomicon table and document
   the thread-safety invariant in a `// SAFETY:` comment.
   | `PhantomData` Pattern | Variance over `T` / `'a` | Auto-Traits (`Send`/`Sync`) | Typical Use Case |
   | --- | --- | --- | --- |
   | `PhantomData<T>` | Covariant over `T` | Inherited from `T` | Owned logical `T` (also informs `dropck`) |
   | `PhantomData<&'a T>` | Covariant over `'a`, `T` | Inherited from `&'a T` | Shared borrow without direct reference field |
   | `PhantomData<&'a mut T>` | Covariant `'a`, Invariant `T` | Inherited from `&'a mut T` | Mutable borrow wrapper |
   | `PhantomData<fn(T) -> T>` | Invariant over `T` | Always `Send + Sync` | Invariance without owning `T` or altering `Send`/`Sync` |
   | `PhantomData<*const T>` | Covariant over `T` | `!Send` and `!Sync` | Explicitly opting out of `Send`/`Sync` |
