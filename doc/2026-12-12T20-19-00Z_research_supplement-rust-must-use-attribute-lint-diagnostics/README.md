# Track D Supplement (D100-D102): Rust #[must_use] Attribute, Trait Returns & unused_must_use Lint

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track D (Rust Language & Memory/Type Semantics) -- `D100`, `D101`, `D102`
- **Created**: 2026-12-12T20:19:00Z

## 1. Scope & Motivation

Ignoring the return value of a fallible operation (`Result`), a lazy
computation (`Future`, `Iterator` adapter), a lock guard (`MutexGuard`), or a
pure comparison (`PartialEq::eq`) is a frequent source of silent bugs. Rust's
`#[must_use]` diagnostic attribute (extended to functions in RFC 1940) instructs
the compiler to emit the warn-by-default `unused_must_use` lint whenever such
values are discarded in an expression statement.

## 2. Applicable Targets & Resolution Rules (`D100`)

| Target                                         | Syntax Example                                                  | When `unused_must_use` Fires                                                                                                                      |
| ---------------------------------------------- | --------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Composite Type (`struct`, `enum`, `union`)** | `#[must_use = "this Result may be an Err"] enum Result<T, E>`   | Any expression statement whose type is that type (e.g., `write_message();`)                                                                       |
| **Function / Method / Trait Method**           | `#[must_use = "call .finish()"] fn start() -> Op`               | Any call expression to that function/method whose return value is ignored (inherited by trait `impl`s when placed on a trait method)              |
| **Trait Declaration**                          | `#[must_use = "futures do nothing unless polled"] trait Future` | Any call to a function returning an opaque `impl Trait` or `dyn Trait` whose bounds include that trait (how `async fn` warns when not `.await`ed) |

- **Custom Diagnostic Messages**: Using `#[must_use = "reason"]` appends an
  actionable hint directly to the compiler warning, telling callers _why_ the
  value matters or which method completes the workflow.

## 3. Intentional Discard & Subtle Edge Cases (`D101`)

- **Explicitly Silencing the Lint**: When discarding a `#[must_use]` value is
  genuinely intended, bind it to `let _ = expr;` or pass it to `drop(expr);`.
  Beware a critical drop-timing difference for guards: `let _ = mutex.lock();`
  drops the `MutexGuard` **immediately** at the semicolon, whereas
  `let _guard = mutex.lock();` holds the lock until the end of the enclosing
  lexical scope.
- **Not a Hard Correctness Guarantee**: `#[must_use]` is a _lint_
  (`unused_must_use`), not a linear-type enforcement mechanism -- callers can
  always silence it with `let _ = ...` or `#[allow(unused_must_use)]`, so
  memory safety invariants must never rely solely on `#[must_use]`.

## 4. Operational Best Practices (`D102`)

- **Annotate Pure Builders & State-Machine Tokens**: Put `#[must_use]` on
  builder methods returning a modified `Self`, pure query functions
  (`is_empty`, `len`, `checked_add`), and RAII guards so accidental statement
  drops fail CI (`-D unused_must_use`).
- **Promote `unused_must_use` to `deny` in Workspace Lints**: Configure
  `unused_must_use = "deny"` under `[workspace.lints.rust]` in `Cargo.toml`
  to prevent unhandled `Result` or un-awaited `Future` bugs from merging.

## 5. Primary References

- The Rust Reference -- Diagnostic Attributes (`must_use`):
  https://doc.rust-lang.org/reference/attributes/diagnostics.html
- Rust Standard Library Documentation -- `#[must_use]` Attribute:
  https://doc.rust-lang.org/beta/std/attribute.must_use.html
  | Target | Syntax Example | When `unused_must_use` Fires |
  | --- | --- | --- |
  | **Composite Type (`struct`, `enum`, `union`)** | `#[must_use = "this Result may be an Err"] enum Result<T, E>` | Any expression statement whose type is that type (e.g., `write_message();`) |
  | **Function / Method / Trait Method** | `#[must_use = "call .finish()"] fn start() -> Op` | Any call expression to that function/method whose return value is ignored (inherited by trait `impl`s when placed on a trait method) |
  | **Trait Declaration** | `#[must_use = "futures do nothing unless polled"] trait Future` | Any call to a function returning an opaque `impl Trait` or `dyn Trait` whose bounds include that trait (how `async fn` warns when not `.await`ed) |
  actionable hint directly to the compiler warning, telling callers _why_ the
- **Not a Hard Correctness Guarantee**: `#[must_use]` is a _lint_
