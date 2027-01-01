# RFC 9787: Guidance on End-to-End Email Security

- **Batch / Track**: `21513-b694` / Track C (`C919-C921`)
- **Primary Source**: RFC 9787 -- _Guidance on End-to-End Email Security_ (D. K. Gillmor, Ed., A. Melnikov, Ed., B. Hoeneisen, Ed.; IETF LAMPS WG; August 2025; Informational)
- **Canonical URL**: https://www.rfc-editor.org/info/rfc9787/
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Cryptographic MIME Model

RFC 9787 provides normative implementation guidance for Mail User Agents (MUAs) supporting end-to-end cryptographic protection via **S/MIME** (RFC 8551) and **PGP/MIME** (RFC 3156 / RFC 9580).

### Header and MIME Taxonomy

- **Header Classes**:
  - _Structural Headers_: `MIME-Version` and `Content-*` headers governing MIME parsing.
  - _Non-Structural Headers_: Transport, routing, and metadata headers outside MIME framing.
  - _User-Facing Headers_: Headers surfaced to users (`Subject`, `From`, `To`, `Cc`, `Date`, etc.).
- **Cryptographic Layer**:
  - S/MIME: `multipart/signed`, CMS `signed-data`, `enveloped-data`, and `authEnveloped-data`. Note: `compressed-data` is **not** a Cryptographic Layer.
  - PGP/MIME: `multipart/signed` and `multipart/encrypted` using SEIPD (Symmetrically Encrypted and Integrity Protected Data). MUAs **MUST NOT** generate malleable non-integrity-protected SED packets.
- **Cryptographic Envelope**: The largest contiguous sequence of Cryptographic Layers starting at the message's outermost `Content-Type`.
- **Cryptographic Payload**: The first non-cryptographic MIME part immediately inside the Cryptographic Envelope.
- **Errant Cryptographic Layer**: Any cryptographic MIME part nested _inside_ the Cryptographic Payload (outside the contiguous outer envelope). An Errant Cryptographic Layer **MUST NOT** contribute to the message's overall Cryptographic Summary. Where a mailing list wraps an outer footer around a protected message, the MUA may handle that specific exception only if it clearly separates the sender's protected view from the mailing list's added content.

## 2. Composition Rules and User Interface

1. **Header Protection**: Composing MUAs **MUST** implement Header Protection in accordance with **RFC 9788** so user-facing headers are bound inside the Cryptographic Envelope.
2. **Layer Ordering**: Encrypted-and-signed messages MUST apply **encryption on the outside and signature on the inside** (sign-then-encrypt). MUAs **MUST NOT** generate encrypted-and-signed messages that place a signature only outside the encryption layer.
3. **Bounded UI Choices**: The composition UI **MUST** offer at most **three** cryptographic protection modes:
   - `No protection`
   - `Verified` (signed)
   - `Confidential` (signed and encrypted)
   - Encrypted-only (unsigned) mode MUST NOT be offered as a standard choice.
4. **Attachments**: All attachments MUST reside inside the Cryptographic Payload so they inherit the message's envelope protection.
5. **Replying and Forwarding (EFAIL / ORACLE / REPLY Mitigations)**:
   - Replies to an encrypted message MUST either be encrypted themselves or omit quoted plaintext from the original encrypted message.
   - MUAs **MUST NOT** quote decrypted content originating from an Errant Encryption Layer or from non-MIME (PGP Inline) ciphertext.

## 3. Interpretation and Rendering Security

- **Unspoofable Summary**: The MUA's Cryptographic Summary indicator MUST be rendered outside message-controlled regions so HTML/CSS in the email body cannot spoof signature or encryption status.
- **Failed Signature Handling**: A message whose signature fails verification MUST be treated as `Unprotected` rather than presented as inherently more dangerous than an unsigned message.
- **Weak Encryption**: Messages protected with deprecated or weak encryption MUST warn the user and **MUST NOT** be displayed as confidential/encrypted.
- **Non-MIME Signatures**: MUAs **MUST NOT** validate non-MIME (e.g., PGP Inline) signatures as part of the message's Cryptographic Summary.
- **External Subresources**: When rendering HTML inside a protected message, external subresources (such as remote `<img>` fetches) MUST either be refused outright or cause the MUA to void the Cryptographic Summary to prevent exfiltration side channels.

## 4. Certificates, Bcc, Drafts, and Proxy Hazards

1. **Peer Certificate Selection**: Valid S/MIME encryption certificates require a matching `rfc822Name` or `SmtpUTF8Mailbox` (RFC 9598) Subject Alternative Name, a valid encryption SubjectPublicKeyInfo, and appropriate `keyUsage` plus Extended Key Usage `id-kp-emailProtection` (`1.3.6.1.5.5.7.3.4`).
2. **Key Separation & Generation**: S/MIME MUAs **MUST** generate **distinct signing and encryption certificates** locally and **MUST NOT** accept untrusted third-party-generated private keys.
3. **Bcc Handling**: Encrypted Bcc recipients MUST receive separate message copies carrying an identical Cryptographic Payload, and the main message MUST NOT include Bcc recipients' certificates or recipient info blocks.
4. **Drafts**: Saved drafts SHOULD be encrypted solely to the user's own encryption key and **MUST NOT** be signed with the user's normal signing key.
5. **Proxy Warning**: Naive SMTP, IMAP, or JMAP security proxies that re-sign or decrypt/re-encrypt break true end-to-end guarantees and introduce key-custody and oracle risks.

## 5. IANA Notes and Conformance Checks

- **IANA Considerations**: RFC 9787 requires no IANA actions.
- **Conformance Checks**:
  1. Confirm composition exposes at most 3 modes (`No protection`, `Verified`, `Confidential`) and enforces encrypt-outside / sign-inside plus RFC 9788 header protection.
  2. Confirm Errant Cryptographic Layers and PGP-Inline blocks never elevate Cryptographic Summary and are never decrypted into reply quotes.
  3. Confirm external HTML subresources are blocked or clear the Cryptographic Summary.
  4. Confirm S/MIME keygen produces separate signing and encryption certificates locally and draft storage never signs with the user's normal signing key.

## 6. Fleet Schedule & Drift-Governance Cross-References

- **Canonical fleet schedule registry**: [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) (Surface 7 Cloudflare Worker cron triggers L933–L965 verified 13/13 active/declared configs; Surface 4 GitHub Actions schedules L732–L841 verified 95/96 matched across 190 `.github/workflows/*.yml` files at `a28d53ab675c` (`.github/workflows/id-mark-assets.yml` pending registry addition)).
- **Scheduled drift & docs verification workflows**: [`.github/workflows/drift-census.yml`](../../../../.github/workflows/drift-census.yml) (`name: drift census`, cron `17 8 * * *`, `workflow_dispatch`), [`.github/workflows/code-book-docs.yml`](../../../../.github/workflows/code-book-docs.yml) (`name: code book docs`, cron `17 7 * * *`, `workflow_dispatch`).
