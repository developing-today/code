# Research Supplement: Rust `std::iter::DoubleEndedIterator` -- Bidirectional Iteration & `rfold`

- **Batch**: `21513-b167` (`code-producer-seat`)
- **Track / Cells**: Track D (`D220`-`D222`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the Rust standard library documentation for [`std::iter::DoubleEndedIterator`](https://doc.rust-lang.org/beta/std/iter/trait.DoubleEndedIterator.html), [`std::iter::Take`](https://doc.rust-lang.org/std/iter/struct.Take.html), and [`std::iter::Map`](https://doc.rust-lang.org/beta/std/iter/struct.Map.html), detailing bidirectional `next`/`next_back` semantics, right-associative folding (`rfold` / `try_rfold`), and stateful or length-dependent adapter bounds.

## 2. Bidirectional Protocol & `next_back` Semantics (`D220`)

- **Yielding from both ends**: `DoubleEndedIterator` extends `Iterator` with one required method, `fn next_back(&mut self) -> Option<Self::Item>`, removing and returning elements from the back of the iterator until both ends meet.
- **Post-`None` behavior**: Mirroring `Iterator::next()`, once `next_back()` returns `None`, subsequent calls may or may not yield `Some` again unless the iterator also implements `FusedIterator` -- and `next()` and `next_back()` are interchangeable with respect to this protocol.
- **Stateful adapter caveat**: Elements yielded from the back may differ from those yielded from the front when an adapter carries mutable state (for example, a `filter` closure tracking a `HashSet` of seen keys or a stateful `map` closure).

## 3. Provided Reverse Consumers: `nth_back`, `rfind`, `rfold`, and `try_rfold` (`D221`)

- **`nth_back(&mut self, n: usize)` & `rfind(&mut self, predicate)`**: `nth_back` consumes all elements from the back up to and including the `n`th element from the end (so repeated `nth_back(0)` calls return successive trailing items, returning `None` if `n` >= remaining length). `rfind` searches from the back for the first matching item.
- **Right-associative `rfold` vs `fold`**: `rfold(init, f)` reduces elements starting from the back in right-associative order (important for non-associative operators like subtraction or string formatting).
- **Short-circuiting `try_rfold`**: `try_rfold(&mut self, init, f)` takes `&mut self` (rather than consuming `self`) and stops on the first error/control-flow break, leaving all unconsumed elements available for subsequent `next()` or `next_back()` calls.

## 4. Adapter Trait Bounds (`Take`, `Enumerate`, `StepBy`) (`D222`)

- **Why some adapters require `ExactSizeIterator`**: While stateless adapters such as `Map<I, F>` and `Peekable<I>` implement `DoubleEndedIterator` whenever `I: DoubleEndedIterator`, adapters whose back element depends on knowing the total length -- such as `Take<I>`, `Enumerate<I>`, and `StepBy<I>` -- require `I: DoubleEndedIterator + ExactSizeIterator` to locate the exact trailing element or index before yielding from the back.

## 5. Actionable Engineering Takeaways

1. **Use `try_rfold` with `.by_ref()` when you need partial reverse consumption**: Short-circuiting leaves the remaining prefix intact for follow-up inspection.
2. **Avoid stateful closures inside `.filter()` / `.map()` before `.rev()`**: Reverse traversal invokes the closure from back to front, changing side-effect order and deduplication outcomes.
3. **Implement `ExactSizeIterator` alongside `DoubleEndedIterator` on custom fixed-length iterators**: Unlocks `.take(n).rev()`, `.enumerate().rev()`, and `.step_by(k).rev()` for downstream callers.

## 6. References

- [Rust Standard Library: `std::iter::DoubleEndedIterator`](https://doc.rust-lang.org/beta/std/iter/trait.DoubleEndedIterator.html)
- [Rust Standard Library: `std::iter::Take`](https://doc.rust-lang.org/std/iter/struct.Take.html)
- [Rust Standard Library: `std::iter::Map`](https://doc.rust-lang.org/beta/std/iter/struct.Map.html)
