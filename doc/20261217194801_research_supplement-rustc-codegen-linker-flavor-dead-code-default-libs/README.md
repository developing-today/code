# rustc Codegen Options: -C linker, -C linker-flavor, -C link-dead-code, and -C default-linker-libraries

- **Batch**: `21513-b313` (`Track I`, cells `I412`-`I414`)
- **Primary Source**: https://doc.rust-lang.org/rustc/codegen-options/index.html
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Linker Selection (`-C linker`, `-C linker-flavor`, `-C linker-features`)

`rustc` provides layered controls for choosing the linker executable and command-line dialect:

- **`-C linker=<path>`**: Specifies the exact path to the linker executable invoked by `rustc`. When omitted, the linker is inferred from the compilation target.
- **`-C linker-flavor=<flavor>`**: Controls the argument syntax and linker driver dialect (for example, `gcc` for a `cc`-compatible driver or `em` for Emscripten `emcc`). If `-C linker` is provided, `rustc` infers the flavor from the executable name unless `-C linker-flavor` is set explicitly; if `-C linker` is omitted, the flavor (or target default) determines which linker binary to invoke.
- **`-C linker-features`**: Fine-grained opt-in/opt-out toggles for target linker capabilities, such as `-C linker-features=-lld` on `x86_64-unknown-linux-gnu` to disable using `rust-lld` when falling back to the system linker.

## 2. Dead Code Retention (`-C link-dead-code`)

By default (`n`, `no`, `off`, `false`), `rustc` and the linker strip unreachable/dead code from the final binary.

- **`-C link-dead-code=y`** (also `yes`, `on`, `true`, or bare `-C link-dead-code`): Instructs `rustc` to generate and retain dead code that would otherwise be discarded.
- **Primary Use Case**: Collecting accurate source-based or counter-based code coverage metrics where uncalled functions must still appear in the instrumented binary so uncovered regions are counted rather than silently omitted.

## 3. Default Linker Libraries (`-C default-linker-libraries`)

Controls whether the invoked linker automatically appends its own default system libraries:

- **`n`, `no`, `off`, `false`, or omitted (default)**: Excludes the linker's implicit default libraries so `rustc` controls the exact set of linked system libraries.
- **`y`, `yes`, `on`, `true`**: Allows the linker to include its default libraries (occasionally needed in custom cross-compilation or non-standard C runtime environments).

## 4. Operational Invariants for Spec-Gen Tooling

- Never enable `-C link-dead-code` in release profiles; restrict it strictly to coverage/instrumentation builds to avoid binary bloat and unintended symbol retention.
- When overriding `-C linker` with a custom wrapper script whose filename does not match a known driver (`cc`, `clang`, `ld.lld`, `link.exe`), pass `-C linker-flavor` explicitly so `rustc` emits the right flag syntax.
