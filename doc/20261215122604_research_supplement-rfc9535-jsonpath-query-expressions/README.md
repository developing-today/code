# Track C Research Supplement: RFC 9535 JSONPath (Query Expressions for JSON)

- **Cells**: `C271`, `C272`, `C273`
- **Batch**: `21513-b205` (`code-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Data Model, Identifiers, and Selectors (C271)

RFC 9535 standardizes JSONPath as a UTF-8 query language that evaluates a query against a valid JSON value (the **query argument**) and outputs a **nodelist** of `(value, location)` pairs:

- **Identifiers**: `$` denotes the root node; `@` denotes the current node inside a filter expression.
- **Segments**: Child segments `[<selectors>]` evaluate against immediate children; descendant segments `..[<selectors>]` recursively visit the node and all descendants.
- **Five Selector Kinds**:
  - `name-selector` (object member lookup; exact Unicode scalar-value comparison with **no** Unicode normalization applied).
  - `wildcard-selector` (`*`, all member values or array elements).
  - `index-selector` (non-negative or negative from-end array index).
  - `slice-selector` (`start:end:step` array slicing).
  - `filter-selector` (`?<logical-expr>` boolean predicate over children).

## 2. Normalized Paths and Determinism (C272)

- **Normalized Path**: A canonical JSONPath form (`$['a'][0]['b']`) that uniquely identifies a single node's location using only bracketed single-quoted name selectors (with standardized escaping) and non-negative integer index selectors.
- **Error-Free Evaluation**: RFC 9535 separates syntax/well-typedness errors (rejected at parse time) from runtime evaluation: a valid, well-typed JSONPath query always evaluates without throwing runtime errors, producing an empty nodelist or `Nothing` when paths or types do not match.

## 3. Function Extension Type System and Built-Ins (C273)

RFC 9535 Section 2.4 defines a static three-type system for filter-expression functions -- `ValueType` (JSON value or `Nothing`), `LogicalType` (`LogicalTrue` / `LogicalFalse`), and `NodesType` (nodelist) -- with five standard IANA-registered functions:

| Function | Parameters             | Result        | Semantics                                                                    |
| -------- | ---------------------- | ------------- | ---------------------------------------------------------------------------- |
| `length` | `ValueType`            | `ValueType`   | Length of string (Unicode scalar count), array, or object; else `Nothing`    |
| `count`  | `NodesType`            | `ValueType`   | Number of nodes in a nodelist                                                |
| `match`  | `ValueType, ValueType` | `LogicalType` | Full-string I-Regexp (RFC 9485) match                                        |
| `search` | `ValueType, ValueType` | `LogicalType` | Substring I-Regexp (RFC 9485) match                                          |
| `value`  | `NodesType`            | `ValueType`   | Value of a single-node nodelist; `Nothing` for empty or multi-node nodelists |

## Sources

- IETF RFC 9535, _JSONPath: Query Expressions for JSON_: https://www.rfc-editor.org/info/rfc9535/
- IANA Registry, _JSONPath Function Extensions_: https://www.iana.org/assignments/jsonpath
  | Function | Parameters | Result | Semantics |
  | --- | --- | --- | --- |
  | `length` | `ValueType` | `ValueType` | Length of string (Unicode scalar count), array, or object; else `Nothing` |
  | `count` | `NodesType` | `ValueType` | Number of nodes in a nodelist |
  | `match` | `ValueType, ValueType` | `LogicalType` | Full-string I-Regexp (RFC 9485) match |
  | `search` | `ValueType, ValueType` | `LogicalType` | Substring I-Regexp (RFC 9485) match |
  | `value` | `NodesType` | `ValueType` | Value of a single-node nodelist; `Nothing` for empty or multi-node nodelists |
- IETF RFC 9535, _JSONPath: Query Expressions for JSON_: https://www.rfc-editor.org/info/rfc9535/
- IANA Registry, _JSONPath Function Extensions_: https://www.iana.org/assignments/jsonpath
