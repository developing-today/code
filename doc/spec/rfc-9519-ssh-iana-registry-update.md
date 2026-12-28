# RFC 9519: Update to the IANA SSH Protocol Parameters Registry Requirements

- **RFC:** [RFC 9519](https://www.rfc-editor.org/info/rfc9519/)
- **DOI:** `10.17487/RFC9519`
- **Status:** Proposed Standard (Individual Submission, Security Area)
- **Published:** January 2024
- **Author:** P. Yee
- **Updates:** RFC 4250, RFC 4716, RFC 4819, RFC 8308
- **Scope:** Changes the IANA registration policy for 21 registries in the Secure Shell (SSH) Protocol Parameters registry group from IETF Review to Expert Review (RFC 8126).

## 1. Motivation and Policy Alignment

Prior to RFC 9519, registering new SSH algorithm names, method names, and protocol parameter strings required **IETF Review** (RFC 8126), creating unnecessary process overhead for interoperable extensions and vendor-neutral specifications. RFC 9519 transitions 21 SSH registries to **Expert Review**, aligning SSH parameter management with IPsec and TLS registries while preserving strict conservation policies for scarce 1-byte numeric codepoint spaces.

## 2. Affected Registries (21 Registries Moved to Expert Review)

All 21 registries below in the IANA `Secure Shell (SSH) Protocol Parameters` group are updated from **IETF Review** to **Expert Review**:

| #   | Registry Name                                            | Scope / Notes                          |
| --- | -------------------------------------------------------- | -------------------------------------- |
| 1   | Authentication Method Names                              | RFC 4250                               |
| 2   | Channel Connection Failure Reason Codes and Descriptions | Range `0x00000001-0xFDFFFFFF`          |
| 3   | Compression Algorithm Names                              | RFC 4250                               |
| 4   | Connection Protocol Channel Request Names                | RFC 4250                               |
| 5   | Connection Protocol Channel Types                        | RFC 4250                               |
| 6   | Connection Protocol Global Request Names                 | RFC 4250                               |
| 7   | Connection Protocol Subsystem Names                      | RFC 4250                               |
| 8   | Disconnection Messages Reason Codes and Descriptions     | Range `0x00000001-0xFDFFFFFF`          |
| 9   | Encryption Algorithm Names                               | RFC 4250                               |
| 10  | Extended Channel Data Transfer `data_type_code` and Data | Range `0x00000001-0xFDFFFFFF`          |
| 11  | Extension Names                                          | Updates RFC 8308                       |
| 12  | Key Exchange Method Names                                | RFC 4250                               |
| 13  | MAC Algorithm Names                                      | RFC 4250                               |
| 14  | Pseudo-Terminal Encoded Terminal Modes                   | RFC 4250                               |
| 15  | Public Key Algorithm Names                               | RFC 4250                               |
| 16  | Publickey Subsystem Attributes                           | Updates RFC 4819                       |
| 17  | Publickey Subsystem Request Names                        | Updates RFC 4819                       |
| 18  | Publickey Subsystem Response Names                       | Updates RFC 4819                       |
| 19  | Service Names                                            | RFC 4250                               |
| 20  | Signal Names                                             | RFC 4250                               |
| 21  | SSH Public-Key File Header Tags                          | Updates RFC 4716 (excluding `x-` tags) |

## 3. Unaffected Registries (Remain Standards Action)

Two registries remain under **Standards Action** because their 1-byte numeric spaces are scarce and require formal standards-track consensus:

- **Message Numbers**
- **Publickey Subsystem Status Codes**

## 4. Designated Expert Pool and Review Process

RFC 9519 defines operational rules for the IESG-appointed SSH Designated Expert pool:

- **Review Venue:** Requests are reviewed on `<ssh-reg-review@ietf.org>` with a target **3-week (21-day)** review period.
- **Escalation Path:** Requests remaining unresolved after 21 days MAY be escalated to the IESG at `<iesg@ietf.org>`.
- **Review Criteria:** Designated experts evaluate submissions for:
  1. Non-duplication with existing registered names or codepoints.
  2. General applicability across implementations rather than single-application private use (which belongs in private `@domain` namespaces).
  3. Technical clarity and adequacy of the referenced specification.
- **Denials:** Any rejection MUST include a clear written explanation to the requester.
- **IANA Authority:** IANA MUST only accept registry updates approved by the designated experts or by the IESG.

## 5. Security Considerations

RFC 9519 alters only the administrative registration policy for IANA SSH registries and introduces no new protocol-level security vulnerabilities. The security considerations of RFC 4250, RFC 4716, RFC 4819, and RFC 8308 continue to apply unchanged.
