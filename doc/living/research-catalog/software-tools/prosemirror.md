# ProseMirror

- **Status:** `Active Baseline`
- **Category:** `software-tool`
- **Tracking Issue(s):** `#28273`, `#28275`, `#28444`, `#26242`, `#26263`, `#26288`
- **Related Entries:** [`prosemirror-collab-steps.md`](../protocols-standards/prosemirror-collab-steps.md), [`id-graph-v1.md`](../protocols-standards/id-graph-v1.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

ProseMirror is a modular JavaScript toolkit for building schema-constrained rich-text editors using immutable document trees, invertible transform steps, and plugins.

## 2. Architecture / Mechanics / Specification

- Document state is strictly validated against a declarative `Schema` (nodes, marks, content expressions).
- Edits are represented as atomic `Step` objects that support rebasing (`prosemirror-collab`) for centralized-authority collaborative editing.
- Supports custom input rules, keymaps, decorations (collaborator carets, autocomplete popups), and undo history.

## 3. State of the Art & Prior Art

Comparable to Tiptap (built atop ProseMirror), Lexical, Slate, and CRDT-backed editors (Yjs/Automerge/Loro). Strengths: predictable schema invariants, invertible step logs, small bundle footprint. Limits: `prosemirror-collab` requires a central authority to sequence versions; true offline P2P merging requires pairing with a CRDT or explicit conflict-resolution UX.

## 4. Related Entities for Recursive Discovery

- Yjs / Automerge / Loro CRDTs
- Operational Transformation (OT) vs Sequence CRDTs
- `[[` wikilink autocomplete & embed decorations

## Supplemental: Relevance to `developing-today/code`

- Installed in `pkgs/id-explorer/package.json` (`prosemirror-{collab,commands,history,inputrules,keymap,model,schema-basic,schema-list,state,transform,view}`).
- Wave 1D/2D (`#28273`, `#28280`, `#28285`) added `Vault` `[[` autocomplete and Atlas embeds.
- Open follow-ups: `#26242` (auto-collapse chrome), `#26263` (conflict UX), `#26288` (collaborator presence/remote carets).
