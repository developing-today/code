# Research Supplement: Text-as-Interface Workspaces -- Acme, Oberon, and Emacs (Track A: A31-A33)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track A (A31 Plan 9 Acme and 9P window filesystems, A32 ETH Oberon single-address-space tiling and command text, A33 GNU Emacs programmable buffer-and-command architecture)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

Before modern web apps split UI into bespoke widgets per tool, three influential systems -- Plan 9's Acme, ETH Oberon, and GNU Emacs -- unified documents, commands, and workspace automation into a single composable substrate:

1. How does Acme expose every open window as a live 9P filesystem so external tools compose with the editor without a bespoke plugin SDK?
2. How does ETH Oberon treat any visible text as an executable `Module.Command` invocation inside a clean two-track tiled desktop?
3. How does Emacs's buffer-local mode and command-palette model turn every tool output (diffs, mail, search results) into editable, scriptable text?

## 2. Primary Source Findings

### 2.1 Plan 9 Acme and the 9P Window Filesystem (A31)

Rob Pike's Acme combines a tiling window manager, text editor, and shell interface where every window has a tag line (command bar) and a body (see [Acme: A User Interface for Programmers](https://9p.io/sys/doc/acme/acme.html) and [Plan 9 from Bell Labs](https://9p.io/plan9/)).

- **No built-in scripting language**: Instead of embedding a plugin VM, Acme serves a synthetic 9P filesystem (`/mnt/acme/<id>/body`, `tag`, `ctl`, `event`). Any external program in any language can read, edit, or react to window events using ordinary file I/O.
- **Uniform text verbs**: Middle-clicking any text executes it as a command; right-clicking searches or opens a matching file/address (`file.rs:42`), turning compiler errors and grep output into instant navigation links.

### 2.2 ETH Oberon Tiling and Command Invocation (A32)

Niklaus Wirth and Jurg Gutknecht's Oberon System demonstrates extreme architectural simplicity across OS, compiler, and tiled GUI (see [Project Oberon](https://www.projectoberon.net/) and [Oberon Operating System Overview](<https://en.wikipedia.org/wiki/Oberon_(operating_system)>)).

- **Command-text everywhere**: There are no modal dialog menus; any `Module.Procedure` string anywhere in a document or system log can be middle-clicked to invoke it, passing the current text selection or caret position as implicit arguments.
- **Non-overlapping tracks**: Two vertical tracks of tiled viewers keep documentation, source, and command output simultaneously visible without window-management clutter.

### 2.3 GNU Emacs Buffers and Introspectable Commands (A33)

GNU Emacs organizes the entire environment around _buffers_, _major/minor modes_, and self-documenting interactive commands (see [GNU Emacs](https://www.gnu.org/software/emacs/)).

- **Unified buffer substrate**: Search results, version-control diffs, directory listings, and terminals are all first-class buffers supporting the same search, copy, macro, and keybinding verbs.
- **Discoverability via introspection**: Every keybinding and command carries live documentation queryable at runtime (`describe-key`, `describe-function`), lowering the barrier from user to power-user.

## 3. Comparative Summary

| Environment | Extensibility Boundary       | Navigation / Invocation Verb          | Layout Model                      | Key Lesson for ID                                          |
| ----------- | ---------------------------- | ------------------------------------- | --------------------------------- | ---------------------------------------------------------- |
| Plan 9 Acme | Synthetic 9P filesystem      | Middle-click exec / right-click plumb | Multi-column tiled windows        | Expose workspace views via uniform protocol endpoints      |
| ETH Oberon  | Dynamically loaded modules   | Middle-click `Module.Command` text    | Two-track non-overlapping tiles   | Treat document text and commands as one composable surface |
| GNU Emacs   | Embedded Lisp + buffer modes | Interactive command palette + keymaps | Split windows over shared buffers | Make tool outputs inspectable, uniform workspace buffers   |

## 4. Design Takeaways for ID

1. **Treat command output and views as first-class ID documents**: Making search results, diffs, and sync logs navigable ID views lets users reuse the same selection, linking, and annotation verbs everywhere.
2. **Expose a uniform external protocol (Acme/9P style) alongside native extensions**: Allowing external CLI tools to read and update open workspace state over a simple capability-scoped IPC/file protocol avoids locking users into one extension language.
3. **Make every action self-documenting and addressable**: A discoverable command palette paired with stable entity URIs (`id://...`) bridges casual users and keyboard-driven workflows.

## 5. References

1. [Acme: A User Interface for Programmers](https://9p.io/sys/doc/acme/acme.html)
2. [Plan 9 from Bell Labs](https://9p.io/plan9/)
3. [Project Oberon](https://www.projectoberon.net/)
4. [Oberon Operating System Overview](<https://en.wikipedia.org/wiki/Oberon_(operating_system)>)
5. [GNU Emacs](https://www.gnu.org/software/emacs/)
   Niklaus Wirth and Jurg Gutknecht's Oberon System demonstrates extreme architectural simplicity across OS, compiler, and tiled GUI (see [Project Oberon](https://www.projectoberon.net/) and [Oberon Operating System Overview](<https://en.wikipedia.org/wiki/Oberon_(operating_system)>)).
   GNU Emacs organizes the entire environment around _buffers_, _major/minor modes_, and self-documenting interactive commands (see [GNU Emacs](https://www.gnu.org/software/emacs/)).
   | Environment | Extensibility Boundary | Navigation / Invocation Verb | Layout Model | Key Lesson for ID |
   | --- | --- | --- | --- | --- |
   | Plan 9 Acme | Synthetic 9P filesystem | Middle-click exec / right-click plumb | Multi-column tiled windows | Expose workspace views via uniform protocol endpoints |
   | ETH Oberon | Dynamically loaded modules | Middle-click `Module.Command` text | Two-track non-overlapping tiles | Treat document text and commands as one composable surface |
   | GNU Emacs | Embedded Lisp + buffer modes | Interactive command palette + keymaps | Split windows over shared buffers | Make tool outputs inspectable, uniform workspace buffers |
6. [Oberon Operating System Overview](<https://en.wikipedia.org/wiki/Oberon_(operating_system)>)
