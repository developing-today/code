# Research Supplement: The Rust Reference -- Grammar Notation

- **Batch**: `21513-b559` (Track D, items `D742-D744`)
- **Primary Reference**:
  - [The Rust Reference: Notation](https://doc.rust-lang.org/reference/notation.html)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Core Lexical and Syntactical Conventions

The Rust Reference defines a uniform formal grammar notation (`[notation.grammar]`) across all language chapters to separate lexer tokens from parser productions:

- `CAPITAL` identifiers (such as `KW_IF` or `INTEGER_LITERAL`) denote tokens produced by the lexer.
- `ItalicCamelCase` identifiers (such as `LetStatement` or `Item`) denote syntactical productions.
- Monospace literals (`x`, `while`, `*`) match exact characters; when a monospace string appears in grammar rules referencing string tables (`[notation.grammar.string-tables]`), it acts as an implicit reference to a single member of that string table production.
- Unicode scalar values are written `U+xxxx..xxxxxx` (for example `U+0060`), and prose constraints are enclosed in angle brackets (`<any ASCII char except CR>`).

## 2. Repetition, Alternation, and Negation Operators

The notation combines extended regular operators with bounded and labeled repetitions:

- Standard quantifiers: `x?` (optional), `x*` (zero or more), `x+` (one or more), `( ... )` (grouping), `Rule1 Rule2` (sequence), and `|` (ordered alternation).
- Bounded repetitions: `x^(a..b)` for exclusive upper bounds (`HEX_DIGIT 1..6`) and `x^(a..=b)` for inclusive bounds (`HEX_DIGIT 1..=5`).
- Labeled repetitions: `x^(n:a..=b)` binds the matched repetition count to `n` (such as `# n:1..=255` for raw string delimiters), which a subsequent `x^n` matches the exact same number of times.
- Lookahead and negation: `!` asserts negative lookahead without consuming input (`!COMMENT`), `[ ... ]` and `[ a - z ]` match character sets/ranges, `~[ ... ]` matches any character except those listed, and `~ string` matches any characters except the specified sequence (such as `~ \n` or `~ */`).

## 3. Ordered Alternation and the Hard Cut Operator (`^`)

Rust Reference grammars use ordered alternation: alternatives are tried left to right and the first match wins. Normally, if an alternative fails mid-sequence, the parser backtracks to try the next alternative. The hard cut operator `^` (introduced to parsing expression grammars by Mizushima et al.) disables backtracking past the cut point: once every expression to the left of `^` has matched, the remainder of the sequence must match or parsing fails unconditionally.

This mechanism is essential for Rust tokens whose prefix is itself a valid token. For example, `c"` starts a C string literal while `c` alone is a valid identifier; placing a hard cut after `c"` (and similarly for byte literals `b' ^ ASCII_FOR_CHAR`, byte string literals, and raw string literals) ensures that once the opening delimiter is recognized, the lexer cannot backtrack and reinterpret the prefix as an identifier.

## 4. Relevance to developing-today/code

When authoring spec-gen grammars, DSL parsers, or lexical analyzers in `developing-today/code`:

1. Explicit hard-cut semantics prevent silent ambiguity and quadratic backtracking on prefixed literal tokens.
2. Labeled repetition notation (`n:a..=b` paired with `n`) cleanly models balanced delimiter counts without ad-hoc parser state.
3. Strict separation between lexer tokens (`CAPITAL`) and parser rules (`ItalicCamelCase`) keeps specification documents aligned with generated parser implementations.
