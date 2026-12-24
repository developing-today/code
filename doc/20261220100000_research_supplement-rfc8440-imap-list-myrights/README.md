# Research Supplement: RFC 8440 -- IMAP4 Extension for Returning MYRIGHTS Information in Extended LIST

- **Batch / Track / Cells**: `21513-b437` / Track C / `C580-C582`
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - K. Murchison and B. Gondwana, "IMAP4 Extension for Returning MYRIGHTS Information in Extended LIST", RFC 8440, IETF Standards Track, August 2018 (`https://www.rfc-editor.org/info/rfc8440/`, DOI `https://doi.org/10.17487/RFC8440`)
  - Related specifications: RFC 4314 (IMAP4 Access Control List Extension), RFC 5258 (IMAP4 LIST Command Extensions), RFC 5819 (IMAP4 Extension for Returning STATUS Information in Extended LIST).

## 1. Motivation: Eliminating Per-Mailbox MYRIGHTS Round Trips

IMAP clients operating against shared mailstores need to know the access rights granted to the authenticated user on each mailbox (for example, whether the user can read, post, delete, or administer ACLs) so the UI exposes only permitted actions.

Without RFC 8440, a client must first issue a `LIST` command to enumerate mailboxes and then issue a separate `MYRIGHTS` command (RFC 4314) for every single mailbox. On accounts with hundreds or thousands of shared folders, this multiplies round trips and server lookup overhead. Modeled directly on RFC 5819 (`LIST-STATUS`), RFC 8440 allows the server to return untagged `MYRIGHTS` responses inline with `LIST`.

## 2. Capability, Syntax, and Semantics

- **Capability Token**: Servers supporting this extension advertise `LIST-MYRIGHTS` in the `CAPABILITY` response.
- **ABNF Grammar** (extending RFC 5258 `return-option`):

```abnf
return-option =/ "MYRIGHTS"
```

- **Command Behavior**: When a client sends `LIST ... RETURN (MYRIGHTS)`, the server returns an untagged `MYRIGHTS` response for every matching selectable mailbox (after or alongside its corresponding `LIST` response).
- **Non-Selectable / Missing Rights**: If a mailbox is non-selectable (e.g., `\Noselect`) or the user lacks rights to inspect it, the server omits the `MYRIGHTS` response rather than failing the entire `LIST` command.
- **Composability**: `MYRIGHTS` can be combined with other `LIST-EXTENDED` selection and return options (such as `SUBSCRIBED`, `CHILDREN`, `SPECIAL-USE`, or `STATUS`) in a single command.

## 3. Security, Privacy, and IANA Registrations

- **Security and Privacy**: RFC 8440 introduces no new authorization model or privacy surface beyond RFC 4314; servers must enforce identical ACL visibility checks for `LIST ... RETURN (MYRIGHTS)` as for standalone `MYRIGHTS`.
- **IANA Registrations**:
  1. `LIST-MYRIGHTS` registered in the IANA IMAP Capabilities Registry.
  2. `MYRIGHTS` registered in the IANA `LIST-EXTENDED` Options Registry.

## 4. Verification & Handoff Notes

- Docs-only additive supplement; `compiled_by_producer: false`.
- Integrator verification: check ASCII cleanliness, confirm primary source URLs resolve, and run repository markdown/doc checks if configured.
