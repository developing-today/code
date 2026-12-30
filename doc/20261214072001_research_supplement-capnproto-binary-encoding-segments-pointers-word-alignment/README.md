# Research Supplement: Cap'n Proto Binary Encoding -- 64-Bit Words, Segments & Pointer Tree Invariants

- **Batch**: `21513-b147` (`code-producer-seat`)
- **Track / Cells**: Track C (`C193`-`C195`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the zero-copy memory and wire layout of Cap'n Proto -- 64-bit word alignment, multi-segment message organization, root-pointer placement, and strict object-pointer tree invariants -- from the official [Cap'n Proto Encoding Specification](https://capnproto.org/encoding).

## 2. Primary Specification & Grounded Mechanics

### 2.1 64-Bit Word Alignment & Message Structure

- **64-Bit Words**: Cap'n Proto defines a **word** as 8 bytes (64 bits). Every object (struct, list, or blob) is aligned to an 8-byte word boundary with sizes measured in words, while primitive values inside a struct or list are aligned to multiples of their own size.
- **Message Tree & Root Pointer**: A Cap'n Proto **message** is a tree of objects whose root is always a struct. The **first word of the first segment** is always a pointer to the message's root struct.

### 2.2 Multi-Segment Layout & Pointer Invariants

- **Why Messages Split into Segments**: Physically, a message consists of one or more flat byte blobs called **segments**. Each segment must be loaded into contiguous memory so intra-segment relative pointers resolve quickly, while separate segments can sit at arbitrary relative memory addresses via inter-segment pointers. Multi-segment allocation avoids guessing final message size up front, avoids relocating already-written bytes when a buffer fills, and avoids huge contiguous allocations on 32-bit address spaces.
- **Strict Object Pointer Rules**: Pointers may **only** point to the start of an object (never into the middle of an object), and **at most one pointer** may point to any given object (enforcing a strict tree rather than an arbitrary DAG/graph with shared aliases).

## 3. Architecture & Operational Guardrails

| Hazard                                            | Root Cause                                                                                                                 | Guardrail                                                                                         |
| ------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| Unaligned memory faults on direct zero-copy reads | Casting an unaligned byte buffer (e.g., network slice not 8-byte aligned) directly to Cap'n Proto words                    | Allocate or copy received message segments into 8-byte aligned buffers before zero-copy traversal |
| Amplification / cycle DoS from untrusted messages | Malicious wire payloads violating the single-pointer-per-object tree invariant to create overlapping/cyclic pointer graphs | Enforce Cap'n Proto traversal-limit and nesting-depth caps on all untrusted readers               |
| Excess allocation churn on small messages         | Pre-allocating tiny first segments that immediately spill into many inter-segment hops                                     | Size the initial segment to fit the p95 message payload so common messages remain single-segment  |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Encoding Spec -- Cap'n Proto Documentation](https://capnproto.org/encoding)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Unaligned memory faults on direct zero-copy reads | Casting an unaligned byte buffer (e.g., network slice not 8-byte aligned) directly to Cap'n Proto words | Allocate or copy received message segments into 8-byte aligned buffers before zero-copy traversal |
  | Amplification / cycle DoS from untrusted messages | Malicious wire payloads violating the single-pointer-per-object tree invariant to create overlapping/cyclic pointer graphs | Enforce Cap'n Proto traversal-limit and nesting-depth caps on all untrusted readers |
  | Excess allocation churn on small messages | Pre-allocating tiny first segments that immediately spill into many inter-segment hops | Size the initial segment to fit the p95 message payload so common messages remain single-segment |
