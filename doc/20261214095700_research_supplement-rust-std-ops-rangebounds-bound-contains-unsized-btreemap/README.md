# Research Supplement: Rust `std::ops::RangeBounds` -- Bounds, Unsized Queries & `PartialOrd` Edge Cases

- **Batch**: `21513-b152` (`offset-producer-seat`)
- **Track / Cells**: Track D (`D199`-`D201`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the Rust standard library specification for [`std::ops::RangeBounds`](https://doc.rust-lang.org/std/ops/trait.RangeBounds.html) and [`std::ops`](https://doc.rust-lang.org/std/ops/index.html), covering required and provided methods, built-in range implementors, unsized `T: ?Sized` lookup patterns with `Bound<&T>` tuples, and `PartialOrd` / empty-range hazards.

## 2. Trait Contract and Built-In Implementors (`D199`)

`RangeBounds<T: ?Sized>` abstracts over all six built-in Rust range expressions (`..`, `a..`, `..b`, `..=c`, `d..e`, `f..=g`):

- **Required methods**:
  - `fn start_bound(&self) -> Bound<&T>`
  - `fn end_bound(&self) -> Bound<&T>`
- **Provided methods**:
  - `fn contains<U>(&self, item: &U) -> bool where T: PartialOrd<U>, U: PartialOrd<T> + ?Sized`
  - `fn is_empty(&self) -> bool where T: PartialOrd` (nightly-only experimental API under `range_bounds_is_empty #137300`).
- **Standard implementors**: `Range<T>`, `RangeFrom<T>`, `RangeFull`, `RangeInclusive<T>`, `RangeTo<T>`, `RangeToInclusive<T>`, their borrowed forms (`Range<&T>`, etc.), and 2-tuples `(Bound<T>, Bound<T>)` / `(Bound<&T>, Bound<&T>)`.

## 3. Unsized `T: ?Sized` Lookups with `Bound<&T>` Tuples (`D200`)

The built-in range structs (`Range<&T>`, `RangeFrom<&T>`, `RangeInclusive<&T>`, `RangeTo<&T>`, `RangeToInclusive<&T>`) require `T: Sized` in their standard `RangeBounds<T>` implementations. When querying ordered collections such as `BTreeMap<String, V>` or `BTreeSet<String>` using borrowed unsized slices (`&str`, `&[u8]`) without heap allocation:

- Replace `start..end` with `(Bound::Included(start), Bound::Excluded(end))`.
- Replace `start..=end` with `(Bound::Included(start), Bound::Included(end))`.
- Replace `start..` with `(Bound::Included(start), Bound::Unbounded)`.

Because `(Bound<&T>, Bound<&T>)` implements `RangeBounds<T>` for `T: ?Sized`, callers can run zero-allocation prefix or slice range scans against `BTreeMap<String, V>::range::<str, _>(...)`.

## 4. `PartialOrd`, `NaN`, and Inverted/Excluded Bounds (`D201`)

- **Incomparable values (`f32`/`f64` `NaN`)**: `RangeBounds::contains` checks both bounds using `PartialOrd`. Any comparison against `NaN` evaluates to `false`, so a range with a `NaN` endpoint contains nothing and `contains(&f64::NAN)` always returns `false`.
- **Excluded-excluded ranges**: `(Bound::Excluded(a), Bound::Excluded(b))` is only trivially empty when `a >= b`; for discrete integers, `(Excluded(1), Excluded(2))` has `1 < 2` yet contains no integer values, so APIs accepting arbitrary `R: RangeBounds<usize>` must normalize both bounds carefully before computing slice lengths or offsets.
- **Panic hazards in collection APIs**: `BTreeMap::range` panics if the start bound is greater than the end bound or if both bounds are `Excluded` at the same key. Library code accepting `R: RangeBounds<K>` from untrusted input should validate bound ordering up front.

## 5. Actionable Engineering & Lint Takeaways

1. **Accept `R: RangeBounds<T>` in public collection and window APIs**: Support full range syntax (`..`, `a..b`, `a..=b`) uniformly instead of taking raw `(Option<T>, Option<T>)` pairs.
2. **Use `(Bound<&str>, Bound<&str>)` tuples for zero-copy `BTreeMap<String, V>` range scans**: Avoid allocating temporary `String` bounds in hot paths.
3. **Validate normalized bounds before passing untrusted ranges to `BTreeMap::range` or slice indexing**: Guard against inverted bounds and `(Excluded(k), Excluded(k))` panic conditions.

## 6. References

- [Rust std::ops::RangeBounds](https://doc.rust-lang.org/std/ops/trait.RangeBounds.html)
- [Rust std::ops module](https://doc.rust-lang.org/std/ops/index.html)
