# Research Supplement: Pease, Shostak & Lamport (1980) -- Reaching Agreement in the Presence of Faults

- **Issue Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Track / Slot**: Track A (`A703-A705`)
- **Primary Paper**: Marshall Pease, Robert Shostak & Leslie Lamport (1980), _Reaching Agreement in the Presence of Faults_, Journal of the ACM, Vol. 27, No. 2, pp. 228--234
- **Related Works**: Lamport, Shostak & Pease (1982) _The Byzantine Generals Problem_, Fischer-Lynch-Paterson (1985), Castro & Liskov (1999) _PBFT_
- **Producer Mode**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Problem Formulation (Interactive Consistency)

Given `n` synchronous processors, at most `m` of which may exhibit **arbitrary (Byzantine) faults** (sending conflicting values to different peers, omitting messages, or colluding), each processor `p` begins with a private value `v_p`. The **Interactive Consistency** problem requires every non-faulty processor to compute an `n`-element vector `V` such that:

1. **Agreement**: All non-faulty processors compute the **exact same** vector `V`.
2. **Validity**: For every non-faulty processor `q`, the `q`-th component `V[q]` equals `q`'s true private value `v_q`.

## 2. The `n >= 3m + 1` Impossibility Bound (Oral Messages)

### 2.1 Theorem (Unauthenticated / Oral Messages)

Without cryptographic signatures, no synchronous protocol can solve Interactive Consistency (or Byzantine Agreement) for `m` faulty processors unless **`n >= 3m + 1`**.

### 2.2 Three-Processor Counterexample (`n = 3, m = 1`)

Consider 3 processors `{A, B, C}` where at most 1 is faulty:

- If `A` is faulty and tells `B` `"0"` while telling `C` `"1"`, `B` sees `(A->0, C->1)` and cannot distinguish this from the scenario where `A` is loyal (`0`) and `C` is faulty (lying to `B` that `A` said `1`).
- Conversely, `C` sees `(A->1, B->0)` and cannot distinguish `A` being faulty from `B` being faulty.
- By symmetry, any deterministic decision rule that satisfies Validity in the loyal-`A` scenarios violates Agreement in the faulty-`A` scenario.

## 3. Algorithms and Complexity Comparison

| Protocol Variant          | Fault Tolerance Threshold                   | Synchronous Rounds | Message Complexity                                                    | Cryptographic Assumption                          |
| :------------------------ | :------------------------------------------ | :----------------- | :-------------------------------------------------------------------- | :------------------------------------------------ |
| Oral Messages (`OM(m)`)   | `n >= 3m + 1`                               | `m + 1`            | `O(n^(m+1))` (exponential in `m`)                                     | None (authenticated point-to-point channels only) |
| Signed Messages (`SM(m)`) | `n >= m + 2` (or any `n > m` for agreement) | `m + 1`            | Exponential in `m` (later reduced to polynomial by Dolev-Strong 1983) | Unforgeable digital signatures                    |

### 3.1 Recursive Structure of `OM(m)`

- **Base case `OM(0)`**: Commander sends its value to every lieutenant; each lieutenant uses the received value (or default if missing).
- **Inductive step `OM(m)` (`m > 0`)**:
  1. Commander sends value `v` to each of the `n - 1` lieutenants.
  2. Each lieutenant `i` acts as commander in `OM(m - 1)` to relay its received `v_i` to the other `n - 2` lieutenants.
  3. Each lieutenant outputs `majority(v_1, ..., v_{n-1})`.

## 4. Modern System Implications

- **Quorum Sizing**: Every unauthenticated or partially synchronous BFT consensus protocol (PBFT, Tendermint, HotStuff, Raft-BFT variants) inherits the `n >= 3f + 1` bound for safety and liveness under `f` Byzantine faults.
- **Round Lower Bound**: Fischer & Lynch (1982) proved `m + 1` rounds is also a **lower bound** for deterministic synchronous Byzantine agreement.
- **Polynomial Replacement**: Because `OM(m)` uses `O(n^(m+1))` messages, practical BFT protocols replace recursive full-tree relaying with signed quorum certificates (reducing per-view communication to `O(n^2)` in PBFT or `O(n)` in HotStuff).

## 5. Implementation & Audit Checklist for Spec-Gen

- Enforce `n >= 3f + 1` for unauthenticated or partially synchronous BFT quorum configurations; never allow `n <= 3f` (e.g., 3-node clusters cannot tolerate `f = 1` Byzantine fault without external trusted hardware/synchrony).
- Separate **channel authentication** (knowing who sent a direct hop) from **unforgeable transferable signatures** (proving what a third party originally signed).
- Verify default-value fallback on missing/malformed messages so silent faults cannot stall deterministic `majority()` aggregation.
