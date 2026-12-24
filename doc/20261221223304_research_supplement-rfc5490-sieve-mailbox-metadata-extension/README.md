# Research Supplement: IETF RFC 5490 -- Sieve Extensions for Checking Mailbox Status and Accessing Mailbox Metadata

- **Primary source**: A. Melnikov, "The Sieve Mail-Filtering Language -- Extensions for Checking Mailbox Status and Accessing Mailbox Metadata", IETF RFC 5490 (Proposed Standard), March 2009.
- **Canonical URL**: `https://www.rfc-editor.org/rfc/rfc5490`
- **Track / Batch**: Track C (`C679-C681`) / `21513-b511`
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Capabilities Defined by RFC 5490

Base Sieve's `fileinto` (RFC 5228) fails or falls back to `INBOX` if the target mailbox does not exist, and provides no way to inspect IMAP METADATA (RFC 5464) annotations during delivery. RFC 5490 defines three independent capability strings:

1. **`"mailbox"`**: Adds the `mailboxexists` test and the `:create` tagged argument to `fileinto`.
2. **`"mboxmetadata"`**: Adds the `metadata` and `metadataexists` tests for inspecting per-mailbox IMAP METADATA entries.
3. **`"servermetadata"`**: Adds the `servermetadata` and `servermetadataexists` tests for inspecting server-wide IMAP METADATA entries.

## 2. Mailbox Existence and Auto-Creation (`"mailbox"`)

- **`mailboxexists <mailbox-names: string-list>`**: Evaluates to `true` only if **every** listed mailbox currently exists and allows the user to deliver messages into it. (If any listed mailbox does not exist or lacks delivery rights, the test returns `false`.)
- **`fileinto :create <mailbox: string>`**: Instructs the Sieve interpreter to create the target mailbox automatically if it does not already exist before filing the message. If creation fails (e.g., invalid name, quota, or permission error), `fileinto` behaves according to normal failure handling (falling back to implicit `keep` or raising an error).

```sieve
require ["fileinto", "mailbox"];
if header :contains "List-Id" "alerts.example.org" {
  fileinto :create "Lists/Alerts";
}
```

## 3. Per-Mailbox and Server Metadata Tests (`"mboxmetadata"`, `"servermetadata"`)

Built atop IMAP METADATA (RFC 5464), these tests let Sieve scripts branch on stored annotations without hardcoding policy inside the script text:

- **`metadata [MATCH-TYPE] [COMPARATOR] <mailbox: string> <annotation-name: string> <key-list: string-list>`**: Fetches the named IMAP METADATA entry (e.g., `/private/vendor/example/auto-archive`) on `<mailbox>` and compares its value against `<key-list>`. Returns `false` if the mailbox or annotation does not exist.
- **`metadataexists <mailbox: string> <annotation-names: string-list>`**: Evaluates to `true` if the mailbox exists and **all** named annotations exist with non-NIL values.
- **`servermetadata [MATCH-TYPE] [COMPARATOR] <annotation-name: string> <key-list: string-list>`** and **`servermetadataexists <annotation-names: string-list>`**: Identical matching semantics against server-level annotations (such as `/shared/vendor/...` deployment flags).

## 4. Operational and Security Considerations

- **Mailbox name encoding**: Mailbox names in RFC 5490 are UTF-8 strings (not modified UTF-7); implementations translate to the internal store format.
- **Unbounded mailbox creation**: Allowing `:create` with untrusted message-derived variables (from RFC 5229 `variables` + regex captures) can let an external sender trigger creation of thousands of arbitrary folders unless the server enforces mailbox-count quotas and sanitizes hierarchy separators.
- **Read-only metadata access**: RFC 5490 intentionally exposes only read/test operations on metadata during mail delivery; scripts cannot mutate IMAP METADATA entries.
