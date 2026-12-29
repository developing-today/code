# The Rust Reference: The `windows_subsystem` Runtime Attribute

- **Programme**: `developing-today/code #20785` (Spec-gen producer programme)
- **Workstream**: `developing-today/code #21513` (`Refs #21513`, `Refs #18437`)
- **Track / Cells**: Track D (`D796-D798`)
- **Batch**: `21513-b601` (`code-producer-seat`)

## 1. Attribute Overview & Syntax

The `windows_subsystem` attribute configures the PE subsystem field passed to the linker when building a Windows executable. It uses `MetaNameValueStr` inner-attribute syntax at the crate root:

```rust
#![windows_subsystem = "windows"]
```

## 2. Normative Rules & Subsystem Semantics

1. **Allowed Values**:
   - `"console"` (default): Marks the executable as a console subsystem binary. If launched from an existing console, the process attaches to that console; otherwise Windows creates a new console window at startup.
   - `"windows"`: Marks the executable as a GUI subsystem binary so it runs detached from any existing console and does not spawn a console window on startup.
2. **Allowed Position**: `windows_subsystem` may only be applied to the crate root (inner attribute `#![windows_subsystem = "..."]`).
3. **Target & Crate-Type Applicability**:
   - Ignored on all non-Windows targets.
   - Ignored for non-`bin` crate types (such as `lib`, `rlib`, `cdylib`, or `staticlib`), so library crates cannot silently alter the subsystem of downstream executables.

## 3. Primary References

- The Rust Reference (The Rust runtime - `windows_subsystem`): https://doc.rust-lang.org/reference/runtime.html
