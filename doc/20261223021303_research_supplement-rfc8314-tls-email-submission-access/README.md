# Research Supplement: RFC 8314 -- Use of TLS for Email Submission and Access

- **Batch**: `21513-b563` (Track C, items `C748-C750`)
- **Primary Reference**:
  - [RFC 8314 Info Page](https://www.rfc-editor.org/info/rfc8314/)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Deprecating Cleartext and Reversing the STARTTLS Preference

RFC 8314 (Standards Track, January 2018, K. Moore and C. Newman) updates POP3 (RFC 1939), IMAP (RFC 3501), and SMTP Message Submission (RFC 6409, RFC 5068) to treat cleartext email submission and access as obsolete. Crucially, RFC 8314 standardizes **Implicit TLS** ports as preferred over opportunistic or explicit `STARTTLS` upgrades because Implicit TLS begins the TLS handshake immediately upon TCP connection establishment, eliminating cleartext downgrade and command-injection surfaces.

## 2. Standardized Implicit TLS Ports (Section 3)

RFC 8314 designates Standards Track Implicit TLS ports for mail user agents (MUAs) and mail service providers (MSPs):

- **SMTP Submission (`submissions`)**: TCP port **465** (reinstated as Standards Track Implicit TLS for message submission, preferred over port 587 `STARTTLS`).
- **IMAP (`imaps`)**: TCP port **993** (preferred over port 143 `STARTTLS`; if an acceptable client certificate is presented during TLS handshake, the server may issue `PREAUTH` entering `AUTHENTICATED`, otherwise `OK` entering `NOT AUTHENTICATED`).
- **POP3 (`pop3s`)**: TCP port **995** (after `+OK` greeting, client and server enter `AUTHORIZATION` even if a client certificate was presented).

Clients must implement certificate validation per RFC 7817 and PKIX (RFC 5280), and Section 5.4 notes MUA-side certificate pinning considerations during account setup (distinguishing it from HTTP Public Key Pinning in RFC 7469).

## 3. Operational and Discovery Best Practices (Section 4)

RFC 8314 directs Mail Service Providers to:

1. Deprecate cleartext Mail Access and Mail Submission endpoints as soon as practicable.
2. Advertise Implicit TLS endpoints in preference to `STARTTLS` or cleartext in DNS SRV records (RFC 6186).
3. Support post-SRV hostnames in TLS Server Name Indication (SNI) to interoperate with MUAs that do not implement RFC 6186.
4. Log TLS cipher suite information alongside connection and authentication logs for security auditing.

## 4. Relevance to developing-today/code

For email clients, SMTP notifiers, and mail-server provisioning in `developing-today/code`:

1. Default new SMTP submission clients to Implicit TLS on port 465 (`submissions`) with strict RFC 7817 / PKIX certificate validation rather than cleartext or opportunistic `STARTTLS`.
2. Ensure connection/auth telemetry logs negotiated TLS protocol and cipher metadata for operational security audits.
