# Research Supplement: Rust `std::iter::Peekable<I>` -- Lookahead, Double References & Lazy Side Effects

- **Batch**: `21513-b154` (`offset-producer-seat`)
- **Track / Cells**: Track D (`D202`-`D204`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the Rust standard library documentation for [`std::iter::Peekable`](https://doc.rust-lang.org/std/iter/struct.Peekable.html) ([beta reference](https://doc.rust-lang.org/beta/std/iter/struct.Peekable.html)), covering single-element lookahead buffering, `peek()` double-reference ergonomics, underlying iterator side effects, and trait preservation.

## 2. Buffered Lookahead Contract (`D202`)

`Peekable<I>` is a `#[must_use]` lazy iterator adaptor created by `Iterator::peekable(self)`:

- **`peek(&mut self) -> Option<&I::Item>`**: Inspects the next item without consuming it. If no item is currently buffered, `peek()` calls `self.iter.next()` once and caches the resulting `Option<I::Item>`. Subsequent `peek()` calls return a reference to the cached value without advancing the underlying iterator again.
- **End-of-stream caching**: Once the underlying iterator yields `None`, `Peekable` caches `None` so repeated `peek()` calls return `None` without re-polling a non-fused iterator until `next()` is called.
- **Trait propagation**: `Peekable<I>` implements `Iterator`, `ExactSizeIterator` (when `I: ExactSizeIterator`), and `Clone` (when `I: Clone` and `I::Item: Clone`).

## 3. Double-Reference (`Option<&&T>`) Ergonomics (`D203`)

Because `peek(&mut self)` returns `Option<&I::Item>`, calling `peek()` on an iterator that already yields references (such as `slice.iter()` where `I::Item = &T`) produces `Option<&&T>`:

- Matching against literals requires `Some(&&val)` or dereferencing/copying (`iter.peek().copied()`, which turns `Option<&&T>` into `Option<&T>` for `Copy` references, or `iter.peek().map(|v| **v)`).
- Failing to recognize the extra reference layer is a frequent source of type-mismatch friction in tokenizers and parsers built over `&[u8]` or `&[Token]` slices.

## 4. Lazy Side-Effect and Ownership Hazards (`D204`)

- **Eager pull on first `peek()`**: Calling `peek()` immediately invokes `I::next()` on the wrapped iterator. If the underlying iterator performs I/O, mutates shared state, or reads from a blocking stream, `peek()` triggers that side effect before the caller commits to consuming the item.
- **Borrow-checker lifetime tie**: The `&I::Item` returned by `peek(&mut self)` holds a mutable borrow of the `Peekable` adaptor; callers cannot call `next()` while holding the peeked reference and must extract/copy the decision predicate (or use `next_if` / `next_if_eq`) before advancing.

## 5. Actionable Engineering & Lint Takeaways

1. **Use `next_if` / `next_if_eq` instead of manual `peek()` + `next()` branches in lexers/parsers**: Eliminates redundant match arms and borrow-scope friction.
2. **Avoid wrapping side-effectful or blocking I/O iterators in `Peekable` when lookahead is optional**: Ensure callers understand that `peek()` pulls from the underlying stream immediately.
3. **Prefer `peek().copied()` on `Copy` reference iterators (`slice.iter()`)**: Keeps pattern matches readable without `&&` noise.

## 6. References

- [Rust std::iter::Peekable](https://doc.rust-lang.org/std/iter/struct.Peekable.html)
- [Rust beta std::iter::Peekable](https://doc.rust-lang.org/beta/std/iter/struct.Peekable.html)
