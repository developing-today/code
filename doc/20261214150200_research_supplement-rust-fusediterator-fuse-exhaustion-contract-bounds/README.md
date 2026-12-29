# Research Supplement: Rust `std::iter::FusedIterator` & `Iterator::fuse()`

- **Batch**: `21513-b163` (`code-producer-seat`)
- **Track / Cells**: Track D (`D214`-`D216`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [FusedIterator in `std::iter` - Rust Documentation](https://doc.rust-lang.org/std/iter/trait.FusedIterator.html) and [Fuse in `std::iter` - Rust Documentation](https://doc.rust-lang.org/std/iter/struct.Fuse.html), explaining the `FusedIterator` contract, why generic APIs should call `.fuse()` rather than bounding on `FusedIterator`, and how `Fuse<I>` behaves with `Default` and `DoubleEndedIterator`.

## 2. The `FusedIterator` Contract (`D214`)

- **Permanent exhaustion guarantee**: `pub trait FusedIterator: Iterator { }` is a marker trait (no additional methods) promising that once `next()` has returned `None`, all subsequent calls to `next()` will also return `None`.
- **Ordinary `Iterator` does not guarantee this**: A plain `Iterator` is permitted to yield `Some(...)` again after returning `None` (for example, polling an intermittent stream or cycling through delimited chunks).
- **Safe trait, not `unsafe`**: Because `FusedIterator` is a safe trait, unsafe code MUST NOT rely on it for memory soundness; its purpose is correctness for higher-level combinators and enabling `Iterator::fuse()` specialization.

## 3. Why Generic Bounds Should Omit `FusedIterator` (`D215`)

- **Call `.fuse()` instead of adding a trait bound**: The standard library explicitly advises: _in general, do not use `FusedIterator` in generic bounds if you need a fused iterator; instead, just call `Iterator::fuse()`_.
- **Zero-cost specialization**: When the underlying iterator already implements `FusedIterator`, the standard library specializes `Fuse<I>` so the extra wrapper becomes a no-op with no runtime flag or performance penalty -- while still allowing non-fused iterators to work seamlessly.

## 4. `Fuse<I>` Composition with `DoubleEndedIterator` & `Default` (`D216`)

- **`DoubleEndedIterator` forwarding**: `Fuse<I>` implements `DoubleEndedIterator` whenever `I: DoubleEndedIterator`, fusing exhaustion across `next_back`, `nth_back`, `rfold`, `try_rfold`, and `rfind`.
- **`Default` caveat**: `Fuse::<I>::default()` delegates to `I::default().fuse()`. If `I::default()` is not an empty iterator (for example, a custom iterator yielding `Some(4)` forever), `Fuse::<I>::default()` will likewise yield elements rather than starting exhausted.

## 5. Actionable Engineering Takeaways

1. **Implement `FusedIterator` on custom iterators that stay exhausted**: It is a single-line marker impl that unlocks zero-cost `.fuse()` for downstream callers and combinators like `FlatMap` and `Flatten`.
2. **Keep public function bounds minimal (`I: Iterator`)**: Call `iter.fuse()` internally whenever an algorithm polls past the first `None` (such as zip-merge loops or `select!`-style consumers).
3. **Never trust `FusedIterator` for `unsafe` invariants**: Treat it as a logical/optimization guarantee only.

## 6. References

- [FusedIterator in `std::iter` - Rust Documentation](https://doc.rust-lang.org/std/iter/trait.FusedIterator.html)
- [Fuse in `std::iter` - Rust Documentation](https://doc.rust-lang.org/std/iter/struct.Fuse.html)
- **Call `.fuse()` instead of adding a trait bound**: The standard library explicitly advises: _in general, do not use `FusedIterator` in generic bounds if you need a fused iterator; instead, just call `Iterator::fuse()`_.
