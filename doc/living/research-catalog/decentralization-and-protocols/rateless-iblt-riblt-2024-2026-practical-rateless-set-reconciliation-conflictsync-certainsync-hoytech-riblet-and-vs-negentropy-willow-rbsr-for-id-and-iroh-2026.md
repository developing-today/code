# Rateless IBLT (RIBLT, 2024–2026): Practical Rateless Set Reconciliation, ConflictSync, CertainSync, `hoytech/riblet`, and Rust/Wasm Trade-Offs vs. Negentropy 1D & Willow 3D RBSR for `id` and `iroh`

- **Slug**: `rateless-iblt-riblt-2024-2026-practical-rateless-set-reconciliation-conflictsync-certainsync-hoytech-riblet-and-vs-negentropy-willow-rbsr-for-id-and-iroh-2026`
- **Category**: Decentralization & Protocols (Lane 2)
- **Status**: Completed (2026-12-29)
- **Last Researched**: 2026-12-29
- **Next Refresh**: 2027-06-29
- **Refs**: `#20785`
- **Related Catalog Articles**:
  - [Negentropy RBSR Set Reconciliation & NIP-77 (Rust, 2026)](./negentropy-rbsr-set-reconciliation-nip77-rust-2026.md)
  - [Willow Protocol & Meadowcap Final Spec (3D RBSR, 2026)](./willow-protocol-and-meadowcap-final-2026-3d-rbsr-lcmux-drop-format-and-willow25-2026.md)
  - [BLAKE3 1.8.x & Bao-Tree Verified Streaming (2026)](./blake3-180-to-189-and-bao-tree-2025-2026-hazmat-api-wasm-simd-supply-chain-and-avx512-hardening-2026.md)
  - [Iroh 1.0 & `iroh-blobs` Modular Protocols (2026)](./iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md)
  - [Evolu Local-First E2EE SQLite RBSR & Multi-Relay Sync (2026)](./evolu-local-first-e2ee-sqlite-rbsr-multi-relay-and-symmetric-pqc-sync-2026.md)
  - [Automerge 3.6, Repo 3.0 GA, Keyhive & Subduction over Iroh 1.0 (Dec 2026)](./automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md)

## 1. Executive Summary

**Rateless Invertible Bloom Lookup Tables (Rateless IBLT / RIBLT)**—introduced by Lei Yang, Yossi Gilad, and Mohammad Alizadeh at **ACM SIGCOMM 2024** ([arXiv:2402.02668](https://arxiv.org/abs/2402.02668), [DOI: 10.1145/3651890.3672219](https://doi.org/10.1145/3651890.3672219))—solved the long-standing parameterization problem of classical IBLTs by turning set reconciliation into an **infinite, universal, parameterless stream of coded symbols**. Rather than estimating the symmetric difference size $d = |A \triangle B|$ in advance, a sender streams coded symbols until the receiver's peeling decoder recovers every missing item. Communication overhead peaks at **$1.72 d$** coded symbols (at $d = 4$) and converges asymptotically to **$1.35 d$** in the low hundreds, with $O(\ell \log d)$ encoding/decoding complexity per item/difference ([arXiv HTML v2](https://arxiv.org/html/2402.02668v2)).

Between 2024 and 2026, three major academic and engineering threads matured around RIBLT:

1. **Production stress-testing (`hoytech/riblet`)**: Doug Hoyte (author of Negentropy) implemented RIBLT in C++20 ([hoytech/riblet](https://github.com/hoytech/riblet)) and benchmarked it on 266 million daily domain records (~4.6 GB/file, ~468k diffs). Diffing `.riblet` streams took **5.0 seconds** vs. **1m50s** for `sort -m`, reading only ~66% of a 1M-symbol file (~48 MB), but total `.riblet` transfer remained **~6x the raw symmetric difference (~8 MB)** because symbols carry metadata/hashes and resist compression.
2. **2025–2026 hybrid & deterministic extensions**: **CertainSync** ([arXiv:2504.08314](https://arxiv.org/html/2504.08314v1), Apr 2025) replaces randomized mapping with deterministic $d$-decodable rateless matrices; **ConflictSync** ([arXiv:2505.01144](https://arxiv.org/pdf/2505.01144), May 2025) applies RIBLT over fixed-size digests of state-based CRDT join decompositions with Bloom prefiltering; and **Rateless Bloom Filters (RBF + RIBLT)** ([arXiv:2510.27614](https://arxiv.org/html/2510.27614v1), Oct 2025) fixes RIBLT's poor performance when replica similarity drops below ~85% Jaccard index.
3. **Clear architectural split for `id`, `iroh`, and `fleet`**: RIBLT shines for **stateless CDN/R2 static-file set diffs** (e.g., Nix binary cache catalogs, P2P hash-set gossip repair, and single-RTT small-diff sync over unordered sets) where a publisher can serve one universal `.riblt` prefix to all clients. For **ordered, timestamped, or namespace-scoped local-first data** (`id` documents, `willow` 3D areas, `evolu` SQLite rows) or **untrusted adversarial peers**, **Range-Based Set Reconciliation (Negentropy 1D / Willow 3D RBSR)** remains strictly superior due to temporal locality, trivial incremental maintenance, and stronger resistance to XOR-hash forgery.

---

## 2. Architecture & Mathematical Mechanism

### 2.1 Why Classical IBLTs Fail in Dynamic P2P Networks

In a classical IBLT (Goodrich & Mitzenmacher, 2011), a sender must choose a fixed table size $m$ and hash count $k$ tailored to an estimated symmetric difference $d$. If $d$ is underestimated, peeling stalls and the entire IBLT must be discarded and recomputed at a larger $m$; if $d$ is overestimated, bandwidth is wasted. Multi-edge-type IBLTs (MET-IBLT, Lázaro & Matuz, 2023) improve efficiency but lack a practical incremental symbol generator ([arXiv:2402.02668v2](https://arxiv.org/html/2402.02668v2)).

### 2.2 Coded Symbol Structure & Linearity

Each coded symbol $C_i$ in RIBLT is a 3-tuple:

- `sum` (`idSum`): bitwise XOR of all source symbols (fixed-length $\ell$-byte bit strings, or padded variable-length records) mapped to index $i$.
- `hash` (`hashSum`): bitwise XOR of a hash $H(x)$ (e.g., 64-bit or 128-bit digest) for all source symbols mapped to index $i$.
- `count`: signed integer count of source symbols mapped to index $i$.

Because XOR and integer addition are linear group operations, subtracting peer $B$'s coded symbol $C_i(B)$ from peer $A$'s coded symbol $C_i(A)$ cancels every item in $A \cap B$:
$$C_i(A \triangle B) = \big(C_i(A).\text{sum} \oplus C_i(B).\text{sum},\; C_i(A).\text{hash} \oplus C_i(B).\text{hash},\; C_i(A).\text{count} - C_i(B).\text{count}\big)$$

A coded symbol is **pure** when $|\text{count}| = 1$ **and** $H(\text{sum}) == \text{hash}$. When pure, the receiver recovers a source symbol $x = \text{sum}$ (belonging to $A \setminus B$ if $\text{count} = +1$, or $B \setminus A$ if $\text{count} = -1$) and **peels** $x$ out of every coded symbol index $j$ to which $x$ maps, cascading until all remaining symbols are empty ($\text{count} = 0$, $\text{sum} = 0$, $\text{hash} = 0$).

### 2.3 The Rateless Mapping Probability $\rho(i)$ & $O(\log d)$ Skip-Sampling

The core insight of Yang et al. (SIGCOMM 2024) is that a **universal rateless mapping** must satisfy two opposing constraints:

1. $\rho(i)$ must decrease fast enough with index $i$ so that pure symbols appear early enough to kick-start peeling for any $d$.
2. $\rho(i)$ cannot decrease faster than $1/i$, or coded symbols quickly become empty and waste bandwidth.

Using density evolution, Yang et al. prove that $\rho(i)$ must be inversely proportional to $i$, instantiated as:
$$\rho(i) = \frac{1}{1 + \alpha i}, \quad \alpha = 0.5$$

- **Index $0$**: $\rho(0) = 1$, so **every** source symbol maps to coded symbol $0$ (acting as a full-set checksum decoded last).
- **Skip-distance sampling**: Instead of hashing each source symbol $m$ times, a per-symbol PRNG seeded by $H(x)$ directly samples the geometric-like jump distance to the next mapped index in $O(1)$ time per hit. Across the first $m \approx 1.35 d$ symbols, each source symbol maps to $\sum_{i=0}^{m-1} \rho(i) = O(\log d)$ coded symbols, yielding $O(\ell \log d)$ total encoding work per item and $O(\ell \log d)$ decoding work per recovered difference ([arXiv:2402.02668v2](https://arxiv.org/html/2402.02668v2)).

---

## 3. History, Evolution & 2025–2026 Research Extensions

| Milestone / Paper                                                                                                | Date           | Key Contribution                                                                                                                                                                    | Verified Scope / Limitation                                                                                                      |
| ---------------------------------------------------------------------------------------------------------------- | -------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| **RIBLT** ([Yang et al., SIGCOMM 2024](https://arxiv.org/abs/2402.02668))                                        | Feb / Aug 2024 | First parameterless, universal rateless IBLT; $\rho(i) = 1/(1 + 0.5i)$; $1.35d$ asymptotic overhead; 353-line Go reference ([yangl1996/riblt](https://github.com/yangl1996/riblt)). | Probabilistic peeling; assumes trusted (non-adversarial) inputs and fixed-size symbols.                                          |
| **`hoytech/riblet`** ([Doug Hoyte](https://github.com/hoytech/riblet))                                           | Jun 2024       | C++20 CLI for streaming `.riblet` file diffs over HTTP/SSH; 266M-domain benchmark.                                                                                                  | Exposed ~6x wire inflation over raw symmetric diff due to hashes/metadata and non-compressibility; highlighted XOR security gap. |
| **CertainSync** ([arXiv:2504.08314](https://arxiv.org/html/2504.08314v1))                                        | Apr 2025       | Deterministic $d$-decodable rateless mapping matrices guaranteeing zero probabilistic peeling stalls.                                                                               | Higher matrix construction complexity vs. simple PRNG skip-sampling.                                                             |
| **ConflictSync** ([Gomes et al., arXiv:2505.01144](https://arxiv.org/pdf/2505.01144))                            | May 2025       | Applies RIBLT to state-based CRDT irredundant join decompositions via fixed-size digests + Bloom prefilter.                                                                         | Adds 2-RTT hybrid path to handle variable-sized CRDT payloads and low-similarity divergence.                                     |
| **Rateless Bloom Filters (RBF + RIBLT)** ([Gomes et al., arXiv:2510.27614](https://arxiv.org/html/2510.27614v1)) | Oct 2025       | Two-stage Bloom filter partitioning + RIBLT over positive partitions.                                                                                                               | Outperforms pure RIBLT when Jaccard similarity drops below ~85%, closing RIBLT's empty/divergent-replica cliff.                  |
| **RBSR Formalization** ([arXiv:2603.19820](https://arxiv.org/pdf/2603.19820))                                    | Mar 2026       | Formalizes Range-Summarizable Orders for RBSR and compares communication/locality trade-offs with RIBLT.                                                                            | Reinforces RBSR advantage whenever keys exhibit temporal or spatial clustering.                                                  |

---

## 4. Ecosystem & Implementations (Go, C++, Rust, TypeScript/Wasm)

| Implementation                                                                                                                         | Language   | License        | Status & Notes (Verified)                                                                                                                                                                                               |
| -------------------------------------------------------------------------------------------------------------------------------------- | ---------- | -------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [`yangl1996/riblt`](https://github.com/yangl1996/riblt)                                                                                | Go         | MIT            | Canonical reference (~353 LOC, zero external deps). Explicitly warns: suitable for **trusted** workloads, not malicious actor inputs.                                                                                   |
| [`hoytech/riblet`](https://github.com/hoytech/riblet)                                                                                  | C++20      | MIT            | Streaming CLI (`riblet build`, `riblet diff`, `riblet dump`); uses OpenSSL; supports variable-length newline-delimited sets with `--dup-check` (~16 B/record).                                                          |
| [`Intersubjective/riblt-rust`](https://github.com/Intersubjective/riblt-rust)                                                          | Rust       | MIT            | Direct Rust port of `yangl1996/riblt` (`Symbol` trait: `zero`, `xor`, `hash`; `Encoder`/`Decoder`); companion Python bindings [`riblt-rust-py`](https://github.com/Intersubjective/riblt-rust-py) with SipHash support. |
| [`samWighton/rateless_iblt`](https://github.com/samWighton/rateless_iblt) ([`crates.io/crates/riblt`](https://crates.io/crates/riblt)) | Rust       | MIT            | Published crate (`RatelessIBLT`, `UnmanagedRatelessIBLT`, `serde` support); updated for Rust 2024 (`gen` keyword rename). Uses 64-bit hashes (warns collisions expected near ~4B items) and does not check duplicates.  |
| [`@n0computer/riblt`](https://classic.yarnpkg.com/en/package/@n0computer/riblt)                                                        | TypeScript | MIT/Apache-2.0 | Experimental port by **number 0 (`iroh` team)**, explicitly labeled **Tier 3 / toy implementation — do not use in production**.                                                                                         |

_Note on ecosystem claims_: Evolu's May 2025 blog post ([Scaling local-first software](https://www.evolu.dev/blog/scaling-local-first-software)) noted community interest in RIBLT alongside Automerge experiments, while Automerge 3.6 / Repo 3.0 GA shipped **Subduction / Sedimentree** (a stratified Merkle/digest tree) rather than raw RIBLT for production sync (see [Automerge 3.6 / Subduction](./automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md)).

---

## 5. Benchmarks & Quantitative Performance

### 5.1 Academic Microbenchmarks (Yang et al., SIGCOMM 2024)

- **Throughput**: Single core on a 2016-model CPU encodes/decodes **3.4 million items (differences) per second** at $d = 1{,}000$, $\ell = 8$ bytes (~120 MB/s input throughput) ([arXiv:2402.02668v2](https://arxiv.org/html/2402.02668v2)).
- **Communication vs. prior art**: **3–4x lower communication** than regular IBLT and MET-IBLT; **2–2000x lower computation** than PinSketch (BCH/algebraic ECC).
- **Ethereum state sync trace**: **5.6x lower end-to-end completion time** and **4.4x lower communication cost** compared to Ethereum's production Merkle Patricia Trie sync.

### 5.2 Real-World File-Sync Benchmark (`hoytech/riblet` — "All Of Domains")

Doug Hoyte evaluated two consecutive daily snapshots of ~266 million registered domains (~4.6 GB each, symmetric difference ~468,048 lines / ~8 MB raw) ([hoytech/riblet](https://github.com/hoytech/riblet)):

- **Build time**: ~20 minutes single-threaded per 266M-record `.riblet` file (1M coded symbols = ~72 MB on disk).
- **Diff latency**: **5.037 s** (`riblet diff`) vs. **1m50.701 s** (`sort -m | uniq -u`).
- **Prefix I/O verified via `vmtouch`**: Only **65.7%** (~48 MB of 72 MB) of each `.riblet` file was paged in—matching the theoretical $468{,}048 \times 1.35 / 10^6 \approx 63.2\%$ prefix plus OS read-ahead.
- **Effective bandwidth overhead**: **~6x the raw symmetric difference** (~48 MB transferred vs. ~8 MB raw diff), widening further if compared against compressed sorted deltas because XORed coded symbols have high entropy and do not compress well.

---

## 6. Failure Modes, Security Threat Model & Operational Traps

1. **Adversarial XOR-Hash Cancellation (Critical Security Gap)**:
   - Standard RIBLT combines item hashes via XOR (`hashSum`) and tests purity via $H(\text{sum}) == \text{hash}$. Because XOR over $\mathbb{F}_2^n$ is linear, an untrusted peer who can inject chosen items (or craft a malicious coded-symbol stream) can exploit generalized birthday / Gaussian-elimination attacks (Wagner's algorithm) to forge a false-pure cell or cause silent non-termination ([hoytech/riblet Security](https://github.com/hoytech/riblet); [yangl1996/riblt](https://github.com/yangl1996/riblt)).
   - **Mitigation**: Never expose raw unauthenticated RIBLT endpoints to untrusted public peers. For untrusted P2P networks, either (a) key the mapping/check hash with a per-session secret derived from the QUIC/TLS exporter (e.g., keyed **BLAKE3**), (b) replace XOR hash sums with an incremental multiset hash (addition mod $2^{256}$ or elliptic-curve multiset hash `ECMH` / `LtHash`), or (c) use **Negentropy / Willow RBSR** with cryptographic fingerprints.
2. **Duplicate Item Poisoning**:
   - Standard RIBLT assumes strict mathematical sets. Inserting a duplicate item $x$ twice XORs $x \oplus x = 0$ and $H(x) \oplus H(x) = 0$ while incrementing `count` by $+2$, permanently corrupting peeling (`samWighton/rateless_iblt` explicitly warns duplicates cannot be peeled). Deduplication requires either a sorted/unique backing store or ~16 B/record memory (`riblet --dup-check`).
3. **Variable-Length Record Inflation**:
   - Because symbol $0$ XORs _every_ item in the set, its `sum` field must be as wide as the **single largest item** in the set; early coded symbols inherit this maximum width. **Rule**: Always reconcile fixed-size digests (e.g., 32-byte BLAKE3 hashes or 16-byte IDs, as in ConflictSync) rather than raw variable-length blobs.
4. **Low-Similarity / Empty-Replica Cliff**:
   - When a brand-new peer has 0 items ($d = |A|$), streaming RIBLT costs $\ge 1.35 |A|$ coded symbols _plus_ `hash` and `count` metadata (~2–6x full-set transfer). Always gate RIBLT behind a fast-path check: if local count is 0 or similarity is below ~85% Jaccard, fall back to a bulk snapshot or RBF+RIBLT hybrid ([arXiv:2510.27614](https://arxiv.org/html/2510.27614v1)).
5. **64-Bit Hash Birthday Bound**:
   - `samWighton/rateless_iblt` and default `yangl1996/riblt` use 64-bit check hashes, which hit birthday collisions around $2^{32} \approx 4 \times 10^9$ items (or far fewer under active collisions). Production systems syncing large or untrusted namespaces should upgrade to 128-bit or 256-bit check digests.
6. **No Locality Amortization & Random-Access I/O**:
   - Unlike RBSR, RIBLT cannot collapse contiguous missing ranges (e.g., "give me everything from the last 24 hours") into a single range message, and maintaining live coded symbols on a write-heavy server incurs random-access memory/cache updates across $O(\log d)$ buckets per mutation.

---

## 7. Comparison: RIBLT vs. Negentropy (1D RBSR) vs. Willow (3D RBSR)

| Dimension                        | Rateless IBLT (RIBLT)                                                         | Negentropy (1D RBSR)                                            | Willow / Meadowcap (3D RBSR)                                  |
| -------------------------------- | ----------------------------------------------------------------------------- | --------------------------------------------------------------- | ------------------------------------------------------------- |
| **Round Trips (RTTs)**           | **1 RTT** (unidirectional stream; receiver closes stream on decode)           | $O(\log_{16} N)$ (~3 RTTs for 1M items, ~4 RTTs for 1B)         | Multi-RTT 3D range splitting over `(subspace, path, time)`    |
| **Temporal / Spatial Locality**  | None (randomizes all items)                                                   | **Excellent** (sorted by `(timestamp, id)`)                     | **Excellent** (3D namespace/path/time areas)                  |
| **Static CDN / R2 Publishing**   | **Excellent** (1 static `.riblt` file serves all peers via HTTP Range/stream) | Requires interactive server/relay                               | Requires interactive peer/relay                               |
| **Empty-Peer Bootstrap**         | Poor (~2–6x full transfer unless gated)                                       | Clean (1 range -> full transfer)                                | Clean (area transfer / Drop format)                           |
| **Adversarial Input Resistance** | **Weak** with plain XOR hash (needs keyed BLAKE3 / ECMH)                      | **Strong** (add mod $2^{256}$ + SHA-256 + dynamic range splits) | **Strong** (cryptographic area fingerprints + Meadowcap auth) |
| **Variable-Length Payloads**     | Must reconcile fixed-size digests first (2-phase)                             | Fixed 32-byte IDs + timestamps (2-phase)                        | Built-in payload digest + `bao`/`bab` verified slices         |
| **Best Fit**                     | Unordered hash sets, static R2/S3 set diffs, gossip repair                    | Timestamped feeds, Nostr relays, Evolu SQLite sync              | Capability-scoped local-first workspaces (`id`, `willow25`)   |

---

## 8. Cross-Platform, Wasm & Android Implications

- **Wasm (`wasm32-unknown-unknown`)**: RIBLT's core loop is pure integer XOR, addition, and PRNG/hashing—no `std::net`, no threads required, and zero heap churn if `Symbol` uses fixed `[u8; 32]` arrays (a planned SIMD improvement noted in [`samWighton/rateless_iblt`](https://github.com/samWighton/rateless_iblt)). It compiles to a tiny Wasm module (<30 KB stripped) and pairs naturally with **BLAKE3 WASM SIMD** (see [BLAKE3 1.8.x & Bao-Tree](./blake3-180-to-189-and-bao-tree-2025-2026-hazmat-api-wasm-simd-supply-chain-and-avx512-hardening-2026.md)).
- **Android / Mobile**: Single-RTT streaming over QUIC/HTTP/3 (`iroh`) avoids multi-RTT cellular tail latency when syncing small unordered hash sets (e.g., offline blob inventory repair). However, mobile clients must cap `max_coded_symbols` to bound memory/battery and fall back to bulk sync when divergence exceeds a threshold (e.g., >15% of set size).

---

## 9. Concrete Relevance to `developing-today/code` (`id`, `iroh`, `fleet`, Cloudflare/Nix)

1. **`id` & `iroh-blobs` Inventory Repair (Static & Gossip)**:
   - For **`id`**'s structured document/workspace sync, **keep Willow 3D RBSR / Negentropy-style RBSR or Subduction**—documents have strong temporal/namespace locality and untrusted/multi-tenant boundaries where plain XOR-RIBLT is the wrong primitive.
   - Where RIBLT _does_ win for **`id`** and **`iroh-blobs`**: reconciling **unordered 32-byte BLAKE3 blob hash sets** between trusted `fleet` peers or personal devices after a partition, over a single bidirectional `iroh` QUIC stream (1 RTT, ~1.35x symbol count, zero state tracking on the sender).
2. **Cloudflare R2 / Nix Binary Cache Catalog Sync**:
   - Following the static S3/R2 pattern highlighted in [`PwnedPasswordsDownloader#88`](https://github.com/HaveIBeenPwned/PwnedPasswordsDownloader/issues/88) and [`hoytech/riblet`](https://github.com/hoytech/riblet), a Nix binary cache or `launchpad` artifact mirror on **Cloudflare R2** can publish a single immutable `catalog.riblt` alongside its manifest. Any mirror node can stream just the prefix needed to discover newly added/GC'd 32-byte store-path hashes via a single HTTP/3 `GET` and abort the stream immediately upon decode—requiring **zero** origin compute or delta-chain storage.
3. **Production Crate Gap**:
   - Existing Rust crates (`riblt-rust`, `rateless_iblt`) are small MIT research ports using 64-bit hashes and `Vec<u8>` allocations. Before adopting RIBLT in `id` or `fleet`, we should build or audit a `no_std`-friendly fixed-`[u8; 32]` Rust implementation with **128-bit keyed BLAKE3** (or additive mod-$2^{256}$) check sums, strict duplicate guards, and a hard symbol-budget fallback to bulk sync.

---

## 10. Verified Facts vs. Vendor Claims vs. Open Questions

- **Verified Facts**: Mathematical convergence to $1.35d$ ($\alpha = 0.5$), $O(\ell \log d)$ complexity, 353-LOC Go reference, 266M-domain `riblet` 5.0 s diff / ~6x wire ratio, XOR-hash linearity vulnerability, and 2025–2026 ConflictSync / CertainSync / RBF+RIBLT publications are directly verified from primary papers and repositories.
- **Unverified / Open Questions**: Real-world production adoption of `CertainSync` deterministic matrices in Rust/P2P networks remains unproven; SIMD-accelerated `[u8; 32]` RIBLT encoding throughput on Apple Silicon / Android ARMv8 NEON and Wasm SIMD needs direct benchmarking in `developing-today/code`.

---

## 11. Primary References

1. Lei Yang, Yossi Gilad, Mohammad Alizadeh — _Practical Rateless Set Reconciliation_, ACM SIGCOMM 2024: [arXiv:2402.02668](https://arxiv.org/abs/2402.02668), [HTML v2](https://arxiv.org/html/2402.02668v2), [DOI: 10.1145/3651890.3672219](https://doi.org/10.1145/3651890.3672219).
2. Reference Go implementation — [`yangl1996/riblt`](https://github.com/yangl1996/riblt).
3. Doug Hoyte — [`hoytech/riblet`](https://github.com/hoytech/riblet) (C++20 CLI, "All Of Domains" benchmark, and security notes) and [Range-Based Set Reconciliation (Negentropy)](https://logperiodic.com/rbsr.html).
4. Rust & TypeScript implementations — [`Intersubjective/riblt-rust`](https://github.com/Intersubjective/riblt-rust), [`samWighton/rateless_iblt`](https://github.com/samWighton/rateless_iblt) ([crates.io/crates/riblt](https://crates.io/crates/riblt)), [`@n0computer/riblt`](https://classic.yarnpkg.com/en/package/@n0computer/riblt).
5. 2025–2026 follow-up papers — [CertainSync (arXiv:2504.08314)](https://arxiv.org/html/2504.08314v1), [ConflictSync (arXiv:2505.01144)](https://arxiv.org/pdf/2505.01144), [Rateless Bloom Filters: RBF + RIBLT Hybrid (arXiv:2510.27614)](https://arxiv.org/html/2510.27614v1), [Range-Based Set Reconciliation via Range-Summarizable Order (arXiv:2603.19820)](https://arxiv.org/pdf/2603.19820).
6. Local-first & static-CDN context — [Evolu: Scaling local-first software](https://www.evolu.dev/blog/scaling-local-first-software), [HaveIBeenPwned/PwnedPasswordsDownloader#88](https://github.com/HaveIBeenPwned/PwnedPasswordsDownloader/issues/88).
