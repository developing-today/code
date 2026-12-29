# Research Supplement: `rustc -Z terminal-urls` (OSC 8 Diagnostic Hyperlinks)

- **Batch / Track**: `21513-b448` / Track I (`I592-I594`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: _The Rust Unstable Book -- Compiler Flags: `terminal-urls`_, `https://doc.rust-lang.org/beta/unstable-book/compiler-flags/terminal-urls.html`

## 1. Purpose and Accepted Values

The nightly `rustc` flag `-Z terminal-urls` controls whether compiler diagnostics emit clickable terminal hyperlinks using the **OSC 8** terminal hyperlink specification.

- **Accepted Values**:
  - Boolean (`yes`/`true` or `no`/`false`) to force OSC 8 hyperlink emission on or off.
  - `"auto"` to let `rustc` decide automatically based on terminal/output capability detection.

## 2. Diagnostic Behavior and Compatibility

- **OSC 8 Sequences**: When enabled, error codes and documentation references in compiler output are wrapped in OSC 8 escape sequences so supporting terminal emulators render clickable links directly to the corresponding Rust error index or reference documentation.
- **Non-Interactive / Log Safety**: Because terminals or CI log viewers that do not understand OSC 8 may display garbled escape sequences or ignore links, keeping hyperlink emission opt-in or gated behind `"auto"` detection avoids corrupting plain-text logs, snapshots, and UI test `.stderr` fixtures.

## 3. Tooling and Build Pipeline Relevance

- **Deterministic CI Output**: Snapshot-based diagnostic tests and automated log parsers should explicitly disable terminal URLs (or avoid TTY emulation) so raw escape codes never leak into diff assertions.
- **Developer Ergonomics**: Enabling `-Z terminal-urls=auto` in local interactive terminals shortens the loop from compiler diagnostic to error-code explanation without requiring a separate `rustc --explain` invocation.
