# Research Supplement: The Rust Reference -- Loop Expressions

- **Track / Slice**: Track D (`D634-D636`)
- **Batch**: `21513-b478` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: _Loop expressions -- The Rust Reference_, `https://doc.rust-lang.org/reference/expressions/loop-expr.html` (with divergence rules cross-referenced at `https://doc.rust-lang.org/reference/divergence.html`)

## 1. The Four Loop Expression Forms

The Rust Reference defines four loop expression categories:

1. **Infinite `loop` (`loop { ... }`)**: Executes continuously until exited via an associated `break` (or another diverging control transfer such as `return`).
2. **Predicate `while` and `while let`**: Loops while a boolean condition holds, or while a scrutinee matches a pattern. A labeled `while let` desugars directly to a labeled `loop` containing a `match`:
   - `'label: while let PATS = EXPR { /* body */ }` is equivalent to `'label: loop { match EXPR { PATS => { /* body */ }, _ => break, } }`.
   - Multiple patterns joined with `|` follow the same semantics as `|` in `match` arms.
3. **Iterator `for`**: Pulls items from an iterator, matches each yielded value against an irrefutable pattern, runs the body, and returns control to the loop head until the iterator is exhausted.
4. **Labeled block expression (`'label: { ... }`)**: Executes its body once, while permitting early exit via a labeled `break 'label` (optionally with a value).

## 2. Labels, Hygiene, and Targeting

- **Syntax**: A `LoopLabel` is written as a lifetime token followed by a colon (`'foo: loop { ... }`, `'bar: while false {}`, `'humbug: for _ in 0..0 {}`).
- **Hygiene and Shadowing**: Loop labels follow the same lexical hygiene and shadowing rules as local variables; an inner `'a: loop` shadows an outer `'a: loop` for `break 'a` and `continue 'a` inside the inner body.
- **Default Target**: Unlabeled `break` and `continue` target the innermost enclosing `loop`, `while`, or `for` loop.
- **Labeled Block Constraint**: Unlike `loop`/`while`/`for`, a labeled block expression MUST begin with a label, and any `break` targeting that labeled block MUST explicitly include the label (it is never optional).
- **Placement Rule**: Both `break` and `continue` are only permitted inside the body of a loop (or labeled block for labeled `break`). For `for` loops, `continue` returns control to the iterator call-expression controlling the loop head.

## 3. Break Values and Divergence Rules

| Construct                              | Value / Type Rule                                                                       | Divergence (`!`) Behavior                                                                                                               |
| -------------------------------------- | --------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| `loop` without associated `break`      | Type is `!`                                                                             | Always diverges (`expr.loop.infinite.diverging`).                                                                                       |
| `loop` with associated `break`         | Type must unify with all associated `break EXPR` operands (bare `break` supplies `()`). | Does not diverge if any `break` operand does not diverge; diverges if all `break` operands diverge (`expr.loop.break-value.diverging`). |
| `break` / `continue` expression itself | Type is `!`                                                                             | Transfers control immediately; never produces a value at the statement site.                                                            |
| Labeled block `'a: { ... }`            | Type unifies the tail expression and any `break 'a EXPR` operands.                      | Follows `loop.block-labels.type` and block divergence rules.                                                                            |

## 4. Specification-Generation Relevance

1. **Unified Desugaring**: Expressing `while let` in terms of `loop` + `match` + `break` minimizes the core control-flow IR needed by static analyzers and code generators.
2. **Exact Divergence Typing**: Distinguishing a `loop` with non-diverging `break` from one whose `break` operands all diverge prevents false unreachable-code or missing-return diagnostics.
3. **Mandatory Label on Block Breaks**: Treating labeled blocks as non-looping break targets that require explicit labels prevents accidental capture of unlabeled `break` inside nested loops.
