# Research Supplement: Unix Pipelines, Plan 9 `rc`, and Structured CLI Composition (Track A: A43-A45)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track A (A43 Unix byte-stream pipelines vs. structured data pipelines such as Nushell, A44 Plan 9 rc shell quoting, list variables, and /env-as-files semantics, A45 capability-friendly command boundaries and typed stdin/stdout contracts for ID CLI and agent tooling)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

ID exposes both interactive human interfaces and scriptable CLI / automation surfaces. Decades of shell and CLI evolution reveal why classic Unix byte streams are universally composable yet notoriously fragile when filenames, multiline fields, or structured records flow through pipes:

1. How did Plan 9's `rc` shell eliminate the worst POSIX/Bourne quoting and word-splitting bugs while staying tiny and minimal?
2. What do structured-data shells like Nushell gain by passing typed tables and records across pipes instead of unparsed lines of text?
3. What concrete stdin/stdout/stderr and JSON-output contracts make ID's CLI simultaneously ergonomic for humans, classic Unix pipes, structured shells, and automated agents?

## 2. Primary Source Findings

### 2.1 Plan 9 `rc`: Clean Quoting, First-Class Lists, and `/env` (A44)

Tom Duff's `rc` shell for Plan 9 replaced Bourne shell's ad-hoc rescanned quoting rules with a tiny, unambiguous yacc grammar (see [Tom Duff: Rc -- The Plan 9 Shell](https://9p.io/sys/doc/rc.html) and [Plan 9 rc(1) Manual](https://9p.io/magic/man2html/1/rc)).

- **No implicit word splitting**: Every variable in `rc` is a flat list of strings; expanding `$x` never re-splits elements on whitespace, eliminating an entire class of quoting bugs and command-injection footguns in shell scripts.
- **Single quoting rule**: Single quotes `'...'` quote everything literally (with `''` representing a literal single quote), with no backslash-escaping maze.
- **Environment as files (`/env`)**: Plan 9 mounts environment variables as files under `/env`, unifying shell state with the same namespace and permission model as every other resource.

### 2.2 Structured Pipelines: Nushell vs. Classic Byte Streams (A43)

Classic Unix pipes treat every stream as unstructured UTF-8/bytes, forcing every downstream tool to re-parse columns with brittle `awk`/`sed`/`cut` expressions that break on spaces, localization, or newly added columns. Nushell passes typed values (records, tables, lists, durations, byte sizes) directly between pipeline stages, while converting cleanly at external-process boundaries via `from json` / `to json` / NDJSON (see [Thinking in Nushell](https://www.nushell.sh/book/thinking_in_nu.html) and [Nushell Repository](https://github.com/nushell/nushell)).

- **Interoperability lesson**: Structured shells cannot replace POSIX byte pipes overnight because the ecosystem of external binaries speaks bytes over file descriptors. The highest-leverage bridge is making every CLI emit clean, schema-stable JSON or NDJSON on demand.

### 2.3 Modern CLI Contracts for Humans, Pipes, and Agents (A45)

The Command Line Interface Guidelines synthesize battle-tested conventions for dual-audience CLIs (see [Command Line Interface Guidelines (clig.dev)](https://clig.dev/)):

- **Strict stream separation**: Reserve `stdout` strictly for primary output data; send progress spinners, warnings, hints, and diagnostics exclusively to `stderr`.
- **TTY awareness and explicit flags**: Render human-friendly tables/colors only when `stdout` is a TTY (and `NO_COLOR` is unset); switch to plain, parseable output when piped, and always provide an explicit `--json` (or `--format json|ndjson`) flag so scripts and agents never depend on TTY heuristics.
- **Predictable exit codes and non-interactive safety**: Return distinct non-zero exit codes for usage errors vs. runtime failures, never hang waiting for interactive prompts when `stdin` is not a TTY, and support `--dry-run` for mutating commands.

## 3. Design Implications for ID

| CLI Surface                | Recommended Default for ID                                                                              | Trade-Off / Guardrail                                                 |
| :------------------------- | :------------------------------------------------------------------------------------------------------ | :-------------------------------------------------------------------- |
| Machine output             | Support `--json` (single object) and `--ndjson` (streaming lists) on every read/write command           | Keep JSON field names additive and version-stable once published      |
| Stream hygiene             | Data on `stdout`, diagnostics/logs/prompts on `stderr`                                                  | Never interleave human status lines into `--json` stdout              |
| Quoting & argument passing | Prefer explicit argv flags or JSON-over-stdin for complex queries instead of shell-interpolated strings | Avoids POSIX word-splitting hazards across shells and agent harnesses |
| Non-TTY behavior           | Disable colors/spinners and refuse interactive prompts when `!isatty`                                   | Prevents automated pipelines and background jobs from deadlocking     |

## 4. Open Questions and Follow-Up Hooks

- Should ID CLI subcommands standardize a small shared exit-code table (e.g., `0` success, `2` usage/validation error, `3` not found, `4` permission/capability refused, `1` internal error)?
- Would an explicit `id ... --fields a,b,c --json` projection flag reduce token and bandwidth overhead for both Nushell pipelines and LLM agents?

## 5. Primary Sources

1. [Tom Duff: Rc -- The Plan 9 Shell](https://9p.io/sys/doc/rc.html)
2. [Plan 9 rc(1) Manual](https://9p.io/magic/man2html/1/rc)
3. [Thinking in Nushell](https://www.nushell.sh/book/thinking_in_nu.html)
4. [Nushell Repository](https://github.com/nushell/nushell)
5. [Command Line Interface Guidelines (clig.dev)](https://clig.dev/)
   | CLI Surface | Recommended Default for ID | Trade-Off / Guardrail |
   | :--- | :--- | :--- |
   | Machine output | Support `--json` (single object) and `--ndjson` (streaming lists) on every read/write command | Keep JSON field names additive and version-stable once published |
   | Stream hygiene | Data on `stdout`, diagnostics/logs/prompts on `stderr` | Never interleave human status lines into `--json` stdout |
   | Non-TTY behavior | Disable colors/spinners and refuse interactive prompts when `!isatty` | Prevents automated pipelines and background jobs from deadlocking |
