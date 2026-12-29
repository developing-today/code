# Track A Supplement (A52-A54): Document Version Diffing, Three-Way Merge & Patience/Histogram Diff

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track A (Document Model, Formats & Hypertext) -- `A52`, `A53`, `A54`
- **Created**: 2026-12-12T01:32:00Z

## 1. Scope & Motivation

While ID uses real-time collaborative editing for live sessions, users still need
human-readable version history diffs, snapshot comparisons across named revisions,
and deterministic three-way merges when reconciling disconnected file exports or
plain-text/Markdown imports. Choosing the right diff algorithm directly affects
readability: minimal edit scripts frequently misalign boilerplate delimiters (`}`,
blank lines, Markdown headings), obscuring actual author intent.

## 2. Line-Based Diff Algorithms (`A52`)

| Algorithm       | Core Heuristic                                                                        | Complexity                       | Human Readability on Prose/Code                                                                 | Rust Crate Support      |
| --------------- | ------------------------------------------------------------------------------------- | -------------------------------- | ----------------------------------------------------------------------------------------------- | ----------------------- |
| **Myers O(ND)** | Shortest edit script (SES) via greedy diagonal search                                 | O((N+M)D)                        | Fast and minimal, but can split logical blocks across repeated braces/blank lines               | `similar`, `imara-diff` |
| **Patience**    | Anchors LCS strictly on lines appearing _uniquely_ once in both inputs, then recurses | O(N log N) typical               | High readability on structured code/headings; avoids matching common blank lines                | `similar`               |
| **Histogram**   | Generalizes Patience by preferring lowest-occurrence lines (not only unique ones)     | Faster than Patience in practice | Best default balance of speed and readable block alignment (Git's modern preferred alternative) | `imara-diff`            |

Primary references:

- Git diff algorithms (`myers`, `minimal`, `patience`, `histogram`): https://git-scm.com/docs/git-diff
- Git three-way merge (`git-merge-file`, `diff3`/`zdiff3`): https://git-scm.com/docs/git-merge-file
- Difftastic structural/AST-aware diffing: https://difftastic.wilfred.me.uk/
- Rust `similar` crate: https://docs.rs/similar/latest/similar/
- Rust `imara-diff` crate: https://docs.rs/imara-diff/latest/imara_diff/

## 3. Three-Way Merge & Conflict Presentation (`A53`)

When reconciling two concurrent document snapshots (`ours` and `theirs`) against a
common ancestor (`base`), standard `diff3` partitions the file into unchanged regions,
one-sided edits (auto-merged), and overlapping edits (conflicts):

- **Classic 2-way conflict markers** (`<<<<<<<` / `=======` / `>>>>>>>`) omit the
  common ancestor, forcing authors to guess what changed on each side.
- **`diff3` markers** add `||||||| base`, revealing the exact original lines so users
  can tell whether a line was deleted on one side or added on the other.
- **`zdiff3` (zealous diff3)** trims identical leading/trailing lines shared by both
  sides out of the conflict hunk, reducing false-positive conflict spans without
  losing ancestor context.
- **Word- and character-level refinement**: For Markdown and prose documents in ID,
  running a second-pass word-level diff inside changed paragraphs highlights single-word
  edits rather than marking an entire 200-word paragraph as replaced.

## 4. Structural & AST-Aware Diffing (`A54`)

Line-based diffs remain brittle under reflowed Markdown paragraphs, re-indented code
blocks, or reformatted JSON/YAML frontmatter. Structural diff engines such as
Difftastic parse both revisions into syntax trees (via Tree-sitter) and compute
minimum-cost tree edits over AST nodes:

- **Advantages**: Ignores insignificant whitespace/reformatting, tracks moved blocks
  inside nested syntax, and highlights exact changed identifiers or YAML keys.
- **Trade-offs**: Higher CPU/memory cost on large files (requires graceful fallback to
  Histogram line diff above a node-count budget) and per-language grammar coverage.

## 5. Actionable Recommendations for ID

1. Adopt **Histogram** diff (via `imara-diff` in Rust) as the default revision-history
   line diff engine for ID documents, avoiding Myers' brace/blank-line misalignment.
2. Layer a **word-level inline diff** (`similar`) over modified prose hunks so
   Markdown revision views spotlight exact phrase edits.
3. Use **`zdiff3`-style ancestor-preserving conflict blocks** whenever reconciling
   disconnected plain-text imports or offline snapshots outside the live CRDT stream.
4. Reserve **AST-aware structural diffing** as an optional, node-budgeted view for
   structured frontmatter/code documents with automatic Histogram fallback.
   | Algorithm | Core Heuristic | Complexity | Human Readability on Prose/Code | Rust Crate Support |
   | --- | --- | --- | --- | --- |
   | **Myers O(ND)** | Shortest edit script (SES) via greedy diagonal search | O((N+M)D) | Fast and minimal, but can split logical blocks across repeated braces/blank lines | `similar`, `imara-diff` |
   | **Patience** | Anchors LCS strictly on lines appearing _uniquely_ once in both inputs, then recurses | O(N log N) typical | High readability on structured code/headings; avoids matching common blank lines | `similar` |
   | **Histogram** | Generalizes Patience by preferring lowest-occurrence lines (not only unique ones) | Faster than Patience in practice | Best default balance of speed and readable block alignment (Git's modern preferred alternative) | `imara-diff` |
