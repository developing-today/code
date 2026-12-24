# Track B Supplement (B64-B66): DNS CAA (RFC 8659) & ACME Account/Method Binding (RFC 8657)

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track B (Auth, Identity, Cryptography & Access Control) -- `B64`, `B65`, `B66`
- **Created**: 2026-12-12T05:35:30Z

## 1. Scope & Motivation

Any publicly trusted Certification Authority (CA) can normally issue a TLS
certificate for any domain if it can complete domain control validation (DCV).
DNS Certification Authority Authorization (CAA, RFC 8659) lets domain holders
restrict which CAs may issue certificates, and RFC 8657 tightens that control to
specific ACME account URIs and allowed validation methods.

## 2. RFC 8659 CAA Semantics vs. DANE/TLSA (`B64`)

RFC 8659 (obsoleting RFC 6844) defines the DNS `CAA` resource record with
`<flags> <tag> <value>` syntax:

- **`issue`**: Authorizes a CA domain to issue non-wildcard (and, if no
  `issuewild` record exists, wildcard) certificates. Setting `0 issue ";"`
  explicitly forbids all issuance.
- **`issuewild`**: Overrides `issue` specifically for wildcard certificates.
- **`iodef`**: Specifies an incident reporting URI (`mailto:` or `https:`) for
  policy violations.
- **Issuer Critical Flag (bit 0, value `128`)**: Instructs CAs that do not
  understand a tag to refuse issuance rather than ignore it.

Crucial distinction from DANE/TLSA (RFC 6698): CAA is a **pre-issuance control
checked by CAs**, whereas TLSA is a **post-issuance verification control checked
by relying parties**. Relying parties MUST NOT use CAA records during TLS
certificate validation because CAA records can change after a valid certificate
is issued.

Primary references:

- RFC 8659 (DNS CAA Resource Record): https://www.rfc-editor.org/info/rfc8659/
- RFC 8659 HTML specification: https://datatracker.ietf.org/doc/html/rfc8659
- RFC 8657 (CAA Extensions for Account URI & ACME Method Binding): https://www.rfc-editor.org/info/rfc8657/

## 3. RFC 8657 ACME Account & Validation Method Binding (`B65`)

RFC 8657 adds two parameters to `issue` and `issuewild` values:

- **`accounturi=<URI>`**: Restricts issuance to a specific ACME account URI
  (RFC 8555), preventing unauthorized actors who transiently hijack HTTP or BGP
  paths from obtaining certificates via their own ACME account at the same CA.
- **`validationmethods=<comma-separated-labels>`**: Restricts DCV to an explicit
  allowlist (for example, `validationmethods=dns-01` or `http-01`), blocking
  weaker or unintended validation paths.

Example zone record:

```
example.com. IN CAA 0 issue "ca.example.net; accounturi=https://acme.example.net/acct/12345; validationmethods=dns-01"
```

## 4. TLS Issuance Hardening Guidelines for ID (`B66`)

1. **Publish Explicit `issue` and `issuewild` CAA Records on All Zones**: Avoid
   leaving zones unrestricted; set `0 issue ";"` on non-web/parked domains and
   pin production zones to the approved CA(s).
2. **Pin `accounturi` and `validationmethods` Where Supported**: Binding
   production automation to its specific ACME `accounturi` and `dns-01` (or
   `tls-alpn-01`) closes cross-account hijacking even if a single origin is
   compromised.
3. **Avoid Renewal Outages During Account Rotation**: Temporarily list both old
   and new `accounturi` values in separate `CAA` records before retiring an ACME
   account key, since misconfigured RFC 8657 parameters cause CAs to reject
   legitimate renewals.
