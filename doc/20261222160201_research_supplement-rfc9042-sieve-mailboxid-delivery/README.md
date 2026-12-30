# Research Supplement: RFC 9042 -- Sieve Email Filtering: Delivery by `MAILBOXID`

- **Batch**: `21513-b543` (`code-producer-seat`)
- **Track / Cells**: Track C (`C721-C723`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - IETF RFC 9042, _Sieve Email Filtering: Delivery by MAILBOXID_ (B. Gondwana, June 2021): <https://www.rfc-editor.org/info/rfc9042/>

## 1. Motivation: Rename-Resilient Mail Filtering

Traditional Sieve `fileinto` rules (RFC 5228) target destination mailboxes by hierarchical mailbox name (for example, `"Projects/2026"`). When a user renames that folder in an IMAP client, existing Sieve scripts either break or require multi-step client-side script rewrites that are vulnerable to partial failures or out-of-band renames from another client.

RFC 9042 bridges the immutable server-assigned `MAILBOXID` introduced by IMAP `OBJECTID` (RFC 8474) into Sieve so `fileinto` rules and existence tests bind to a mailbox's stable identifier rather than its mutable path name.

## 2. Capability String

Scripts using the extension MUST declare the `"mailboxid"` capability:

```sieve
require ["fileinto", "mailboxid"];
```

## 3. Tagged Argument `:mailboxid` on `fileinto`

RFC 9042 defines the optional `:mailboxid <objectid: string>` tagged argument for `fileinto`:

```sieve
fileinto :mailboxid "F2212ea87-6097-4256-9d51-71338625" "FallbackName";
```

Key operational semantics:

1. **ID-First Resolution**: When `:mailboxid` is supplied, the Sieve interpreter attempts to locate the mailbox matching that immutable `MAILBOXID` first, ignoring renames to its display path.
2. **Fallback Behavior**: If no mailbox with the specified `MAILBOXID` exists (for example, the folder was deleted), delivery falls back to the positional mailbox-name argument (following normal `fileinto` / `:create` rules).
3. **Interaction with `mailbox` (`:create`) and `special-use` (`:specialuse`)**: RFC 9042 Sections 4.1 and 4.2 define precedence and conflict handling when `:mailboxid` appears alongside RFC 5490 (`mailbox`) or RFC 8579 (`special-use`), as well as Section 5 for `fcc` (File Carbon Copy, RFC 8580).

## 4. The `mailboxidexists` Test

RFC 9042 adds the `mailboxidexists <mailboxids: string-list>` test, mirroring `mailboxexists` from RFC 5490 but checking by immutable `MAILBOXID`:

```sieve
if mailboxidexists "F2212ea87-6097-4256-9d51-71338625" {
    fileinto :mailboxid "F2212ea87-6097-4256-9d51-71338625" "INBOX";
}
```

The test evaluates to `true` only if every listed `MAILBOXID` corresponds to an existing mailbox accessible for delivery by the script owner. RFC 9042 Section 7 also specifies interaction with the `variables` extension (RFC 5229) so IDs may be stored and interpolated dynamically.
