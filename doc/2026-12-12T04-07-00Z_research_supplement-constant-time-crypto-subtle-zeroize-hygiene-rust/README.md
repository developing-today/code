# Track E Supplement (E55-E57): Constant-Time Comparisons (subtle) & Key-Material Erasure (zeroize) in Rust

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track E (Security, Auth, Cryptography & Trust) -- `E55`, `E56`, `E57`
- **Created**: 2026-12-12T04:07:00Z

## 1. Scope & Motivation

Standard Rust slice equality (`==`) short-circuits on the first mismatched byte,
leaking timing information when comparing MAC tags, HMAC digests, or authentication
tokens. Likewise, normal `Drop` implementations leave raw key bytes intact in freed
heap or stack memory until overwritten. The RustCrypto `subtle` and `zeroize` crates
provide idiomatic, pure-Rust building blocks for timing-resistant comparisons and
explicit memory scrubbing.

## 2. `subtle` & `zeroize` Primitives (`E55`)

| Crate         | Core Types & Traits                                                                                                          | Purpose                                                                                                                                                                   | Key Caveat                                                                                                                                     |
| ------------- | ---------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| **`subtle`**  | `Choice` (wraps `u8` `0`/`1`), `ConstantTimeEq` (`ct_eq`), `ConditionallySelectable`, `CtOption`, `BlackBox`                 | Best-effort constant-time equality and branchless conditional selection without `bool` branches                                                                           | Slice `ct_eq` short-circuits if slice lengths differ; software constant-time is best-effort and hardware-dependent                             |
| **`zeroize`** | `Zeroize`, `ZeroizeOnDrop`, `Zeroizing<Z>` (`#[repr(transparent)]`), `#[derive(Zeroize, ZeroizeOnDrop)]`, `#[zeroize(skip)]` | Overwrites sensitive buffers (arrays, slices, `Vec<T>`, `String`, `CString`) with zeroes using an optimization barrier so dead-store elimination does not remove the wipe | Moving values by value on the stack can still leave prior stack copies; prefer `Zeroizing<Box<[u8]>>` or in-place mutation for long-lived keys |

Primary references:

- `subtle` crate documentation: https://docs.rs/subtle
- `subtle::ConstantTimeEq` trait documentation: https://docs.rs/subtle/latest/subtle/trait.ConstantTimeEq.html
- `zeroize` crate documentation: https://docs.rs/zeroize/latest/zeroize/
- `zeroize::Zeroizing` wrapper documentation: https://docs.rs/zeroize/latest/zeroize/struct.Zeroizing.html

## 3. Practical Hygiene Patterns (`E56`)

- **Fixed-Length Digest Comparison**: Always compare fixed-length MACs, signatures, or
  derived tokens with `a.ct_eq(&b)` (converting `Choice` to `bool` only at the final
  authorization decision) rather than `a == b`. Because `ct_eq` on slices short-circuits
  on length mismatch, compare fixed-size arrays (e.g., `[u8; 32]`) or hash variable-
  length inputs first.
- **Automatic Scrubbing on Drop**: Derive `#[derive(Zeroize, ZeroizeOnDrop)]` on custom
  key structs (using `#[zeroize(skip)]` only for non-sensitive metadata fields like key
  IDs), or wrap standard types in `Zeroizing<Vec<u8>>` / `Zeroizing<String>` so early
  `?` returns and panics still scrub memory.

## 4. Security Guidelines for ID (`E57`)

1. **Ban `==` on Auth Tokens & MACs**: Enforce `subtle::ConstantTimeEq` (or higher-
   level crate verification APIs that use it internally) for every bearer-token digest,
   HMAC, and signature tag comparison in ID.
2. **Wrap Ephemeral Keys in `Zeroizing<T>`**: Wrap session keys, passkey challenge
   nonces, and decrypted key material in `Zeroizing` or `#[derive(Zeroize, ZeroizeOnDrop)]`
   types, and avoid deriving `Copy` or `Debug` (which prints raw bytes) on key structs.
3. **Avoid Reallocating Sensitive `Vec`/`String` Buffers**: Pre-allocate key buffers
   with exact capacity so `Vec::push` never reallocates and abandons an unzeroed copy on
   the heap.
   | Crate | Core Types & Traits | Purpose | Key Caveat |
   | --- | --- | --- | --- |
   | **`subtle`** | `Choice` (wraps `u8` `0`/`1`), `ConstantTimeEq` (`ct_eq`), `ConditionallySelectable`, `CtOption`, `BlackBox` | Best-effort constant-time equality and branchless conditional selection without `bool` branches | Slice `ct_eq` short-circuits if slice lengths differ; software constant-time is best-effort and hardware-dependent |
