# Research Supplement: RFC 6856 -- Post Office Protocol Version 3 (POP3) Support for UTF-8

- **Track / Cells**: Track C (`C754-C756`)
- **Batch**: `21513-b568` (`offset-producer-seat`)
- **References**: Refs #21513, Refs #18437, Refs #20785
- **Primary Sources**:
  - [RFC 6856: Post Office Protocol Version 3 (POP3) Support for UTF-8](https://www.rfc-editor.org/info/rfc6856/) (R. Gellens, C. Newman, J. Yao, K. Fujiwara; Standards Track; March 2013; obsoletes RFC 5721)
  - [RFC Editor POP3 Subject Index](https://www.rfc-editor.org/subjects/pop3/)

## 1. Scope and Role in Email Address Internationalization (EAI)

RFC 6856 extends the Post Office Protocol version 3 (POP3) to support international strings encoded in UTF-8 across usernames, passwords, mail addresses, message headers, and protocol-level textual error strings. It forms part of the Email Address Internationalization (EAI) protocol suite framed by RFC 6530 alongside SMTPUTF8 (RFC 6531), internationalized headers (RFC 6532), and IMAP UTF-8 support (RFC 6855 / RFC 9755).

## 2. Core Protocol Extensions

### 2.1 `UTF8` Capability and Command

- **Capability advertisement**: Servers advertise `UTF8` in `CAPA` responses (RFC 2449). An optional `USER` argument to the `UTF8` capability indicates that the server accepts UTF-8 strings in `USER` and `PASS` commands (in addition to SASL mechanisms under RFC 5034).
- **Enabling UTF-8 mode**: The client issues the parameterless `UTF8` command to enter UTF-8 mode. Once active, messages transmitted between server and client are UTF-8 strings, and both peers can send and accept UTF-8 strings.
- **ASCII-only maildrop compatibility**: Enabling UTF-8 mode has no effect on messages in an ASCII-only maildrop.
- **Strict UTF-8 validation**: Servers MUST reject UTF-8 usernames or passwords that fail to comply with the formal UTF-8 syntax defined in RFC 3629.
- **`UTF8` response code**: RFC 6856 defines the `UTF8` response code so servers can signal that a message or maildrop requires UTF-8 mode before retrieval.

### 2.2 `LANG` Capability and Command

- **Capability advertisement**: Servers advertise `LANG` in `CAPA` responses to signal support for negotiating the language of human-readable protocol status and error text.
- **Language tags**: Language selection uses BCP 47 language tags (RFC 5646). Servers may list supported languages in any order (configuration- or implementation-dependent) and switch human-readable response text accordingly.

## 3. Non-ASCII Maildrop Handling and Operational Guardrails

- **Client capability gating**: Legacy POP3 clients that do not issue `UTF8` cannot safely parse raw UTF-8 headers or internationalized addresses. Servers storing non-ASCII EAI messages in a maildrop must either require `UTF8` mode (signaling with the `UTF8` response code) or ensure legacy behavior remains well-defined rather than silently corrupting message framing.
- **Authentication alignment**: When `UTF8 USER` is advertised, `USER`/`PASS` accept UTF-8; otherwise clients using non-ASCII credentials rely on POP3 SASL (`AUTH`, RFC 5034) with UTF-8 normalization rules.
- **Security and input hygiene**: Enforcing RFC 3629 UTF-8 well-formedness on credentials and protocol parameters prevents overlong encodings and parser desynchronization across mailstore boundaries.

## 4. Architecture Takeaways for Mail and Protocol Systems

1. **Explicit mode negotiation**: Keeping `UTF8` opt-in via `CAPA` + `UTF8` preserves backwards compatibility with ASCII-only clients while enabling full EAI fidelity for modern clients.
2. **Separation of content and diagnostics**: Pairing `UTF8` with `LANG` cleanly separates wire-level message internationalization from localized human-readable server diagnostics.
3. **Cross-protocol parity**: Consistent UTF-8 validation (RFC 3629) across SMTP (`SMTPUTF8`), IMAP, and POP3 avoids lossy downgrades at store-and-forward boundaries.
