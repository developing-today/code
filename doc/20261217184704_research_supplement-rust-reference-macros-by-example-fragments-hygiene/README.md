# Rust Reference: Macros by Example (macro_rules! Fragment Specifiers, Repetitions, Scoping, and Hygiene)

- **Batch**: `21513-b311` (`Track D`, cells `D412`-`D414`)
- **Primary Source**: https://doc.rust-lang.org/reference/macros-by-example.html
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Rule Structure and Expansion Contexts

`macro_rules!` defines declarative syntax extensions ("macros by example") consisting of one or more `MacroMatcher => MacroTranscriber` rules enclosed in matching delimiters (`()`, `[]`, or `{}`). Declarative macros can expand into expressions, statements, items (including traits, impls, and foreign items), types, or patterns.

## 2. Metavariable Fragment Specifiers and Edition Differences

Matchers bind syntax fragments using `$name:frag_spec`, where valid fragment specifiers are:

- `block` (`BlockExpressionNoInnerAttributes`), `expr` (`Expression`), `expr_2021`, `ident` (identifier or keyword except `_`, raw identifier, or `$crate`), `item`, `lifetime`, `literal` (`-?LiteralExpression`), `meta` (attribute contents), `pat`, `pat_param` (`PatternNoTopAlt`), `path` (`TypePath`), `stmt` (statement without trailing semicolon, except item statements requiring semicolons), `tt` (single token or delimited token tree), `ty`, and `vis` (possibly empty visibility qualifier).
- **Rust 2021 (`pat` vs. `pat_param`)**: Starting in Rust 2021, `pat` matches top-level or-patterns (`Pattern`), whereas pre-2021 `pat` matched `PatternNoTopAlt` (now preserved via `pat_param`). The edition in effect at the `macro_rules!` **definition** governs this behavior.
- **Rust 2024 (`expr` vs. `expr_2021`)**: Prior to Rust 2024, `expr` did not match `UnderscoreExpression` or `ConstBlockExpression` at the top level (only in subexpressions). `expr_2021` retains the pre-2024 grammar for backward compatibility.

## 3. Forwarding Matched Fragments and Repetitions

- **Opaque Fragment Forwarding**: Once a macro captures a metavariable with a non-token fragment specifier (such as `$x:expr`) and forwards `$x` to another macro, the second macro cannot match inside `$x` with literal tokens -- it can only match `$x` with a fragment specifier of the same type. Only `ident`, `lifetime`, and `tt` fragments remain transparent and matchable against literal tokens when forwarded.
- **Repetition Operators**: `$( ... ) sep op` supports `*` (zero or more), `+` (one or more), and `?` (optional, zero or one occurrence), with an optional separator token (excluding delimiters and repetition operators).

## 4. Scoping and Hygiene

- **Textual vs. Path-Based Scope**: By default, `macro_rules!` uses **textual scope** (dependent on declaration order in source files and module inclusion order). Exporting macros (e.g., via `#[macro_export]`) or importing them by path switches resolution to **path-based scope**, matching normal item visibility and module path rules.
- **Hygiene**: Local variable bindings introduced inside a `macro_rules!` expansion do not collide with or shadow identically named local variables in the caller's scope (mixed-site hygiene), avoiding the accidental identifier capture hazards of C preprocessor macros.

## 5. Operational Invariants for Spec-Gen Tooling

- When writing helper macros that delegate parsed inputs to inner matcher arms with literal tokens, capture as `tt`, `ident`, or `lifetime` (or re-match with the exact same fragment specifier).
- Pin `expr_2021` or `pat_param` explicitly when authoring macros that must maintain follow-set compatibility across Rust 2018, 2021, and 2024 crates.
