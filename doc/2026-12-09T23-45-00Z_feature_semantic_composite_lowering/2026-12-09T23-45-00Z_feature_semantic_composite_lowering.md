# Lowering the semantic/1 composite kinds (#21535)

## Intent

Ten `semantic/1` kinds from #5849 had no lowering arm and fell through
to a generic `<section data-kind>` in HTML (and to plain blocks in the
terminal, Gopher and Gemini lowerers): `dialog`, `menu`, `menu-item`,
`toolbar`, `sidebar`, `tabs`, `tab`, `master-detail`, `detail` and
`preference`. A Roc app that used them got markup with no semantics: a
menu whose items could not be pressed, a preference with no control.
The issue also asks to unify the #5849 compile-time registry
(`id-render/src/vocabulary.rs`) with the wire vocabulary
(`ALLOWED_SEMANTIC_KINDS` in `id-core`) as one data table.

## Plan

1. HTML lowering for the ten kinds, script-free (this slice).
2. Terminal lowering: box-drawn dialog and sidebar, numbered menu items
   and tabs, preference prompts.
3. Gopher and Gemini lowering: menu items and tabs as links,
   preferences as input prompts.
4. One data-driven table that both `vocabulary.rs` and the wire
   allowlist read, with a test that they cannot drift.

## 2026-12-09T23-45-00Z Progress: slice 1, HTML

`id-render/src/lower_semantic/composite.rs` lowers the ten kinds:

- `dialog`: an open, non-modal `<dialog>` labelled by its title. Its
  `show` slot gates it: false (`false`, `0`, `no`, `off` or empty) means
  it is not rendered, per #5849 §8. Other elements still ignore `show`;
  applying it universally is a separate change.
- `menu`: a `<menu>` inside a form that posts to the document's action
  route; each `menu-item` is a submit button carrying its action, and
  `disabled-when` true disables it.
- `toolbar`: `role="toolbar"` with its title as the label.
- `sidebar`: `<aside>` with its title as the label and heading.
- `tabs`: in-page links to every `tab` panel, then the panels, all
  visible without script.
- `master-detail` and `detail`: labelled regions.
- `preference`: a labelled native control named by `bind`: checkbox
  (toggle), select (choice, options from `item` children or a
  comma-separated `options`), number input with `min`/`max`, text input
  with `minlength`/`maxlength`. Constraint values that do not parse as
  numbers are dropped rather than echoed.

## 2026-12-10T00-20-00Z Progress: slice 2, terminal

Folded into the same PR. The terminal lowerer now gives the ten kinds
their own forms: a box-drawn dialog (ASCII `+= Title =+` in plain mode)
gated by `show`, menu items as `< Label >` buttons marked `(disabled)`,
a numbered tab index followed by each numbered panel, a `[ Title ]`
toolbar, a marked sidebar, and each preference as one prompt line
(`[x] Dark mode`, `Lang: [fr] (en | fr)`, `Size: [12] (8 to 16)`).
Plain mode still emits no escape bytes. Both lowerers dispatch on the
one `COMPOSITE_KINDS` list. Gopher, Gemini and the vocabulary
unification remain.
