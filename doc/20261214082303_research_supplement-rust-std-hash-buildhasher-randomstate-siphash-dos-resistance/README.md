# Research Supplement: Rust `std::hash::BuildHasher`, `RandomState` & HashDoS Resistance

- **Batch**: `21513-b149` (`code-producer-seat`)
- **Track / Cells**: Track D (`D196`-`D198`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Rust's [`std::hash`](https://doc.rust-lang.org/std/hash/index.html) and [`std::collections::HashMap`](https://doc.rust-lang.org/std/collections/struct.HashMap.html) ([`std/collections/hash/map.rs` source](https://doc.rust-lang.org/src/std/collections/hash/map.rs.html)) hashing architecture, focusing on `BuildHasher`, `RandomState`'s SipHash-1-3 default, `BuildHasherDefault`, and the security/performance trade-offs of custom hashers.

## 2. `BuildHasher` vs. `Hasher` and `RandomState` (`D196`)

- **Role separation**: `Hasher` represents a single stateful hash computation over a stream of bytes, whereas `BuildHasher` is a factory (`fn build_hasher(&self) -> Self::Hasher`) stored inside `HashMap<K, V, S>` and `HashSet<T, S>` so every key lookup or resize creates a fresh `Hasher` seeded identically for that map instance.
- **`RandomState` (the default `S`)**: `HashMap::new()` uses `RandomState`, which generates per-instance random keys using OS entropy without blocking, currently backed by **SipHash-1-3** (upgraded from SipHash-2-4 for throughput while retaining collision-attack resistance; see [Rust Release Notes](https://doc.rust-lang.org/releases.html)).
- **Non-determinism across instances and runs**: Because `RandomState` seeds each map randomly, iteration order of `HashMap`/`HashSet` is intentionally non-deterministic across runs and even across two `HashMap::new()` instances in the same process.
- **Not a cryptographic hash**: Per [`std::hash::SipHasher` docs](https://doc.rust-lang.org/std/hash/struct.SipHasher.html), SipHash in `std::hash` is keyed for hash-table DoS resistance, **not** for cryptographic MACs, signatures, or persistent content digests (and `DefaultHasher`'s algorithm is explicitly unstable across Rust releases).

## 3. Custom Hashers, `BuildHasherDefault`, and HashDoS Exposure (`D197`)

- **Swapping the hasher**: `HashMap::with_hasher(s)` and `HashMap::with_capacity_and_hasher(cap, s)` accept any `S: BuildHasher`. For stateless deterministic hashers implementing `Hasher + Default`, `BuildHasherDefault<H>` wraps `H` as a zero-sized `BuildHasher`.
- **Performance vs. HashDoS trade-off**: Fast non-keyed hashers (e.g., FxHash, FNV, identity integer hashers) significantly outperform SipHash-1-3 on small integer keys or trusted internal compiler/graph tables, **but** as `HashMap::with_hasher` explicitly warns, replacing `RandomState` with an unkeyed/deterministic hasher exposes an $O(n^2)$ HashDoS collision vector on attacker-controlled keys (HTTP headers, JSON keys, query parameters, user IDs).
- **Early-boot entropy caveat**: Per `map.rs`, `RandomState` draws non-blocking OS randomness; maps initialized during very early system boot when the kernel entropy pool is depleted may receive weaker seeds.

## 4. `Eq` / `Hash` Consistency and `Borrow<Q>` Invariant (`D198`)

Custom `Hash` implementations and `Borrow<Q>` lookups must preserve:

1. `k1 == k2` implies `hash(k1) == hash(k2)` (violating this breaks lookup and deduplication silently).
2. For `map.get(q)` where `K: Borrow<Q>`, the borrowed type `Q` MUST hash identically to `K` (same byte sequence fed to `Hasher`) and agree on `Eq`.
3. Never persist `DefaultHasher` outputs to disk or over the network -- both the seed and the underlying algorithm can change between Rust versions and architectures (`usize` width).

## 5. Actionable Engineering & Lint Takeaways

1. **Forbid unkeyed custom hashers (`FxHashMap`, `FnvHashMap`, `BuildHasherDefault`) on untrusted input paths**: Restrict non-randomized hashers to trusted internal maps (e.g., compiler ASTs, pre-validated enum/ID tables) and keep `RandomState` (or a keyed alternative like `ahash`/`foldhash` with random seeding) on network/user-facing maps.
2. **Never serialize or assert on `DefaultHasher` values across runs**: Use explicit versioned hashes (SHA-256, BLAKE3, XXH3 with fixed seed) for persistent digests or deterministic tests.
3. **Never rely on `HashMap` iteration order**: Sort keys or use `BTreeMap` / `IndexMap` whenever deterministic output is required.

## 6. References

- [Rust std::hash Module Documentation](https://doc.rust-lang.org/std/hash/index.html)
- [Rust std::collections::HashMap Documentation](https://doc.rust-lang.org/std/collections/struct.HashMap.html)
- [Rust std/collections/hash/map.rs Source](https://doc.rust-lang.org/src/std/collections/hash/map.rs.html)
- [Rust std::hash::SipHasher Documentation](https://doc.rust-lang.org/std/hash/struct.SipHasher.html)
