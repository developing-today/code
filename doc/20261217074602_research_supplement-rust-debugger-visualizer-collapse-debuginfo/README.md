# Research Supplement: Rust Debugger Attributes (`#[debugger_visualizer]`, `#[collapse_debuginfo]`)

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme)
- **Workstream**: `developing-today/code#21513` (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Batch / Seat / Cells**: `21513-b289` / `offset-producer-seat` / Track D (`D382`-`D384`)
- **Primary Source**: [Debugger - The Rust Reference](https://doc.rust-lang.org/reference/attributes/debugger.html)

## 1. `#[debugger_visualizer]` (`attributes.debugger.debugger_visualizer`)

`#[debugger_visualizer]` embeds custom type-visualizer definitions directly into compiled debug information using `MetaListNameValueStr` syntax:

- **Allowed Positions and Multiplicity**: May only be applied to a **module** or the **crate root**, and may appear any number of times on a form (all specified visualizer files are loaded).
- **Natvis (`natvis_file = "Example.natvis"`)**:
  - Supported **only** on `-windows-msvc` targets.
  - File path is resolved relative to the source file containing the attribute.
- **GDB Pretty Printers (`gdb_script_file = "example.py"`)**:
  - Embeds a structured Python pretty-printer script for GDB.
  - Because GDB does not auto-load embedded pretty printers by default for security reasons, users must explicitly enable auto-loading in GDB configuration when debugging the binary.

## 2. `#[collapse_debuginfo]` (`attributes.debugger.collapse_debuginfo`)

`#[collapse_debuginfo]` controls whether debuginfo locations inside a macro expansion collapse into a single source location at the macro's call site (making stepping over the macro resemble stepping over a function call):

- **Allowed Positions and Multiplicity**: May only be applied to a **`macro_rules!`** definition, and may be used **at most once** per macro.
- **Options**:
  - `#[collapse_debuginfo(yes)]`: Always collapse expanded locations to the call site.
  - `#[collapse_debuginfo(no)]`: Preserve expanded macro definition locations.
  - `#[collapse_debuginfo(external)]`: Collapse only when the macro originates from a different crate.
- **Defaults and Compiler Override**:
  - Default is `external` for user-defined macros and `yes` for built-in macros.
  - `rustc` exposes `-C collapse-macro-debuginfo` on the command line to override both defaults and any per-macro `#[collapse_debuginfo]` attributes.

## 3. Verification Checklist (Integrator / Landing Side)

- Confirm this file is pure ASCII, additive, and contains no code changes.
- Verify the Rust Reference URL resolves and matches Section 7.7 debugger attribute contracts above.
