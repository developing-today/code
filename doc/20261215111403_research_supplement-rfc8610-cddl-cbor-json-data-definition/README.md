# RFC 8610: Concise Data Definition Language (CDDL)

- **Track / Cells**: Track C (`C268`, `C269`, `C270`)
- **Batch**: `21513-b203` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Generative Grammar for CBOR and JSON

RFC 8610 defines **CDDL**, a human-readable, ABNF-inspired (RFC 5234) schema notation for expressing **CBOR** (RFC 8949 / STD 94) and **JSON** (RFC 8259) data structures in IETF specifications and validation tooling:

- **Types vs. Groups**:
  - A **type** rule names a set of data items (the first rule in a CDDL document is always the top-level type).
  - A **group** rule names a reusable sequence of key/value entries (e.g., `NameComponents = (? firstName: tstr, ? lastName: tstr)`) that can be spliced directly into maps or arrays.
- **Maps (`{}`) vs. Arrays (`[]`)**:
  - Wrapping a group in `{ ... }` constructs a **map** (key/value semantics, order-independent).
  - Wrapping a group in `[ ... ]` constructs an **array** (enforces element order; optional member keys serve as documentation).
- **Occurrence indicators**: Prefixing a group entry with `?` (0 or 1), `*` (0 or more), `+` (1 or more), or `n*m` bounds repetition; omitting an indicator marks an entry mandatory. Open extensibility is written explicitly (e.g., `* tstr => any`).

## 2. Standard Prelude, Ranges, and Control Operators

- **Automatic Prelude (Appendix D)**: Every CDDL specification implicitly includes predefined primitive names (`bool`, `int`, `uint`, `nint`, `float16`/`float32`/`float64`/`float`, `bstr`/`bytes`, `tstr`/`text`, `any`) plus standard CBOR-tagged types (`tdate`, `bigint`, `regexp`, `uri`).
- **Syntax gotcha with ranges**: Because `.` is a valid identifier continuation character in CDDL, range expressions between named bounds must include whitespace (`min .. max`, not `min..max`).
- **Control operators**: Postfix `.ctrl` operators (such as `.size`, `.bits`, `.regexp`, `.cbor`, `.default`, `.ne`) tighten type constraints and enable nested CBOR-in-bytestring validation without escaping the grammar.

## 3. Primary Sources

- RFC 8610 -- Concise Data Definition Language (CDDL): https://www.rfc-editor.org/info/rfc8610/
