# Research Supplement: RFC 9535 JSONPath -- Query Expressions for JSON

- **Batch**: `21513-b232` | **Track**: `C` (`C307`-`C309`)
- **Primary Source**: [RFC 9535: JSONPath: Query Expressions for JSON](https://www.rfc-editor.org/info/rfc9535/)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. C307 -- Data Model, Selectors, and Normalized Paths

RFC 9535 standardizes JSONPath as a companion to JSON Pointer (RFC 6901) for selecting and extracting zero or more nodes from a valid JSON (RFC 8259) value (the **query argument**).

- **Nodes and Nodelists**: Every query evaluates to a **nodelist** of `(value, location)` pairs. `$` identifies the root node, and `@` identifies the current node inside a filter expression.
- **Segments and Five Selectors**: Queries consist of child segments (`[<selectors>]` or shorthand `.name` / `.*`) and descendant segments (`..[<selectors>]`, recursive transitive closure). The five standard selectors are:
  1. **Name selector** (`'name'` / `"name"`): Exact Unicode scalar-value match (no Unicode normalization applied).
  2. **Wildcard selector** (`*`): All object member values (unordered) or array elements (in index order).
  3. **Index selector** (`i`, negative indexes count from array end).
  4. **Array slice selector** (`start:end:step`, with `step == 0` selecting nothing).
  5. **Filter selector** (`?<logical-expr>`): Evaluates boolean predicates against each child node.
- **Normalized Paths (RFC 9535 Section 2.7)**: Every matched node has a canonical, unambiguous single-quoted bracket form (e.g., `$['store']['book'][0]['title']`) that uniquely identifies that node in the query argument regardless of shorthand or double-quote syntax in the input query.

## 2. C308 -- Filter Type System and Standard Function Extensions

RFC 9535 introduces a static, compile-time **three-type system** (`ValueType`, `LogicalType`, `NodesType`) for filter expressions and function extensions, eliminating the silent coercion ambiguities of legacy JSONPath dialects:

- **Parse-Time Well-Typedness**: Malformed or ill-typed queries (such as passing a non-singular `NodesType` expression like `@.*` to a function expecting `ValueType`) MUST be rejected at parse time rather than silently returning empty results at evaluation time.
- **Five Standard Function Extensions**:
  - `length(ValueType) -> ValueType`: Returns Unicode code-point count for strings, element count for arrays, member count for objects, or `Nothing` otherwise.
  - `count(NodesType) -> ValueType`: Returns the number of nodes in a nodelist.
  - `match(ValueType, ValueType) -> LogicalType`: Full-string anchored I-Regexp (RFC 9485) match.
  - `search(ValueType, ValueType) -> LogicalType`: Substring I-Regexp (RFC 9485) match (invalid regex patterns evaluate to `LogicalFalse`).
  - `value(NodesType) -> ValueType`: Extracts the value if the nodelist contains exactly one node, or `Nothing` otherwise.
- **IANA Function Extensions Registry**: Additional functions can be registered cleanly without changing core grammar or type-checking rules.

## 3. C309 -- Interoperability Pitfalls and Spec-Gen Invariants

- **Object Member Ordering**: Because JSON objects are unordered, wildcard (`[*]`) and descendant (`..`) traversals over objects have implementation-defined member order; tests and pipelines MUST NOT rely on deterministic key ordering across parsers.
- **I-Regexp Portability**: By mandating RFC 9485 (I-Regexp) instead of host-language PCRE/JS regexes, `match()` and `search()` exclude backreferences, lookarounds, and dot-matches-newline quirks, guaranteeing identical behavior across Rust, Go, Java, and Python implementations.
- **Spec-Gen Invariants**: Any RFC 9535 query engine or schema validator MUST enforce: (1) strict compile-time rejection of ill-typed function calls per Section 2.4, (2) unnormalized Unicode scalar-value string equality and code-point `length()` counting, (3) canonical single-quoted Normalized Path emission for every matched node, and (4) I-Regexp compliance with `LogicalFalse` on invalid patterns.
