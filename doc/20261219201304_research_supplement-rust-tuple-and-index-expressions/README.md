# Research Supplement: Rust Reference Tuple and Tuple Indexing Expressions

- **Track / Cells**: Track D (`D544-D546`)
- **Batch**: `21513-b410` (`code-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - [The Rust Reference: Tuple and index expressions](https://doc.rust-lang.org/reference/expressions/tuple-expr.html)

## Overview

The Rust Reference specifies both tuple construction expressions (`TupleExpression`) and tuple indexing expressions (`TupleIndexingExpression`) as distinct grammar and semantic constructs from parenthesized expressions, named field access, and array/slice indexing.

## Tuple Expression Semantics

- **Grammar**: `TupleExpression -> ( TupleElements? )`, where `TupleElements -> ( Expression , )+ Expression?`.
- **Value Expression**: A tuple expression is a value expression evaluating to a newly constructed tuple whose arity equals the number of initializer operands, initializing fields `0`, `1`, ..., `N-1` in order.
- **Unit and 1-ary Disambiguation**: An empty `()` constructs the unit tuple `()`. A 1-ary tuple expression requires a trailing comma (e.g., `(x,)`) to distinguish it from a grouped parenthetical expression `(x)`.

## Tuple Indexing Expression Semantics

- **Grammar and Index Syntax**: `TupleIndexingExpression -> Expression . TUPLE_INDEX`. The tuple index must be a decimal integer literal with no leading zeros, underscores, or type suffix (e.g., `0` and `2` are valid; `01`, `0_`, and `0i32` are invalid).
- **Type Requirement and Place Semantics**: The tuple operand must have a tuple type or tuple struct type containing that numeric field name. As a place expression, `expr.N` evaluates directly to the location of field `N`.
- **Call-Expression Distinction**: Unlike named field access expressions (where `x.f()` is parsed as a method call), a tuple indexing expression can directly serve as the function operand of a call expression (`x.0()`), because method names cannot be numbers.
- **Arrays and Slices Excluded**: Accessing elements of arrays or slices requires array/slice indexing (`arr[i]`) or slice patterns rather than tuple indexing syntax.

## Specification and Design Takeaways

1. **Parser Disambiguation Rules**: Leading-zero/suffix restrictions on `TUPLE_INDEX` and the mandatory trailing comma for 1-ary tuples keep Rust's expression grammar unambiguous without context-sensitive lookahead.
2. **Place vs Value Classification**: Treating tuple construction as a value expression and tuple indexing as a place expression directly governs borrow-checker field splitting and mutable projection semantics.
