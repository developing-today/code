# Undo/Redo Architectures, Command Stacks, and Non-Linear Undo Trees

- **Workstream**: `#21513` (Refs `#18437`, `#20785`)
- **Track / Cells**: Track F (`F46`, `F47`, `F48`)
- **Status**: Additive research supplement (touches no frozen `2026-12-02` track records)
- **Producer seat / batch**: `code-producer-seat` / `21513-b37`
- **Date (UTC)**: `2026-12-11T23:59:00Z`

## 1. Purpose and Scope

In an interactive editor and knowledge workspace like `pkgs/id`, undo/redo is the primary safety net that encourages fearless editing. Yet naive linear undo stacks silently discard redo branches whenever the user types after undoing, and they break down completely when remote peers concurrently edit the same document. This supplement compares classic editor undo models (Emacs, Vim), modern transactional/collaborative histories (CodeMirror 6, ProseMirror), and Rust command-pattern libraries (`undo`).

## 2. Primary Precedents and Mechanisms

### F46: Linear Command Stacks vs. Lossless Undo Models

- **Command Pattern (`undo` crate)**: Encapsulates every state mutation as an invertible `Edit` (`apply` / `undo`, optionally `merge` for coalescing adjacent keystrokes) organized into either a linear `Record` stack or a branching `History` tree ([Rust `undo` crate](https://docs.rs/undo/latest/undo/)).
- **Emacs Linear-Ring Undo**: GNU Emacs records undo actions themselves as entries on the undo list, separated by `nil` change-group boundaries. Because undoing is itself undoable, no previous state is ever silently truncated when branching, and Emacs even supports selective undo within an active text region ([GNU Emacs Lisp Manual: Undo](https://www.gnu.org/software/emacs/manual/html_node/elisp/Undo.html)).
- **Vim Persistent Undo Tree**: Vim models edit history as an explicit tree of numbered states with timestamps, allowing users to jump across branches (`g-` / `g+`, `:earlier` / `:later`) and optionally persist the undo tree across sessions in a sidecar file verified against the buffer's hash ([Vim Undo Documentation](https://vimhelp.org/undo.txt.html)).

### F47: Transaction Grouping, Selection Restoration, and Coalescing

- **CodeMirror 6 `@codemirror/commands` History**: Treats every state change as an immutable `Transaction` carrying explicit `addToHistory` annotations, groups rapid sequential edits within a configurable `newGroupDelay` window, and restores exact multi-cursor selection ranges on undo/redo ([CodeMirror 6 History Reference](https://codemirror.net/docs/ref/#commands.history)).
- **Ergonomic Grouping Rules**:
  - Coalesce consecutive character insertions or deletions within ~500 ms unless interrupted by cursor movement, paste, formatting, or explicit save boundaries.
  - Exclude non-user background mutations (remote sync, spellcheck decorations, ephemeral UI state) via explicit `addToHistory: false` annotations so `Ctrl+Z` never undoes invisible plumbing.

### F48: Collaborative / Local-Only Undo over Concurrent Edits

- **ProseMirror `prosemirror-history`**: Separates _local_ user steps from _remote_ peer steps. When a remote transaction arrives, ProseMirror rebases (maps) the local undo stack's inverse steps through the remote position mapping so pressing `Ctrl+Z` undoes _only the local user's last action_ without clobbering a collaborator's concurrent edits ([ProseMirror History Reference](https://prosemirror.net/docs/ref/#history)).
- **CRDT Alignment**: In a CRDT-backed editor (such as Automerge/Yjs/ProseMirror collab), undo is a _forward compensating operation_ rather than a raw snapshot rollback, preserving monotonic causality across synced peers.

## 3. Comparative Design Matrix

| Model                      | Preserves Branched Redo | Collaborative-Safe  | Session Persistence   | UX Complexity                  |
| :------------------------- | :---------------------- | :------------------ | :-------------------- | :----------------------------- |
| Simple linear stack        | No (truncated on edit)  | No                  | Optional              | Lowest                         |
| Emacs undo-as-entry        | Yes (linearized)        | Single-user         | Optional              | Medium (surprising to novices) |
| Vim undo tree              | Yes (explicit tree)     | Single-user         | Built-in (`undofile`) | High (needs tree/time UI)      |
| CodeMirror 6 / ProseMirror | Linear default + rebase | Yes (step rebasing) | External              | Low (familiar `Ctrl+Z`)        |

## 4. Concrete Implications for `pkgs/id`

1. **Isolate local undo from remote sync**: Tag every editor transaction with its origin (`local-user`, `remote-sync`, `system-format`) and map local inverse steps across incoming remote changes so `Ctrl+Z` never reverts a peer's work.
2. **Coalesce by intent, not raw keystrokes**: Group typing bursts with a ~500 ms window and hard boundaries on paste, selection jumps, and structural commands; always restore cursor/selection state on undo.
3. **Avoid silent history loss on major operations**: For destructive multi-document or bulk operations (delete, rename, bulk retag), pair in-editor undo with an explicit recoverable tombstone or undo-tree snapshot.

## 5. Primary Sources (Verified HTTP 200)

1. GNU Emacs Lisp Reference Manual, _Undo_: https://www.gnu.org/software/emacs/manual/html_node/elisp/Undo.html
2. Vim Documentation, _Undo and Redo (`undo.txt`)_: https://vimhelp.org/undo.txt.html
3. CodeMirror 6 Reference Manual, _History (`@codemirror/commands`)_: https://codemirror.net/docs/ref/#commands.history
4. ProseMirror Reference Manual, _`prosemirror-history`_: https://prosemirror.net/docs/ref/#history
5. Rust `undo` Crate Documentation: https://docs.rs/undo/latest/undo/

- **ProseMirror `prosemirror-history`**: Separates _local_ user steps from _remote_ peer steps. When a remote transaction arrives, ProseMirror rebases (maps) the local undo stack's inverse steps through the remote position mapping so pressing `Ctrl+Z` undoes _only the local user's last action_ without clobbering a collaborator's concurrent edits ([ProseMirror History Reference](https://prosemirror.net/docs/ref/#history)).
- **CRDT Alignment**: In a CRDT-backed editor (such as Automerge/Yjs/ProseMirror collab), undo is a _forward compensating operation_ rather than a raw snapshot rollback, preserving monotonic causality across synced peers.
  | Model | Preserves Branched Redo | Collaborative-Safe | Session Persistence | UX Complexity |
  | :--- | :--- | :--- | :--- | :--- |
  | Simple linear stack | No (truncated on edit) | No | Optional | Lowest |
  | Emacs undo-as-entry | Yes (linearized) | Single-user | Optional | Medium (surprising to novices) |
  | Vim undo tree | Yes (explicit tree) | Single-user | Built-in (`undofile`) | High (needs tree/time UI) |
  | CodeMirror 6 / ProseMirror | Linear default + rebase | Yes (step rebasing) | External | Low (familiar `Ctrl+Z`) |

1. GNU Emacs Lisp Reference Manual, _Undo_: https://www.gnu.org/software/emacs/manual/html_node/elisp/Undo.html
2. Vim Documentation, _Undo and Redo (`undo.txt`)_: https://vimhelp.org/undo.txt.html
3. CodeMirror 6 Reference Manual, _History (`@codemirror/commands`)_: https://codemirror.net/docs/ref/#commands.history
4. ProseMirror Reference Manual, _`prosemirror-history`_: https://prosemirror.net/docs/ref/#history
