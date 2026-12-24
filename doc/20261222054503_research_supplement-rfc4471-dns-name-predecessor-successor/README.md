# Research Supplement: RFC 4471 -- Derivation of DNS Name Predecessor and Successor

- **Issue Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Track / Slot**: Track E (`E697-E699`)
- **Primary Standard**: IETF RFC 4471 (September 2006), _Derivation of DNS Name Predecessor and Successor_
- **Related Standards**: RFC 4034 Section 6.1 (Canonical DNS Name Order), RFC 4470 (Minimally Covering NSEC Records), RFC 1035 (Domain Name Wire Format)
- **Producer Mode**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Scope and Motivation

RFC 4470 (_Minimally Covering NSEC Records and DNSSEC On-line Signing_) mitigates DNSSEC zone enumeration by synthesizing `NSEC` records whose owner name and Next Domain Name tightly bracket a queried non-existent name `Q`. RFC 4471 defines the exact mathematical and algorithmic derivation of the **canonical predecessor** and **canonical successor** of any DNS domain name `Q` within a zone `Z` under RFC 4034 Section 6.1 canonical DNS name order, respecting DNS wire-format constraints (max 63 octets per label, max 255 octets per full domain name).

## 2. Canonical DNS Name Ordering Recap (RFC 4034 Section 6.1)

1. Domain names are compared **right-to-left** by label (from the root label toward the leftmost label).
2. Within each label, octets are compared left-to-right as unsigned 8-bit integers (`0x00`..`0xFF`), with ASCII uppercase letters `A`--`Z` (`0x41`--`0x5A`) treated identically to lowercase `a`--`z` (`0x61`--`0x7A`).
3. If two names share a common suffix of labels, the shorter name (fewer labels) sorts **before** the longer name (e.g., `example.` < `a.example.`).
4. Within a zone `Z`, the zone apex `Z` is strictly the minimum name; wrap-around in `NSEC` chains sends the maximum name in `Z` back to `Z`.

## 3. Alphabet and Wire-Length Constraints

Let `A` be the ordered alphabet of valid label octets (`0x00`..`0xFF` excluding uppercase `0x41`--`0x5A` after canonical lowercasing, or a restricted operational subset such as hostname/LDH characters or `\000`..`\255`).

- Let `min_octet` be the smallest octet in `A` (typically `0x00`, or `0x2D` `-` in restricted alphabets) and `max_octet` be the largest octet in `A` (typically `0xFF`, or `0x7A` `z` in restricted alphabets).
- **Label length limit**: `1 <= len(label) <= 63`.
- **Total wire-length limit**: `len(wire(name)) <= 255` octets (including length octets and the trailing `0x00` root label).

## 4. Exact Algorithms (RFC 4471 Section 3)

### 4.1 Canonical Successor of `Q` within Zone `Z`

To find the immediate canonical successor `succ(Q)` in zone `Z`:

1. **Case 1 -- Can prepend a child label**: If `len(wire(Q)) + 2 <= 255` (room for a 1-octet length byte plus a 1-octet label), prepend the single-octet label `[min_octet]` to `Q`:
   - `succ(Q) = [min_octet] . Q` (e.g., `\000.example.com.`).
2. **Case 2 -- Wire length full (cannot prepend a child label)**: Inspect the leftmost label `L` of `Q`:
   - If `len(L) < 63` AND `len(wire(Q)) + 1 <= 255`, append `min_octet` to the end of `L`.
   - Otherwise, scan `L` from right to left for the rightmost octet `c < max_octet`. If found, increment `c` to the next octet in `A` (skipping `0x41`--`0x5A` if using full 8-bit alphabet) and truncate any octets to its right.
   - If every octet in `L` equals `max_octet`, strip `L` from `Q` and repeat on the new leftmost label until reaching zone apex `Z` (in which case `succ(Q)` wraps to `Z`).

### 4.2 Canonical Predecessor of `Q` within Zone `Z`

To find the immediate canonical predecessor `pred(Q)` in zone `Z`:

1. **Case 1 -- `Q == Z` (Zone Apex)**: `pred(Z)` is the canonical maximum name in zone `Z` (constructed by prepending maximum-length labels of `max_octet` until hitting the 255-octet wire limit).
2. **Case 2 -- Leftmost label `L` equals `[min_octet]`**: Strip `L` from `Q`; the parent name is the immediate canonical predecessor (`pred(\000.example.) = example.`).
3. **Case 3 -- General leftmost label `L`**:
   - Decrement the rightmost octet `c` of `L` to the previous octet in `A` (skipping `0x41`--`0x5A`); if `c == min_octet`, strip `c` from the end of `L` (and stop immediately -- stripping a trailing `min_octet` already yields the exact predecessor label).
   - If `c` was decremented to a smaller octet `c'`, pad `L` on the right with `max_octet` up to `min(63, remaining_wire_budget)`, and then prepend additional maximum-length labels of `max_octet` until the 255-octet wire limit is reached.

## 5. Practical Epsilon-Function Approximation (RFC 4471 Section 3.1.3)

Generating full 255-octet padded predecessors/successors bloats DNS responses and risks exceeding UDP MTU. RFC 4471 Section 3.1.3 notes that for RFC 4470 minimally covering `NSEC` generation, an online signer does not need the exact 255-octet predecessor/successor -- it only needs a name `P` strictly between the nearest existing name `< Q` and `Q`, and a name `S` strictly between `Q` and the nearest existing name `> Q`. Using a short epsilon label (e.g., `\000` for successor and decrementing one octet or truncating for predecessor) keeps synthesized `NSEC` records compact while preventing zone walking.

## 6. Implementation & Audit Checklist for Spec-Gen

- Normalize all ASCII uppercase octets (`0x41`--`0x5A`) to lowercase (`0x61`--`0x7A`) before computing predecessor/successor steps; never emit an uppercase octet as the "next" or "previous" distinct canonical octet.
- Enforce both the 63-octet label ceiling and the 255-octet total wire-length ceiling (accounting for the 1-octet length prefix per label and the 1-octet root terminator).
- Handle zone-apex wrap-around (`Q == Z`) explicitly so `pred(Z)` and `succ(max_in_Z)` remain strictly within zone `Z`.
- Verify that for any synthesized pair `(P, S)` bracketing `Q`, `P < Q < S` holds strictly under RFC 4034 Section 6.1 comparison and no existing authoritative owner name lies in `(P, S)`.
