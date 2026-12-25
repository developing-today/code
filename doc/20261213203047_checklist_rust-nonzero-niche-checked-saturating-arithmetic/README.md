# Rust NonZero Niche & Checked/Saturating Arithmetic Audit Checklist

Checklist for auditing hot-path structs and protocol counters in Rust for
two related classes of silent bug: missed `Option<NonZero<T>>` niche
layout wins (memory and cache footprint) and — the correctness half —
integer overflow handled by implication instead of by an explicit
`checked_*` / `saturating_*` / `wrapping_*` decision. The layout half is
an optimization; the overflow half is where parsers and protocol code
actually break, especially because debug and release builds disagree
about what overflow does.

Filed for developing-today/code#25162 (batch 21513-b122, Track D follow-up;
refs #21513, #18437, #20785). Source supplement:
research-supplement-rust-num-nonzero-niche-checked-saturating-arithmetic-21513-b122-v1.

## 1. The niche rule, exactly

`std::num::NonZero<T>` (for `T` = u8…u128, i8…i128, usize, isize) is
guaranteed to have the same size as `T`, with the all-zero bit pattern
reserved as a **niche**. Consequences an auditor can rely on:

- `size_of::<Option<NonZeroU32>>() == size_of::<u32>()` — 4 bytes, not 8.
  The `None` case costs nothing.
- The same applies transitively: a struct whose only "optional" fields are
  `Option<NonZero<T>>` (or enums with a NonZero payload) does not grow
  from those fields' discriminants.
- The guarantee does **not** hold for `Option<u32>`, for floats, or for
  `NonZero` wrapped in a type that adds its own discriminant outside the
  niche. Verify with a `size_of` assertion, not by assumption — layout of
  multi-field structs is the compiler's business; the niche guarantee is
  per-type.

Where the win is real: arrays and vecs of small structs (ID tables,
interners, protocol registries), `HashMap<K, NonZeroU32>`-style index
maps where the value doubles as "present", and FFI-adjacent structs where
0 is already the sentinel for "none" in the wire format — the type makes
the sentinel unrepresentable as a value instead of merely conventional.

Where it is **not** a win, and must not be forced: domains where 0 is a
legitimate value (counts that can be zero, deltas, offsets from a base),
and APIs where converting at the boundary costs more than the saved
bytes. The audit records a decision either way; it does not mandate
conversion.

## 2. Audit procedure — niche half

1. Find candidate fields: `grep -rn "Option<u\|Option<i\|Option<usize"
--include="*.rs" pkgs/ crates/` and eyeball each hit for "can this be
   zero when present?" — sequence numbers starting at 1, interned IDs,
   ports, file descriptors, generation counters, nonzero-by-protocol
   lengths.
2. For each true candidate, check the construction sites: is zero
   excluded by validation at parse/ingress (convert once, at the
   boundary, with `NonZero::new(…)` and a real error path) or merely by
   convention? Convention-only candidates are filed as bugs, not
   optimizations — the type change is the fix.
3. Add `const` size assertions for every converted hot-path struct:
   `assert!(size_of::<S>() == EXPECTED)` in a test, so a later field
   addition that silently doubles the struct fails CI review.
4. Record rejected candidates with the reason (zero is legitimate /
   boundary cost) in the audit trail on the issue — a rejected candidate
   with a reason is a completed audit step, not a miss.

## 3. The overflow policy (correctness half)

Every arithmetic operation on a value an attacker, a peer, or a file can
influence must have an _explicit_ overflow decision, visible at the call
site. The four admissible decisions:

| Method family  | Semantics                                           | Admissible when                                                                                                                                                                                |
| -------------- | --------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `checked_*`    | `None` on overflow                                  | Default for parsed/protocol values: lengths, counts, offsets, sizes used for allocation or indexing. `None` must become a real error, never an `unwrap_or(0)`.                                 |
| `saturating_*` | clamps at MIN/MAX                                   | Counters and metrics where "at least MAX" is a truthful value: rate-limit tallies, retry counters displayed to operators, cache sizes. Never for values that index, allocate, or authenticate. |
| `wrapping_*`   | two's-complement wrap                               | Only where wrap is the specification: hashes, checksums, sequence-number arithmetic defined modulo 2^n (with the comparison logic to match). Requires a comment citing the spec.               |
| plain `+ - *`  | panics in debug, wraps in release (default profile) | Only for values provably bounded by construction (loop indices over an in-memory collection, small constants). "Provably" means the bound is visible in the same function or in the type.      |

Audit red flags — each is a finding on sight:

- [ ] Plain arithmetic on a length/count/offset that came from parsing,
      the network, or a file header.
- [ ] `as` casts between integer widths/signs on external values
      (`as u32` truncates, `as usize` on a negative-signed source wraps)
      where `try_from` + error is the correct shape.
- [ ] `checked_*` result discarded or defaulted (`unwrap_or_default`,
      `unwrap_or(0)`) — converts a detectable overflow into a silent
      zero, which for a length means an empty read and for an ID means
      the sentinel value.
- [ ] `saturating_*` on anything used for allocation size or buffer
      indexing: saturation at `usize::MAX` is an allocation abort, at a
      smaller width it is a silent truncation of the operation.
- [ ] Overflow behaviour that differs between the debug CI profile and
      the release profile for the same input — i.e. the test suite only
      passes because one profile panics first. Set `overflow-checks`
      explicitly per profile or remove the dependence.
- [ ] Shift amounts from external data (`<< n` with unchecked `n` ≥ bit
      width panics in debug, masks in release on some targets) — use
      `checked_shl`/`checked_shr` at parse boundaries.

## 4. Worked examples

**Length prefix (parser).** A frame header carries a u32 payload length.
Correct: `let len = u32::from_be_bytes(..); let cap = HEADER + checked
usize conversion of len, erroring past a protocol maximum` — two checks:
the width conversion and the policy maximum. Incorrect: `buf.resize(4 +
len as usize, 0)` — a 0xFFFF_FFFF length becomes a 4 GiB allocation
attempt (or, on 32-bit, a wrapped small one).

**Protocol counter (sequence).** A retransmission counter that must never
wrap silently: `checked_add(1)` with exhaustion treated as a
session-fatal error (rekey / reconnect). A telemetry counter counting
dropped packets: `saturating_add(1)` — MAX is a truthful lower bound and
nothing branches on the exact value.

**Interner ID.** IDs issued from 1 upward so `Option<NonZeroU32>` is the
map value: issuance is `next.checked_add(1)`; `None` on overflow means
the table is full — a real, reportable condition at 2^32−1 entries, not
a wrap back to issuing ID 1 twice.

## 5. Review checklist (summary)

- [ ] Every `Option<int>` field on a hot-path struct has a recorded
      niche decision (convert / reject + reason).
- [ ] Conversions happen once at the validation boundary; interior code
      never re-checks for zero.
- [ ] Size assertions guard converted hot-path structs.
- [ ] Every externally-influenced arithmetic site names its overflow
      decision from the §3 table at the call site.
- [ ] No `checked_*` result is defaulted away; no `saturating_*` feeds
      allocation or indexing; every `wrapping_*` cites its spec.
- [ ] `as` casts on external values replaced by `try_from` + error, or
      justified by a visible bound.
- [ ] Debug/release overflow behaviour for parser inputs is identical
      by construction or by explicit profile setting.
