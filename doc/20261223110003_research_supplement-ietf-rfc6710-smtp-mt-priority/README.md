# IETF RFC 6710: SMTP Extension for Message Transfer Priorities (`MT-PRIORITY`)

- **Track**: Track E (`E769-E771`)
- **Batch**: `21513-b580` (`offset-producer-seat`)
- **Primary Source**: A. Melnikov and K. Carlberg, _Simple Mail Transfer Protocol Extension for Message Transfer Priorities_, IETF Proposed Standard RFC 6710, August 2012 (final draft `https://datatracker.ietf.org/doc/draft-melnikov-smtp-priority/21/`, technical summary `https://www.bortzmeyer.org/6710.html`).
- **Related Specification**: RFC 6758 (Tunneling of SMTP Message Transfer Priorities via the `MT-Priority` header field, `https://getrfc.com/rfc6758`).

## 1. Extension Overview and Scope

Standard SMTP transfers queued messages on a best-effort FIFO basis without distinguishing urgent operational or emergency messages from bulk traffic. RFC 6710 defines the `MT-PRIORITY` SMTP service extension so clients and MTAs can signal message transfer priority during the envelope phase and schedule outbound queues accordingly.

- **Applicability**: Valid for SMTP relay, Mail Submission (RFC 6409), and LMTP (RFC 2033).
- **Queue Independence**: Priority governs transfer ordering from client to server largely independently of arrival order.
- **Complementary Extensions**: `MT-PRIORITY` complements `DELIVERBY` (RFC 2852) and both parameters may be used together on the same `MAIL FROM` command.

## 2. Protocol Syntax and Priority Value Range

1. **EHLO Advertisement**: A supporting server advertises `MT-PRIORITY` in its `EHLO` response, optionally followed by a **Priority Assignment Policy** profile name (such as `MIXER`, `STANAG4406`, or `NSEP`; omitting the profile indicates the default policy).
2. **`MAIL FROM` Parameter**: Clients specify priority on the envelope sender line using `MT-PRIORITY=<value>`, for example:
   ```text
   C: MAIL FROM:<eljefe@example.net> MT-PRIORITY=6
   ```
3. **Line-Length Budget**: Supporting `MT-PRIORITY` increases the maximum permitted length of a `MAIL FROM` command line by 15 octets (space + `MT-PRIORITY=` + signed priority value).
4. **Priority Scale**: A message priority is a decimal integer in the closed range **`-9` (lowest priority) to `9` (highest priority)**, with **`0` as the default priority** when no explicit priority is provided or assigned by server policy.

## 3. Priority Assignment Policies and LMTP Behavior

- **Server Policy Determination**: If the sending client specifies `MT-PRIORITY` on `MAIL FROM`, that value sets the message priority (subject to server authentication/authorization policy). Otherwise, the server may apply local policy or default the message to priority `0`.
- **Standard Profiles**:
  - **`STANAG4406`**: Defines 6 distinct priority levels mapped onto the `-9..9` scale for military messaging interoperability.
  - **`MIXER` (RFC 2156)**: Maps the 3-level MIXER `Priority` header values onto `MT-PRIORITY`.
  - **`NSEP`**: Supports National Security / Emergency Preparedness priority tiers.
- **LMTP Usage**: An LMTP server may advertise `MT-PRIORITY` when its delivery architecture can deliver higher-priority messages faster than lower-priority messages.
- **Tunneling Across Non-Supporting Hops**: RFC 6758 defines tunneling via the `MT-Priority` header field when messages traverse intermediate MTAs that do not implement RFC 6710.

## 4. Spec-Gen Invariants and Validation Checklist

- **Range Validation**: Reject any `MT-PRIORITY` value outside `[-9, 9]` or with malformed non-integer syntax.
- **Default Semantics**: Treat omitted `MT-PRIORITY` as priority `0` unless overridden by an authenticated local assignment policy.
- **Buffer Accounting**: Account for the +15-octet `MAIL FROM` command-line extension budget when parsing SMTP envelopes.
- **Policy Enforcement**: Gate elevated positive priorities (`> 0`) behind authenticated client sessions or explicit trust boundaries to prevent unauthenticated queue starvation.
