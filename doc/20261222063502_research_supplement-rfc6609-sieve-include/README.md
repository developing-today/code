# Research Supplement: RFC 6609 -- Sieve Email Filtering: Include Extension

- **Issue Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Track / Slot**: Track C (`C700-C702`)
- **Primary Standard**: IETF RFC 6609 (May 2012), _Sieve Email Filtering: Include Extension_
- **Related Standards**: RFC 5228 (Sieve Base), RFC 5229 (Sieve Variables), RFC 5804 (ManageSieve)
- **Producer Mode**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Scope and Motivation

Base Sieve (RFC 5228) evaluates a single monolithic script per user delivery, making it awkward to share site-wide spam/security policies or modularize large personal filter suites. RFC 6609 defines the `"include"` capability along with three commands -- `include`, `return`, and `global` -- enabling modular script composition across personal and administrator-managed global script stores.

## 2. Commands and Syntax

Scripts MUST declare `require ["include"];` before using `include`, `return`, or `global`.

### 2.1 `include` Control Command

```text
Usage: include [LOCATION] [":once"] [":optional"] <value: string>
LOCATION = ":personal" / ":global"
```

| Parameter   | Default | Normative Semantics (RFC 6609 Section 3.1)                                                                                      |
| :---------- | :------ | :------------------------------------------------------------------------------------------------------------------------------ |
| `:personal` | Default | Resolves `<value>` in the current user's personal script storage (e.g., ManageSieve scripts).                                   |
| `:global`   | Off     | Resolves `<value>` in the site-wide administrator-managed script storage.                                                       |
| `:once`     | Off     | Skips executing the target script if that exact `(location, name)` has already been included earlier in the current evaluation. |
| `:optional` | Off     | Silently ignores a missing target script instead of aborting with a runtime error.                                              |

### 2.2 `return` Control Command

- `return;` immediately terminates execution of the **currently executing included script** and returns control to the statement following `include` in the caller.
- If executed in the **top-level** script, `return;` behaves like `stop;` (terminating script evaluation cleanly without cancelling implicit `keep` unless an explicit action already did so).
- By contrast, `stop;` inside an included script terminates the **entire** Sieve execution immediately (unwinding all callers).

### 2.3 `global` Command (Interaction with RFC 5229 Variables)

- When both `"include"` and `"variables"` are active, ordinary variables are **file-scoped** (local to each script file).
- Declaring `global ["var1", "var2"];` (or accessing the `global.` namespace, e.g., `${global.spam_score}`) exposes variables across included scripts.
- Numeric match variables (`${0}`, `${1}`, ...) are always local to the executing script and are never shared across `include` boundaries.

## 3. Security, Namespace Isolation, and Safety Limits

1. **Path Traversal Prevention**: Script `<value>` names MUST NOT contain path separators (`/`, `\`) or directory traversal segments (`..`) that escape the designated personal or global store; implementations MUST validate script identifiers strictly.
2. **Circular Include / Recursion Guard**: Implementations MUST detect circular includes (e.g., `A -> B -> A`) and enforce a maximum include nesting depth (RFC 6609 recommends supporting at least 3 levels and rejecting excessive depth at compile or runtime to prevent infinite loops).
3. **Per-Script `require` Independence**: Each included script MUST declare its own `require` capabilities; capabilities required by a parent script do NOT leak into an included child script, and vice versa.
4. **Implicit `keep` Across Includes**: The implicit `keep` state is **shared** across the entire evaluation (parent and all included scripts). Any action cancelling implicit `keep` (such as `fileinto` or `discard`) in an included script cancels it for the entire delivery.

## 4. Implementation & Audit Checklist for Spec-Gen

- Enforce isolated `require` capability tables per script file while sharing the action list and implicit `keep` flag across the call stack.
- Distinguish `return` (pop current include frame) from `stop` (halt entire evaluation).
- Track active include stack for cycle detection and a separate visited set for `:once` deduplication.
- Sanitize `<value>` names against path traversal before mapping to `:personal` or `:global` storage backends.
