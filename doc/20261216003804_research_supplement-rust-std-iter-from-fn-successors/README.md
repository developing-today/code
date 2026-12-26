# Rust `std::iter::from_fn` and `std::iter::successors`

- **Refs**: `#21513`, `#18437`, `#20785`
- **Track**: Track D (`D304`-`D306`)
- **Batch**: `21513-b230` (`offset-producer-seat`)
- **Status**: Additive research supplement (`compiled_by_producer: false`)

## 1. Signatures and Purpose (Rust 1.34.0+)

`std::iter::from_fn` and `std::iter::successors` build custom `Iterator` instances inline from closures without defining a dedicated struct and `impl Iterator` block:

```rust
pub fn from_fn<T, F>(f: F) -> FromFn<F>
where
    F: FnMut() -> Option<T>;

pub fn successors<T, F>(first: Option<T>, succ: F) -> Successors<T, F>
where
    F: FnMut(&T) -> Option<T>;
```

- **`from_fn`**: Uses the closure `f` directly as `Iterator::next`. State lives inside captured variables (often requiring a `move` closure when the iterator outlives the current scope).
- **`successors`**: Starts from an explicit `first: Option<T>`, yields it, and computes each subsequent item by passing `&T` (a shared reference to the previously yielded item) into `succ` until `succ` returns `None`.

## 2. Idiomatic Examples

```rust
// Powers of 10 using checked arithmetic termination:
let powers = std::iter::successors(Some(1_u16), |n| n.checked_mul(10));
assert_eq!(powers.collect::<Vec<_>>(), vec![1, 10, 100, 1_000, 10_000]);

// Stateful counter via from_fn:
let mut count = 0;
let counter = std::iter::from_fn(move || {
    count += 1;
    if count < 6 { Some(count) } else { None }
});
```

## 3. Key Behavioral Differences

| Property        | `std::iter::from_fn`                                               | `std::iter::successors`                                                           |
| --------------- | ------------------------------------------------------------------ | --------------------------------------------------------------------------------- |
| State storage   | Closure captures (`FnMut()`)                                       | Previous yielded `T` stored inside `Successors`                                   |
| `FusedIterator` | **Not** implemented (closure may return `Some` again after `None`) | **Implemented** (once `first` or `succ` produces `None`, it always yields `None`) |
| `size_hint`     | Always `(0, None)`                                                 | `(0, Some(0))` when exhausted, otherwise `(1, None)`                              |
| Best fit        | Arbitrary state machines, draining queues, reading I/O chunks      | Recurrence relations, parent/pointer chains (`                                    | n   | n.parent()`), checked arithmetic series |

## 4. Engineering Checklist

1. Prefer `successors` over `from_fn` when the next item is a pure function of the previous item (e.g., walking linked structures, ancestor paths, or numeric recurrences): it avoids mutable boilerplate and is automatically a `FusedIterator`.
2. Wrap `from_fn(...)` with `.fuse()` whenever downstream consumers rely on `FusedIterator` guarantees after `None`.
3. Use `move` on `from_fn` closures when returning `impl Iterator<Item = T>` from a function so captured state does not borrow local stack variables.

## 5. Primary Sources

- Rust Standard Library, `std::iter::from_fn`: https://doc.rust-lang.org/std/iter/fn.from_fn.html
- Rust Standard Library, `std::iter::successors`: https://doc.rust-lang.org/std/iter/fn.successors.html
  | Property | `std::iter::from_fn` | `std::iter::successors` |
  | --- | --- | --- |
  | State storage | Closure captures (`FnMut()`) | Previous yielded `T` stored inside `Successors` |
  | `size_hint` | Always `(0, None)` | `(0, Some(0))` when exhausted, otherwise `(1, None)` |
  | Best fit | Arbitrary state machines, draining queues, reading I/O chunks | Recurrence relations, parent/pointer chains (`|n| n.parent()`), checked arithmetic series |
