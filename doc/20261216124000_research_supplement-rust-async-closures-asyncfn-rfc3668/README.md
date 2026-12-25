# Rust Async Closures & the `AsyncFn` Trait Family (RFC 3668)

- **Batch**: `21513-b251` (`Track D`, cells `D331`-`D333`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - Announcing Rust 1.85.0 and Rust 2024 (Async Closures & RFC 3668): https://blog.rust-lang.org/2025/02/20/Rust-1.85.0/
  - Rust 2024 & Async Closures Overview: https://rustify.rs/articles/rust-2024-edition-whats-new
  - Rust Language Changes & `AsyncFn` Adoption Guide: https://rustify.rs/articles/whats-new-in-rust-2026

## 1. Motivation: Capturing Borrows Across `.await` Without Boxing

Before Rust 1.85, writing higher-order functions that accepted async callbacks required `Fn(...) -> impl Future<Output = T>` (or boxed `BoxFuture<'static, T>`). That pattern broke down whenever the closure needed to lend a reference to its own captured state into the returned future, because the `Fn` trait signature cannot tie the returned future's lifetime to `&self` or `&mut self` of the closure. Developers were forced into `|x| async move { ... }` workarounds that moved or cloned captured values on every invocation, or heap-allocated boxed futures.

RFC 3668 stabilized native `async || { ... }` closure syntax alongside three prelude traits in **Rust 1.85.0** (February 2025):

- `AsyncFn`
- `AsyncFnMut`
- `AsyncFnOnce`

## 2. Semantics & Edition Independence

| Property          | Legacy `\|x\| async move { ... }`                                                        | Native `async \|x\| { ... }` (Rust 1.85+)                                                              |
| ----------------- | ---------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| Borrowed captures | Returned future cannot borrow from closure captures across `.await` under `Fn` / `FnMut` | Returned future can borrow directly from the closure's captured environment without cloning or boxing  |
| Trait bounds      | `F: Fn(T) -> Fut, Fut: Future<Output = R>`                                               | `impl AsyncFn(T) -> R` (or `AsyncFnMut` / `AsyncFnOnce`)                                               |
| Edition gate      | Any edition                                                                              | **Not edition-gated** -- works on `edition = "2021"` and `edition = "2024"` as long as `rustc >= 1.85` |
| Heap allocation   | Often required `Box<dyn Fn() -> BoxFuture<...>>`                                         | Zero-allocation by default; fully additive and interoperable with existing boxed-future APIs           |

### Example Higher-Order Signature

```rust
async fn process_batch<F>(items: Vec<String>, callback: F)
where
    F: AsyncFn(String) -> Result<(), String>,
{
    for item in items {
        let _ = callback(item).await;
    }
}
```

## 3. Adoption & Library Design Checklist

1. **Update MSRV before adopting**: Crates publishing `async || {}` syntax or `AsyncFn*` bounds must bump `rust-version = "1.85"` in `Cargo.toml`; using `edition = "2024"` is optional and independent.
2. **Prefer `AsyncFn*` for new callback APIs**: Use `AsyncFn`, `AsyncFnMut`, or `AsyncFnOnce` instead of `Fn(...) -> impl Future<Output = T>` so callers can pass borrowing async closures cleanly.
3. **Do not conflate `AsyncFn` with `Fn() -> impl Future`**: `AsyncFn` is a distinct trait hierarchy with lending-capable future association; existing `Fn() -> Fut` bounds continue to work for callers that own or clone captures, allowing gradual migration without breaking downstream crates.
