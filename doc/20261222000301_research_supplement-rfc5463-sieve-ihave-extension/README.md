# Research Supplement: IETF RFC 5463 -- Sieve Email Filtering: Ihave Extension

- **Primary source**: N. Freed, "Sieve Email Filtering: Ihave Extension", IETF RFC 5463 (Proposed Standard), March 2009.
- **Canonical URL**: `https://www.rfc-editor.org/rfc/rfc5463`
- **Track / Batch**: Track C (`C682-C684`) / `21513-b514`
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Problem: All-or-Nothing `require` vs. Portable Scripts

In base Sieve (RFC 5228), every extension used anywhere in a script must be declared up front in a top-level `require` command, and the interpreter MUST reject the entire script at compile/upload time if any single listed capability is unsupported. This makes it impossible to author a single portable Sieve script that takes advantage of optional server extensions (such as `body`, `spamtest`, or `mailbox`) when present while gracefully falling back when absent.

## 2. The `ihave` Test and Capability Activation

RFC 5463 defines the `"ihave"` capability string (`require ["ihave"];`) and introduces two language elements:

1. **`ihave <capabilities: string-list>` test**:
   - Evaluates to `true` if and only if **every** capability string in `<capabilities>` is supported by the Sieve implementation; otherwise evaluates to `false`.
   - When `ihave` evaluates to `true`, the listed capabilities are treated as if they had been specified in `require` for the remainder of the script (activating their tests, actions, and tagged arguments).
   - **Deferred syntax/semantic checking**: Inside an `if ihave ["ext"] { ... }` block where `ihave` evaluates to `false`, the interpreter MUST NOT fail compilation due to unknown tests, unknown actions, or unknown tagged arguments belonging to `"ext"`, provided the block conforms to the generic Sieve lexical/syntactic grammar (`RFC 5228` Section 8).
2. **`error <message: string>` action**:
   - Aborts script execution immediately with a runtime error carrying `<message>` (causing normal delivery fallback such as implicit `keep` or administrator notification). Used when a script determines via `ihave` that no acceptable fallback path exists.

```sieve
require ["ihave", "fileinto"];

if ihave "mailbox" {
  fileinto :create "Archive/2026";
} else {
  fileinto "INBOX";
}
```

## 3. Restrictions and Grammar Constraints

- **No lexical-grammar changes**: `ihave` cannot guard extensions that alter Sieve's base lexical grammar itself (because the parser must still tokenize and bracket-match untaken blocks).
- **Boolean composition caveat**: `ihave` MUST NOT be combined with `not` or `anyof` in ways that attempt to activate capabilities from a negated or partially satisfied test; capabilities are only enabled when an `ihave` test itself succeeds.
- **No comparator/match-type arguments**: Capability names are matched strictly case-sensitively per RFC 5228.

## 4. Operational Value

- Enables shared multi-server Sieve rulesets (e.g., migrating between Dovecot Pigeonhole, Cyrus, and Stalwart) without maintaining per-vendor script forks.
