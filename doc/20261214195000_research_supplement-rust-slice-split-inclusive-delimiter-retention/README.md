# Research Supplement: Rust `std::slice::SplitInclusive` -- Delimiter-Retaining Splits

- **Batch**: `21513-b172` (`offset-producer-seat`)
- **Track / Cells**: Track D (`D226`-`D228`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [Rust Standard Library Documentation: `std::slice::SplitInclusive`](https://doc.rust-lang.org/std/slice/struct.SplitInclusive.html) and [`primitive::slice::split_inclusive`](https://doc.rust-lang.org/std/primitive.slice.html) (alongside its string counterpart [`str::split_inclusive`](https://doc.rust-lang.org/std/primitive.str.html)), covering predicate-based subslice iteration that retains each matched delimiter as the final element of its yielded subslice.

## 2. Delimiter-Retaining Semantics (`D226`)

- **Retains matched terminator**: Created by `slice.split_inclusive(pred)` where `pred: FnMut(&T) -> bool`, `SplitInclusive<'a, T, P>` yields contiguous non-overlapping subslices separated by elements matching `pred`.
- **Key difference from `Split`**: Unlike `slice.split(pred)` -- which discards every matched delimiter element -- `SplitInclusive` **includes the matched element as the trailing terminator** of each yielded subslice. This makes `split_inclusive` ideal for line-preserving parsers (keeping `\n` or `\r\n` intact), null-terminated byte record scanners (`b == 0`), and framing decoders where the boundary byte carries meaning or must be preserved verbatim during zero-copy forwarding.

## 3. Trailing-Element & Empty-Slice Edge Cases (`D227`)

- **No phantom empty tail after a trailing delimiter**: When the last element of a slice matches the predicate, `split_inclusive` ends cleanly after yielding the subslice terminated by that element, rather than emitting an extra trailing empty slice `&[]` as `split` does.
- **Unmatched tail preserved**: If the final elements of a non-empty slice do not end with a matching element, `SplitInclusive` yields that remaining non-empty slice as its last item; callers that require strict termination should check whether the final yielded subslice ends with a predicate-matching element.

## 4. Zero-Copy Line & Record Framing Patterns (`D228`)

- **Preserving original byte offsets & line endings**: Because every yielded subslice borrows directly from the original slice without copying or stripping terminators, concatenating all yielded subslices reconstructs the exact original slice byte-for-byte.
- **String counterpart**: For UTF-8 text, `str::split_inclusive(pat)` accepts any `Pattern` (such as `'\n'`), preserving exact line endings (`\r\n` vs `\n`) in formatters, diff engines, and syntax highlighters where `str::lines()` would normalize or strip line endings.

## 5. Actionable Engineering Takeaways

1. **Use `split_inclusive` instead of `split` when preserving exact terminators matters**: Eliminates manual delimiter re-insertion and avoids `split`'s trailing empty-slice surprise.
2. **Validate termination on the final item when parsing incomplete network buffers**: An unterminated final chunk indicates a partial frame that should be retained in a read buffer rather than dispatched.
3. **Prefer `str::split_inclusive('\n')` over `str::lines()` in source-preserving tools**: Retains `\r\n` vs `\n` faithfully for round-trip edits and accurate byte-offset accounting.

## 6. References

- [Rust Standard Library: `std::slice::SplitInclusive`](https://doc.rust-lang.org/std/slice/struct.SplitInclusive.html)
- [Rust Standard Library: `primitive::slice`](https://doc.rust-lang.org/std/primitive.slice.html)
- [Rust Standard Library: `primitive::str`](https://doc.rust-lang.org/std/primitive.str.html)
