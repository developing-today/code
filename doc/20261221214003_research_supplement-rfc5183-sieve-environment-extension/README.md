# Research Supplement: IETF RFC 5183 -- Sieve Email Filtering: Environment Extension

- **Primary source**: N. Freed, "Sieve Email Filtering: Environment Extension", IETF RFC 5183 (Proposed Standard), May 2008.
- **Canonical URL**: `https://www.rfc-editor.org/rfc/rfc5183`
- **Track / Batch**: Track C (`C676-C678`) / `21513-b509`
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Capability Identifier

Base Sieve (RFC 5228) evaluates message headers, envelope fields, and size, but provides no portable way for a script to inspect the execution environment in which it is running (for example, whether evaluation occurs at SMTP ingress vs. final mailbox delivery, or which host/implementation is executing the filter). RFC 5183 introduces the `"environment"` capability string (declared via `require ["environment"];`) and a single new test: `environment`.

## 2. Syntax and Matching Semantics

```sieve
environment [COMPARATOR] [MATCH-TYPE] <name: string> <key-list: string-list>
```

- **`name`**: Case-sensitive identifier selecting a single environment item.
- **`key-list`**: One or more candidate strings compared against the value of the named environment item using the specified `MATCH-TYPE` (`:is`, `:contains`, `:matches`, or extension match types) and `COMPARATOR` (default `i;ascii-casemap`).
- **Unknown or unavailable items**: If the named environment item does not exist or has no value in the current execution context, the `environment` test MUST evaluate to `false` rather than raising a runtime script error. This allows scripts to remain portable across servers that implement different subsets of optional items.
- **Multi-valued items**: RFC 5183 defines environment items as returning a single string value (or absent), keeping evaluation straightforward.

## 3. Standard Environment Items (Section 4.1)

RFC 5183 registers eight baseline environment items:

| Item Name     | Semantics                                                                                                                         |
| ------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| `domain`      | Primary DNS domain associated with the Sieve interpreter host.                                                                    |
| `host`        | Fully qualified domain name (FQDN) of the host running the interpreter.                                                           |
| `location`    | Stage category: `"MTA"` (transfer agent), `"MDA"` (delivery agent), `"MUA"` (user agent), or `"MS"` (message store).              |
| `name`        | Product name of the Sieve interpreter implementation.                                                                             |
| `phase`       | Execution phase: `"pre"` (before final receipt/acceptance), `"during"` (during SMTP transaction), or `"post"` (after acceptance). |
| `remote-host` | Verified or reverse-DNS hostname of the peer SMTP client (when applicable and available).                                         |
| `remote-ip`   | IPv4 or IPv6 literal address of the peer SMTP client (when applicable).                                                           |
| `version`     | Version string of the Sieve interpreter implementation.                                                                           |

## 4. Extensibility and Security Considerations

- **IANA Registry**: RFC 5183 establishes the _Sieve Environment Items_ registry so later extensions (e.g., IMAP Sieve / RFC 6785 adding `imap.mailbox`, `imap.cause`, `imap.user`, `imap.changedflags`) can expose structured runtime context without minting new top-level test verbs.
- **Information disclosure**: Exposing `host`, `name`, `version`, or internal topology strings to untrusted user-authored scripts can aid reconnaissance in multi-tenant mail systems. RFC 5183 notes that implementations MAY restrict or omit sensitive items (causing tests to return `false`) based on administrative policy.
- **Portability pattern**: Because `phase` and `location` distinguish SMTP-time filtering from post-delivery filtering, shared corporate or ISP Sieve libraries can branch safely around actions (such as `reject` vs. `fileinto`) that behave differently across execution stages.
